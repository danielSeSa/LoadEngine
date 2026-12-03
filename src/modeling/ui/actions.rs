//! Every command of the Modeling workspace in one place. The menu bar, the tool shelf,
//! the context menu and the command search all produce an `Act`; `run` executes it.

use glam::Vec3;

use crate::game_engine::logic::{GameState, OrbitCam};
use crate::modeling::logic::{Cmd, ModalKind, ModelState, PrimKind, SelMode};

use super::set_view;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Act {
    // File
    NewMesh,
    ImportObj,
    ExportObj,
    SendAsNew,
    Detach,
    BackToGame,
    // Edit
    Undo,
    Redo,
    Duplicate,
    Delete,
    Dissolve,
    Grab,
    Rotate,
    Scale,
    Proportional,
    Snap,
    // Select
    SelectAll,
    SelectNone,
    SelectInvert,
    SelectLinked,
    SelectMore,
    SelectLess,
    SelectRandom,
    SelectBoundary,
    SelectRing,
    Mode(SelMode),
    // Add
    Add(PrimKind),
    // Mesh
    Extrude,
    Inset,
    LoopCut,
    Fill,
    Subdivide,
    SubdivideFlat,
    Bridge,
    Spin,
    Inflate,
    Collapse,
    MergeCursor,
    Poke,
    Triangulate,
    Solidify,
    MergeCenter,
    MergeDistance,
    FlipNormals,
    RecalcNormals,
    SmoothVerts,
    Mirror(usize),
    ToSphere,
    OriginCenter,
    OriginBottom,
    Separate,
    Cleanup,
    FitUnit,
    // Selection tools
    SnapGrid,
    Align(usize),
    Randomize,
    ToOrigin,
    CursorToSelected,
    CursorToOrigin,
    ApplyModifiers,
    // View
    ToggleSolid,
    ToggleEdges,
    ToggleXray,
    ToggleSmooth,
    ToggleOrtho,
    ToggleGrid,
    ToggleNormals,
    ToggleCull,
    ToggleMaterial,
    ToggleContext,
    View(usize, bool),
    FrameSelected,
    FrameAll,
    ResetView,
    // Layout
    ToggleTools,
    ToggleProps,
    ToggleStatus,
    ToggleStats,
    ToggleHints,
    ResetLayout,
    // Help
    ShowHelp,
    ShowQuickStart,
    ShowAbout,
    ShowPalette,
}

/// UI-only settings of this workspace (kept in egui memory for the session).
#[derive(Clone)]
pub struct MPrefs {
    pub tools: bool,
    pub props: bool,
    pub status: bool,
    pub stats: bool,
    pub hints: bool,
    /// Active tab of the Properties panel.
    pub tab: usize,
    /// Where the Shift+A add popup is open (screen position).
    pub add_menu: Option<egui::Pos2>,
    pub tool: Option<ModalKind>,
    pub gizmo_drag: bool,

    pub help: bool,
    pub quickstart: bool,
    pub about: bool,
    pub obj: bool,
    pub palette: bool,
    pub palette_q: String,
    pub palette_sel: usize,

    pub recent: Vec<String>,
    pub sel_ratio: f32,
    pub grid_step: f32,
    pub rand_amt: f32,
    pub spin_axis: usize,
    pub spin_angle: f32,
    pub spin_steps: usize,
    pub inflate_amt: f32,
}

impl Default for MPrefs {
    fn default() -> Self {
        Self {
            tools: true,
            props: true,
            status: true,
            stats: true,
            hints: true,
            tab: 1,
            add_menu: None,
            help: false,
            quickstart: false,
            about: false,
            obj: false,
            palette: false,
            tool: None,
            gizmo_drag: false,
            palette_q: String::new(),
            palette_sel: 0,
            recent: Vec::new(),
            sel_ratio: 0.5,
            grid_step: 0.25,
            rand_amt: 0.05,
            spin_axis: 1,
            spin_angle: 360.0,
            spin_steps: 12,
            inflate_amt: 0.1,
        }
    }
}

