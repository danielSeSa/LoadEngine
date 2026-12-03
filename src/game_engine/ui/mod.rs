//! egui drawing and input for the Game Engine workspace.
//! `panels` = toolbar, hierarchy, inspector, project/console; `menu` = menu bar, status bar, dialogs;
//! `viewport` = 3D view; `viewport2d` + `inspector2d` = 2D mode.

pub mod inspector2d;
pub mod menu;
pub mod panels;
pub mod viewport;
pub mod viewport2d;

pub use panels::draw;
