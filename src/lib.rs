pub mod config;
#[cfg(windows)]
pub mod diagnostics;
#[cfg(any(windows, test))]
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
#[cfg(all(test, not(windows)))]
#[path = "runtime/flow.rs"]
mod search_flow;
pub mod statistics;