const PREFS_ID: &str = "modeling_ui_prefs";

impl MPrefs {
    pub fn load(ctx: &egui::Context) -> Self {
        ctx.data(|d| d.get_temp::<MPrefs>(egui::Id::new(PREFS_ID))).unwrap_or_default()
    }

    pub fn save(&self, ctx: &egui::Context) {
        let v = self.clone();
        ctx.data_mut(|d| d.insert_temp(egui::Id::new(PREFS_ID), v));
    }

    pub fn remember_path(&mut self, p: &str) {
        self.recent.retain(|x| x != p);
        self.recent.insert(0, p.to_string());
        self.recent.truncate(8);
    }
}

/// Check mark state for toggle-like commands.
pub fn checked(act: Act, ms: &ModelState, p: &MPrefs) -> Option<bool> {
    Some(match act {
        Act::Proportional => ms.proportional,
        Act::Snap => ms.snap,
        Act::Mode(m) => ms.mode == m,
        Act::ToggleSolid => ms.solid,
        Act::ToggleEdges => ms.show_edges,
        Act::ToggleXray => ms.xray,
        Act::ToggleSmooth => ms.smooth_shade,
        Act::ToggleOrtho => ms.ortho,
        Act::ToggleGrid => ms.grid,
        Act::ToggleNormals => ms.normals,
        Act::ToggleCull => ms.cull,
        Act::ToggleMaterial => ms.material,
        Act::ToggleContext => ms.show_context,
        Act::ToggleTools => p.tools,
        Act::ToggleProps => p.props,
        Act::ToggleStatus => p.status,
        Act::ToggleStats => p.stats,
        Act::ToggleHints => p.hints,
        _ => return None,
    })
}

pub fn enabled(act: Act, ms: &ModelState) -> bool {
    let sel = !ms.mesh.sel_v.is_empty();
    match act {
        Act::Undo => !ms.undo.is_empty(),
        Act::Redo => !ms.redo.is_empty(),
        Act::ApplyModifiers => ms.mirror.iter().any(|&m| m) || ms.subsurf > 0,
        Act::Grab
        | Act::Rotate
        | Act::Scale
        | Act::Extrude
        | Act::Inset
        | Act::Duplicate
        | Act::Delete
        | Act::Dissolve
        | Act::MergeCenter
        | Act::Separate
        | Act::SnapGrid
        | Act::Align(_)
        | Act::Randomize
        | Act::ToOrigin
        | Act::CursorToSelected
        | Act::Bridge
        | Act::Spin
        | Act::Collapse
        | Act::MergeCursor
        | Act::SelectRing => sel,
        _ => true,
    }
}

