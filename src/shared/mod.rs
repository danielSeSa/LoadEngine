//! Code used by two or more workspaces. A workspace may depend on `shared`,
//! but `shared` never depends on a workspace.
//

pub mod geometry;
pub mod image_io;
pub mod texture;
