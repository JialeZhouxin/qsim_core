//! State-vector allocation with huge-page support and silent fallback.
//!
//! The simulator stores amplitudes as two separate `f64` buffers (reals +
//! imags), so `allocate_state` returns a pair. Each buffer tries huge pages
//! first and silently falls back to the global allocator when the OS refuses
//! (no privilege, no hugetlbfs, wasm32). `StateBuffer::is_huge` reports which
//! path won; callers never see platform details.

use std::fmt;
use std::ops::{Deref, DerefMut};
use std::ptr;
use std::slice;

use crate::error::{QscError, QscResult};

/// Owning, aligned amplitude buffer (either huge-page-backed or plain Vec).
pub struct StateBuffer {
    data: BufferData,
}

enum BufferData {
    Vec(Vec<f64>),
    Huge {
        ptr: *mut f64,
        len: usize,
        /// Exact byte length passed to mmap/VirtualAlloc, stored so free
        /// never has to recompute (and overflow) the rounded size.
        mapped_bytes: usize,
    },
}

/// Allocate a zeroed (reals, imags) pair of `n` f64 each.
///
/// All size arithmetic is checked and the Vec fallback uses fallible
/// allocation with `try_reserve_exact`, so oversized requests surface as
/// `QscError::AllocationFailed` instead of panicking or wrapping.
pub fn allocate_state(n: usize) -> QscResult<(StateBuffer, StateBuffer)> {
    let per_buffer = n
        .checked_mul(size_of::<f64>())
        .ok_or_else(|| QscError::allocation("state buffer byte size overflows usize"))?;
    per_buffer
        .checked_mul(2)
        .ok_or_else(|| QscError::allocation("state memory byte size overflows usize"))?;
    if per_buffer > isize::MAX as usize {
        return Err(QscError::allocation(format!(
            "state buffer of {per_buffer} bytes exceeds the platform allocation limit"
        )));
    }
    let reals = allocate_single(n, per_buffer)?;
    let imags = allocate_single(n, per_buffer)?;
    Ok((reals, imags))
}

/// Zeroed single buffer; tries huge pages, falls back to fallible normal
/// allocation.
fn allocate_single(n: usize, bytes: usize) -> QscResult<StateBuffer> {
    if let Some(buf) = try_huge(n, bytes) {
        return Ok(buf);
    }
    let mut values: Vec<f64> = Vec::new();
    values.try_reserve_exact(n).map_err(|err| {
        QscError::allocation(format!(
            "failed to allocate {bytes} bytes for state buffer: {err}"
        ))
    })?;
    values.resize(n, 0.0);
    Ok(StateBuffer {
        data: BufferData::Vec(values),
    })
}

impl StateBuffer {
    /// True when this buffer is backed by OS huge pages.
    pub fn is_huge(&self) -> bool {
        matches!(self.data, BufferData::Huge { .. })
    }

    fn len(&self) -> usize {
        match &self.data {
            BufferData::Vec(v) => v.len(),
            BufferData::Huge { len, .. } => *len,
        }
    }

    pub(crate) fn try_clone(&self) -> QscResult<Self> {
        let len = self.len();
        let bytes = len
            .checked_mul(size_of::<f64>())
            .ok_or_else(|| QscError::allocation("state buffer byte size overflows usize"))?;
        let mut out = allocate_single(len, bytes)?;
        out.copy_from_slice(self);
        Ok(out)
    }
}

impl Deref for StateBuffer {
    type Target = [f64];
    fn deref(&self) -> &[f64] {
        match &self.data {
            BufferData::Vec(v) => v,
            BufferData::Huge { ptr, len, .. } => unsafe { slice::from_raw_parts(*ptr, *len) },
        }
    }
}

impl DerefMut for StateBuffer {
    fn deref_mut(&mut self) -> &mut [f64] {
        match &mut self.data {
            BufferData::Vec(v) => v,
            BufferData::Huge { ptr, len, .. } => unsafe { slice::from_raw_parts_mut(*ptr, *len) },
        }
    }
}

impl Drop for StateBuffer {
    fn drop(&mut self) {
        match self.data {
            BufferData::Vec(_) => {}
            BufferData::Huge {
                ptr, mapped_bytes, ..
            } => unsafe {
                imp::free_huge(ptr, mapped_bytes);
            },
        }
    }
}

impl Clone for StateBuffer {
    fn clone(&self) -> Self {
        // `Clone` cannot return a `QscResult`; callers that need a
        // recoverable error can use `State::try_clone`.
        self.try_clone()
            .unwrap_or_else(|err| panic!("failed to clone state buffer: {err}"))
    }
}

impl PartialEq for StateBuffer {
    fn eq(&self, other: &Self) -> bool {
        self[..] == other[..]
    }
}

impl fmt::Debug for StateBuffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StateBuffer")
            .field("len", &self.len())
            .field("huge", &self.is_huge())
            .finish()
    }
}