/// Executes a command. Returns true when the user wants to go back to the Game Engine.
pub fn run(act: Act, ms: &mut ModelState, gs: &mut GameState, p: &mut MPrefs) -> bool {
    match act {
        Act::NewMesh => ms.clear_mesh(),
        Act::ImportObj | Act::ExportObj => p.obj = true,
        Act::SendAsNew => ms.send_as_new(gs),
        Act::Detach => ms.detach(),
        Act::BackToGame => return true,

        Act::Undo => ms.undo(),
        Act::Redo => ms.redo(),
        Act::Duplicate => ms.cmd = Some(Cmd::Duplicate),
        Act::Delete => ms.op_delete(),
        Act::Dissolve => ms.op_dissolve(),
        Act::Grab => ms.cmd = Some(Cmd::Grab),
        Act::Rotate => ms.cmd = Some(Cmd::Rotate),
        Act::Scale => ms.cmd = Some(Cmd::Scale),
        Act::Proportional => ms.proportional = !ms.proportional,
        Act::Snap => ms.snap = !ms.snap,

        Act::SelectAll => ms.select_all(),
        Act::SelectNone => ms.select_none(),
        Act::SelectInvert => ms.select_invert(),
        Act::SelectLinked => ms.select_linked(),
        Act::SelectMore => ms.select_more(),
        Act::SelectLess => ms.select_less(),
        Act::SelectRandom => ms.select_random_ratio(p.sel_ratio),
        Act::SelectBoundary => ms.select_boundary_edges(),
        Act::SelectRing => ms.select_ring_edges(),
        Act::Mode(m) => ms.set_mode(m),

        Act::Add(k) => ms.add_primitive(k),

        Act::Extrude => ms.cmd = Some(Cmd::Extrude),
        Act::Inset => ms.cmd = Some(Cmd::Inset),
        Act::LoopCut => ms.op_loop_cut(),
        Act::Fill => ms.op_fill(),
        Act::Subdivide => ms.op_subdivide(),
        Act::SubdivideFlat => ms.op_subdivide_flat(),
        Act::Bridge => ms.op_bridge(),
        Act::Spin => ms.op_spin(p.spin_axis, p.spin_angle, p.spin_steps),
        Act::Inflate => ms.op_inflate(p.inflate_amt),
        Act::Collapse => ms.op_collapse(),
        Act::MergeCursor => ms.op_merge_cursor(),
        Act::Poke => ms.op_poke(),
        Act::Triangulate => ms.op_triangulate(),
        Act::Solidify => ms.op_solidify(),
        Act::MergeCenter => ms.op_merge_center(),
        Act::MergeDistance => ms.op_weld(),
        Act::FlipNormals => ms.op_flip(),
        Act::RecalcNormals => ms.op_recalc(),
        Act::SmoothVerts => ms.op_smooth(),
        Act::Mirror(axis) => ms.op_mirror(axis),
        Act::ToSphere => ms.op_to_sphere(),
        Act::OriginCenter => ms.op_recenter(),
        Act::OriginBottom => ms.op_origin_bottom(),
        Act::Separate => ms.op_separate(gs),
        Act::Cleanup => ms.op_cleanup(),
        Act::FitUnit => ms.op_fit_unit(),

        Act::SnapGrid => ms.op_snap_grid(p.grid_step),
        Act::Align(axis) => ms.op_align(axis),
        Act::Randomize => ms.op_randomize(p.rand_amt),
        Act::ToOrigin => ms.op_to_origin(),
        Act::CursorToSelected => ms.cursor_to_selected(),
        Act::CursorToOrigin => ms.cursor = Vec3::ZERO,
        Act::ApplyModifiers => ms.apply_modifiers(),

        Act::ToggleSolid => ms.solid = !ms.solid,
        Act::ToggleEdges => ms.show_edges = !ms.show_edges,
        Act::ToggleXray => ms.xray = !ms.xray,
        Act::ToggleSmooth => ms.smooth_shade = !ms.smooth_shade,
        Act::ToggleOrtho => ms.ortho = !ms.ortho,
        Act::ToggleGrid => ms.grid = !ms.grid,
        Act::ToggleNormals => ms.normals = !ms.normals,
        Act::ToggleCull => ms.cull = !ms.cull,
        Act::ToggleMaterial => ms.material = !ms.material,
        Act::ToggleContext => ms.show_context = !ms.show_context,
        Act::View(axis, positive) => set_view(ms, axis, if positive { 1.0 } else { -1.0 }),
        Act::FrameSelected => ms.frame_selected(),
        Act::FrameAll => ms.frame_all(),
        Act::ResetView => {
            let mut c = OrbitCam::new();
            c.target = Vec3::ZERO;
            c.dist = 4.0;
            ms.cam = c;
            ms.frame_all();
        }

        Act::ToggleTools => p.tools = !p.tools,
        Act::ToggleProps => p.props = !p.props,
        Act::ToggleStatus => p.status = !p.status,
        Act::ToggleStats => p.stats = !p.stats,
        Act::ToggleHints => p.hints = !p.hints,
        Act::ResetLayout => {
            p.tools = true;
            p.props = true;
            p.status = true;
            p.stats = true;
            p.hints = true;
        }

        Act::ShowHelp => p.help = true,
        Act::ShowQuickStart => p.quickstart = true,
        Act::ShowAbout => p.about = true,
        Act::ShowPalette => {
            p.palette = true;
            p.palette_q.clear();
            p.palette_sel = 0;
        }
    }
    false
}

