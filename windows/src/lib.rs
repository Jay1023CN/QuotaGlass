#[cfg(windows)]
mod antigravity;
pub mod festival;
pub mod layout;
pub mod motion;
pub mod paint;
pub mod plan;
pub mod refresh;
pub mod resets;
pub mod sources;
#[cfg(windows)]
pub mod capsule;
#[cfg(windows)]
pub mod app;
#[cfg(windows)]
pub mod panel;
#[cfg(windows)]
pub mod system;
#[cfg(windows)]
pub mod text;
pub mod view;
pub mod when;

pub mod update_catalog;
#[cfg(windows)]
pub mod updater;

#[cfg(windows)]
pub mod glass_menu;
