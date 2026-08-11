//! Lightweight statevector simulator core.

mod alloc;
mod clifford;
mod compiler;
mod error;
#[cfg(not(target_arch = "wasm32"))]
pub mod ffi;
#[cfg(target_arch = "wasm32")]
pub mod wasm;
mod gate;
mod state;

pub use clifford::{CliffordGate, CliffordSimulator};
pub use compiler::{Circuit, CompileResult};
pub use error::{QscError, QscResult};
pub use gate::{Complex, Gate};
pub use state::{CollapseResult, State, estimate_memory_usage};
