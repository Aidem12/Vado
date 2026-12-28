//! Vado for Windows and Linux, without its window: see docs/protocol.md.
pub mod bluetooth;
pub mod border;
#[cfg(windows)]
pub mod capture;
pub mod clipboard;
pub mod files;
#[cfg(target_os = "linux")]
pub mod hands;
pub mod identity;
pub mod input;
#[cfg(target_os = "linux")]
pub mod install;
pub mod keys;
pub mod linking;
pub mod network;
pub mod pairing;
pub mod service;
pub mod session;
#[cfg_attr(windows, path = "system/windows.rs")]
#[cfg_attr(target_os = "linux", path = "system/linux.rs")]
pub mod system;
pub mod tls;
pub mod wire;
