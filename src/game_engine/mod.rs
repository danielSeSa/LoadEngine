//! Game Engine workspace.
//! `logic/` = scene, entities, meshes, scene files (no egui drawing);
//! `render/` = GPU scene renderer (wgpu); `ui/` = egui panels, viewports and input.

pub mod logic;
pub mod render;
pub mod ui;