// =====================================================================
//  Catalog (used by the command search)
// =====================================================================

pub struct ActInfo {
    pub act: Act,
    pub cat: &'static str,
    pub name: &'static str,
    pub key: &'static str,
}

fn i(act: Act, cat: &'static str, name: &'static str, key: &'static str) -> ActInfo {
    ActInfo { act, cat, name, key }
}

pub fn catalog() -> Vec<ActInfo> {
    vec![
        i(Act::NewMesh, "File", "New (clear mesh)", ""),
        i(Act::ImportObj, "File", "Import OBJ…", ""),
        i(Act::ExportObj, "File", "Export OBJ…", ""),
        i(Act::SendAsNew, "File", "Send to Game Engine as new object", ""),
        i(Act::Detach, "File", "Detach from object", ""),
        i(Act::BackToGame, "File", "Back to Game Engine", "Tab"),
        i(Act::Undo, "Edit", "Undo", "Ctrl+Z"),
        i(Act::Redo, "Edit", "Redo", "Ctrl+Y"),
        i(Act::Duplicate, "Edit", "Duplicate", "Shift+D"),
        i(Act::Delete, "Edit", "Delete", "X"),
        i(Act::Dissolve, "Edit", "Dissolve edges", "Ctrl+X"),
        i(Act::Grab, "Transform", "Grab / move", "G"),
        i(Act::Rotate, "Transform", "Rotate", "R"),
        i(Act::Scale, "Transform", "Scale", "S"),
        i(Act::Proportional, "Transform", "Proportional editing", "O"),
        i(Act::Snap, "Transform", "Snap", "Ctrl (hold)"),
        i(Act::SelectAll, "Select", "All", "A"),
        i(Act::SelectNone, "Select", "None", "Alt+A"),
        i(Act::SelectInvert, "Select", "Invert", "Ctrl+I"),
        i(Act::SelectLinked, "Select", "Linked", "L"),
        i(Act::SelectMore, "Select", "More", ""),
        i(Act::SelectLess, "Select", "Less", ""),
        i(Act::SelectRandom, "Select", "Random", ""),
        i(Act::SelectBoundary, "Select", "Boundary (open edges)", ""),
        i(Act::SelectRing, "Select", "Edge ring", ""),
        i(Act::Mode(SelMode::Vertex), "Select", "Vertex mode", "1"),
        i(Act::Mode(SelMode::Edge), "Select", "Edge mode", "2"),
        i(Act::Mode(SelMode::Face), "Select", "Face mode", "3"),
        i(Act::Add(PrimKind::Cube), "Add", "Cube", ""),
        i(Act::Add(PrimKind::Grid), "Add", "Grid", ""),
        i(Act::Add(PrimKind::Sphere), "Add", "UV Sphere", ""),
        i(Act::Add(PrimKind::Cylinder), "Add", "Cylinder", ""),
        i(Act::Add(PrimKind::Cone), "Add", "Cone", ""),
        i(Act::Add(PrimKind::Torus), "Add", "Torus", ""),
        i(Act::Extrude, "Mesh", "Extrude", "E"),
        i(Act::Inset, "Mesh", "Inset", "I"),
        i(Act::LoopCut, "Mesh", "Loop cut", "Ctrl+R"),
        i(Act::Fill, "Mesh", "Fill", "F"),
        i(Act::SubdivideFlat, "Mesh", "Subdivide", ""),
        i(Act::Subdivide, "Mesh", "Subdivide smooth (Catmull-Clark)", ""),
        i(Act::Bridge, "Mesh", "Bridge edge loops", ""),
        i(Act::Spin, "Mesh", "Spin (lathe)", ""),
        i(Act::Inflate, "Mesh", "Shrink / Fatten", ""),
        i(Act::Collapse, "Mesh", "Collapse edges", ""),
        i(Act::MergeCursor, "Mesh", "Merge at 3D cursor", ""),
        i(Act::Poke, "Mesh", "Poke faces", ""),
        i(Act::Triangulate, "Mesh", "Triangulate", ""),
        i(Act::Solidify, "Mesh", "Solidify", ""),
        i(Act::MergeCenter, "Mesh", "Merge at center", "M"),
        i(Act::MergeDistance, "Mesh", "Merge by distance", ""),
        i(Act::FlipNormals, "Mesh", "Flip normals", ""),
        i(Act::RecalcNormals, "Mesh", "Recalculate normals", "Shift+N"),
        i(Act::SmoothVerts, "Mesh", "Smooth vertices", ""),
        i(Act::Mirror(0), "Mesh", "Mirror X (apply)", ""),
        i(Act::Mirror(1), "Mesh", "Mirror Y (apply)", ""),
        i(Act::Mirror(2), "Mesh", "Mirror Z (apply)", ""),
        i(Act::ToSphere, "Mesh", "To sphere", ""),
        i(Act::OriginCenter, "Mesh", "Origin to center", ""),
        i(Act::OriginBottom, "Mesh", "Origin to bottom", ""),
        i(Act::Separate, "Mesh", "Separate selection to new object", ""),
        i(Act::Cleanup, "Mesh", "Remove loose vertices", ""),
        i(Act::FitUnit, "Mesh", "Fit to unit size", ""),
        i(Act::SnapGrid, "Selection", "Snap to grid", ""),
        i(Act::Align(0), "Selection", "Align to X", ""),
        i(Act::Align(1), "Selection", "Align to Y", ""),
        i(Act::Align(2), "Selection", "Align to Z", ""),
        i(Act::Randomize, "Selection", "Randomize", ""),
        i(Act::ToOrigin, "Selection", "Move to origin", ""),
        i(Act::CursorToSelected, "Selection", "3D cursor to selection", ""),
        i(Act::CursorToOrigin, "Selection", "3D cursor to origin", ""),
        i(Act::ApplyModifiers, "Modifiers", "Apply modifiers", ""),
        i(Act::ToggleSolid, "View", "Solid shading", ""),
        i(Act::ToggleEdges, "View", "Show edges", ""),
        i(Act::ToggleXray, "View", "X-Ray", "Alt+Z"),
        i(Act::ToggleSmooth, "View", "Smooth shading", ""),
        i(Act::ToggleOrtho, "View", "Orthographic / perspective", "5"),
        i(Act::ToggleGrid, "View", "Grid", ""),
        i(Act::ToggleNormals, "View", "Face normals", ""),
        i(Act::ToggleCull, "View", "Backface culling", ""),
        i(Act::ToggleMaterial, "View", "Material color", ""),
        i(Act::ToggleContext, "View", "Show other scene objects", ""),
        i(Act::View(2, true), "View", "Front view", ""),
        i(Act::View(2, false), "View", "Back view", ""),
        i(Act::View(0, true), "View", "Right view", ""),
        i(Act::View(0, false), "View", "Left view", ""),
        i(Act::View(1, true), "View", "Top view", ""),
        i(Act::View(1, false), "View", "Bottom view", ""),
        i(Act::FrameSelected, "View", "Frame selected", "Home"),
        i(Act::FrameAll, "View", "Frame all", ""),
        i(Act::ResetView, "View", "Reset view", ""),
        i(Act::ToggleTools, "Layout", "Tool shelf", ""),
        i(Act::ToggleProps, "Layout", "Properties panel", ""),
        i(Act::ToggleStatus, "Layout", "Status bar", ""),
        i(Act::ToggleStats, "Layout", "Viewport info text", ""),
        i(Act::ToggleHints, "Layout", "Key hints in status bar", ""),
        i(Act::ResetLayout, "Layout", "Reset layout", ""),
        i(Act::ShowHelp, "Help", "Keyboard shortcuts", "F1"),
        i(Act::ShowQuickStart, "Help", "Quick start", ""),
        i(Act::ShowAbout, "Help", "About Modeling", ""),
    ]
}