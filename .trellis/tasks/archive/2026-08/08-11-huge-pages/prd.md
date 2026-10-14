# PRD: Huge-Page State Vector Allocation (with fallback)

## Problem

24q state vector = 256 MiB (2^24 × 16 B). At 4 KiB pages that is 65,536
entries; X-gate sweeps measure 16.4 GB/s ≈ 85% of DDR4-2400 peak — TLB
pressure competes with bandwidth. 2 MiB huge pages → 128 entries. Gain is
speculative (0-5%); Windows requires SeLockMemoryPrivilege, Linux needs
MAP_HUGETLB. Must never regress when unavailable.

## Requirements

**R1. `src/alloc.rs` (new deep module)**
- `allocate_state(n_amplitudes) -> StateBuffer` (owning, aligned); tries
  huge pages first (Windows: `VirtualAlloc MEM_LARGE_PAGES` after
  `GetLargePageMinimum`; Linux: `mmap MAP_HUGETLB`), silent fallback to
  normal aligned allocation; exposes `is_huge()` for reporting.
- Caller never sees platform details — deep module.

**R2. `src/state.rs` integration**
- Swap the allocation site of the 2^n amplitude buffer to
  `alloc::allocate_state` (one call site; all simulation logic untouched).
- Preserve existing alignment contract exactly.

**R3. Constraints**
- Zero behavior change when huge pages unavailable (fallback path is the
  default on dev machines).
- Correct free path on both OSes (VirtualFree / munmap); no leaks (existing
  test suite includes repeated allocation stress? — verify and keep green).
- No new deps. No changes to compiler/ffi/wasm.

## Acceptance Criteria

- AC1: unit test — allocation succeeds on any machine (fallback); huge path
  exercised when privilege present; `is_huge()` truthful.
- AC2: full existing suite green (92 tests + 62 gate checks).
- AC3: bench 24q X-sweep (existing bench example): never slower than
  baseline beyond ±5% noise; report huge vs normal if privilege available,
  else honest "fallback path exercised, huge pages unavailable".
- AC4: no new deps.

## Out of Scope

- Page-size config, Linux hugetlbfs setup, non-power-of-2 buffers,
  allocation pooling.
