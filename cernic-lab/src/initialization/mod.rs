//! LAB-004: controlled abstract initialization. Trusted assumptions are not
//! ownership proofs; no native memory, destructor execution, or loan solver.
mod model;
pub use model::*;
mod evidence;
pub use evidence::*;
