pub mod config;
#[cfg(windows)]
pub mod diagnostics;
#[cfg(windows)]
mod home;
pub mod imaging;
pub mod logic;
pub mod ocr;
pub mod paths;
pub use paths::package_root;
#[cfg(windows)]
pub mod platform;
#[cfg(windows)]
pub mod runtime;
pub mod statistics;