// --- platform-specific huge-page acquisition -------------------------------

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::sync::OnceLock;

    const MEM_COMMIT: u32 = 0x1000;
    const MEM_RESERVE: u32 = 0x2000;
    const MEM_LARGE_PAGES: u32 = 0x2000_0000;
    const PAGE_READWRITE: u32 = 0x04;

    unsafe extern "system" {
        fn VirtualAlloc(
            lp_address: *mut u8,
            dw_size: usize,
            fl_allocation_type: u32,
            fl_protect: u32,
        ) -> *mut u8;
        fn VirtualFree(lp_address: *mut u8, dw_size: usize, dw_free_type: u32) -> i32;
        fn GetLargePageMinimum() -> usize;
    }

    pub(super) fn try_huge(n: usize, bytes: usize) -> Option<StateBuffer> {
        static LARGE_PAGE_MIN: OnceLock<usize> = OnceLock::new();
        let min = *LARGE_PAGE_MIN.get_or_init(|| unsafe { GetLargePageMinimum() });
        if min == 0 || bytes == 0 {
            return None; // large pages unsupported
        }
        let rounded = bytes.div_ceil(min).checked_mul(min)?;
        let ptr = unsafe {
            VirtualAlloc(
                ptr::null_mut(),
                rounded,
                MEM_RESERVE | MEM_COMMIT | MEM_LARGE_PAGES,
                PAGE_READWRITE,
            )
        };
        if ptr.is_null() {
            return None; // e.g. no SeLockMemoryPrivilege
        }
        // VirtualAlloc zeroes committed pages.
        Some(StateBuffer {
            data: BufferData::Huge {
                ptr: ptr as *mut f64,
                len: n,
                mapped_bytes: rounded,
            },
        })
    }

    pub(super) unsafe fn free_huge(ptr: *mut f64, _mapped_bytes: usize) {
        unsafe { VirtualFree(ptr as *mut u8, 0, 0x8000 /* MEM_RELEASE */) };
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use super::*;

    const PROT_READ: i32 = 0x1;
    const PROT_WRITE: i32 = 0x2;
    const MAP_PRIVATE: i32 = 0x02;
    const MAP_ANONYMOUS: i32 = 0x20;
    const MAP_HUGETLB: i32 = 0x40000; // linux-specific
    const HUGEPAGE_SIZE: usize = 2 << 20; // default 2 MiB on x86_64

    unsafe extern "C" {
        fn mmap(addr: *mut u8, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> *mut u8;
        fn munmap(addr: *mut u8, len: usize) -> i32;
    }

    pub(super) fn try_huge(n: usize, bytes: usize) -> Option<StateBuffer> {
        if bytes == 0 {
            return None;
        }
        let rounded = bytes.div_ceil(HUGEPAGE_SIZE).checked_mul(HUGEPAGE_SIZE)?;
        let ptr = unsafe {
            mmap(
                ptr::null_mut(),
                rounded,
                PROT_READ | PROT_WRITE,
                MAP_PRIVATE | MAP_ANONYMOUS | MAP_HUGETLB,
                -1,
                0,
            )
        };
        if ptr as isize == -1 {
            return None; // no hugetlbfs / not permitted
        }
        // mmap anonymous memory is zeroed.
        Some(StateBuffer {
            data: BufferData::Huge {
                ptr: ptr as *mut f64,
                len: n,
                mapped_bytes: rounded,
            },
        })
    }

    pub(super) unsafe fn free_huge(ptr: *mut f64, mapped_bytes: usize) {
        if !ptr.is_null() && mapped_bytes > 0 {
            unsafe {
                munmap(ptr as *mut u8, mapped_bytes);
            }
        }
    }
}

#[cfg(not(any(target_os = "windows", all(unix, not(target_os = "macos")))))]
mod imp {
    use super::*;
    pub(super) fn try_huge(_n: usize, _bytes: usize) -> Option<StateBuffer> {
        None // wasm32 / macOS: no huge-page path, always fallback
    }
    pub(super) unsafe fn free_huge(_ptr: *mut f64, _mapped_bytes: usize) {}
}

fn try_huge(n: usize, bytes: usize) -> Option<StateBuffer> {
    imp::try_huge(n, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocate_state_rejects_overflowing_sizes_without_allocating() {
        assert!(matches!(
            allocate_state(usize::MAX),
            Err(QscError::AllocationFailed(_))
        ));
        let byte_overflow = usize::MAX / size_of::<f64>() + 1;
        assert!(matches!(
            allocate_state(byte_overflow),
            Err(QscError::AllocationFailed(_))
        ));
        let layout_overflow = isize::MAX as usize / size_of::<f64>() + 1;
        assert!(matches!(
            allocate_state(layout_overflow),
            Err(QscError::AllocationFailed(_))
        ));
    }

    #[test]
    fn allocate_state_handles_empty_and_small_buffers() {
        let (reals, imags) = allocate_state(0).unwrap();
        assert!(reals.is_empty());
        assert!(imags.is_empty());
        assert!(!reals.is_huge());
        assert!(!imags.is_huge());

        let (reals, imags) = allocate_state(2).unwrap();
        assert_eq!(&reals[..], &[0.0, 0.0]);
        assert_eq!(&imags[..], &[0.0, 0.0]);
        assert_eq!(reals.is_huge(), imags.is_huge());
        let cloned = reals.clone();
        assert_eq!(cloned, reals);
    }
}
