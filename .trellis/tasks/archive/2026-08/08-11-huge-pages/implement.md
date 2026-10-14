# Implement: Huge-page state vector allocation (with fallback)

## Steps
1. `src/alloc.rs` (new): `StateBuffer` (Deref/DerefMut<[f64]>, Clone, Debug,
   PartialEq, Drop) + `allocate_state(n) -> (StateBuffer, StateBuffer)`.
   Huge-page try: Windows `VirtualAlloc MEM_LARGE_PAGES` (after
   `GetLargePageMinimum`, size rounded to page multiple), Linux `mmap
   MAP_HUGETLB` (2 MiB rounding); silent fallback to `vec![0.0; n]`;
   `is_huge()` truthful; correct free path per OS (VirtualFree / munmap),
   no leaks. wasm32/macOS: fallback only.
   NOTE: PRD assumed one interleaved complex buffer; the simulator actually
   keeps two separate `f64` buffers (reals + imags), so `allocate_state`
   returns a pair — same semantics, honest deviation.
2. `src/state.rs`: `reals`/`imags` fields become `StateBuffer`; `new_zero`
   and `from_buffers_copy` allocate via `alloc::allocate_state`. All
   simulation logic untouched (Deref covers indexing, slicing, rayon usage).
3. `src/lib.rs`: `mod alloc;`.
4. Unit tests: allocation succeeds on any machine, zeroed, `is_huge()`
   truthful; State clone/eq round-trip.
5. `cargo test` (97 passed) + `verify_gates` (62/62) + wasm32 release build
   green (fallback path compiles).
6. Bench 24q X-sweep (`bench --heavy --only x`) ->
   `benchmark-results/hugepages-24.csv` (gitignored, local only).

## Validation gates
- AC1: alloc unit tests green. This machine has no SeLockMemoryPrivilege
  (`whoami /priv`), so fallback exercised; huge path code is cfg'd and runs
  when the OS grants pages.
- AC2: 97 tests + 62 gate checks.
- AC3: 24q X-sweep median 15814.8 ms vs baseline 15644.4 ms (+1.09%,
  within ±5% noise). Huge pages unavailable here — honest report: fallback
  path exercised.
- AC4: no new deps (Cargo.toml untouched).
