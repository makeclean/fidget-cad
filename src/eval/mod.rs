pub mod clash;
pub mod lower;

#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
pub type DefaultFunction = fidget::jit::JitFunction;
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
pub type DefaultFunction = fidget::vm::VmFunction;

pub type DefaultShape = fidget::shape::Shape<DefaultFunction>;

pub use clash::{ClashReport, detect_level_clashes};
pub use lower::{LowerError, apply_transform, lower_expr, lower_volume_in_parent};
