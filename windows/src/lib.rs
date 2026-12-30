#[cfg(windows)]
pub mod antigravity;
#[cfg(windows)]
mod codex;
pub mod advice;
pub mod cache;
pub mod charms;
pub mod docking;
pub mod festival;
pub mod layout;
pub mod motion;
pub mod paint;
pub mod plan;
pub mod refresh;
pub mod resets;
mod reset_timing;
pub mod sources;
#[cfg(windows)]
pub mod capsule;
#[cfg(windows)]
pub mod app;
#[cfg(windows)]
pub mod landing;
#[cfg(windows)]
pub mod menu;
#[cfg(windows)]
pub mod letter;
#[cfg(windows)]
pub mod panel;
#[cfg(windows)]
pub mod system;
#[cfg(windows)]
pub mod text;
pub mod updates;
pub mod view;
pub mod when;
