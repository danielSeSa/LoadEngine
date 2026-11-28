//! Scene files (`.lescene`): a plain-text, human-readable format.
//! Textures used by the scene are written as PNG files into `<scene name>_assets/`
//! next to the scene file; custom (modeled) meshes are stored inside the scene file.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use glam::Vec3;

use super::gui::{Cam2D, GameDialog, Pending, SCENE_EXT};
use super::mesh::Primitive;
use super::{Component, EntityId, GameState, LightKind, PlayMode, Scene, ShapeKind2D};

const MAGIC: &str = "LOADENGINE-SCENE";

fn prim_token(p: Primitive) -> String {
    match p {
        Primitive::Custom(i) => format!("Custom:{i}"),
        other => other.name().to_string(),
    }
}

fn parse_prim(tok: &str) -> Option<Primitive> {
    if let Some(n) = tok.strip_prefix("Custom:") {
        return n.parse().ok().map(Primitive::Custom);
    }
    Primitive::ALL.into_iter().find(|p| p.name() == tok)
}

fn sanitize(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    if s.is_empty() { "texture".to_string() } else { s }
}

// =====================================================================
//  Scene lifecycle on GameState
// =====================================================================

impl GameState {
    /// True when the scene differs from the last saved/opened state (only while editing).
    pub fn is_dirty(&self) -> bool {
        self.mode == PlayMode::Edit && self.saved.as_ref().map_or(false, |s| *s != self.scene)
    }

    pub fn scene_name(&self) -> String {
        match &self.scene_path {
            Some(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            None => "Untitled scene".to_string(),
        }
    }

    fn reset_session(&mut self) {
        if self.mode != PlayMode::Edit {
            self.stop();
        }
        self.selected = None;
        self.undo.clear();
        self.redo.clear();
        self.collapsed.clear();
        self.gizmo = None;
        self.before = None;
        self.in_gesture = false;
        self.backup = None;
        self.vel.clear();
        self.gui.drag2d = None;
        self.gui.painting = false;
    }

    pub fn new_scene(&mut self, mode2d: bool) {
        self.reset_session();
        self.mode2d = mode2d;
        self.scene = if mode2d { Scene::new_2d() } else { Scene::demo() };
        self.scene_path = None;
        self.saved = Some(self.scene.clone());
        self.gui.cam2d = Cam2D::new();
        self.cam = super::OrbitCam::new();
        self.log(if mode2d { "New 2D scene" } else { "New 3D scene" });
        self.gui.say(if mode2d { "New 2D scene created" } else { "New 3D scene created" });
    }

    /// Asks about unsaved changes first when needed.
    pub fn request_new(&mut self, mode2d: bool) {
        if self.is_dirty() {
            self.gui.dlg = GameDialog::Unsaved(Pending::NewScene(mode2d));
        } else {
            self.new_scene(mode2d);
        }
    }

    pub fn request_open(&mut self, path: PathBuf) {
        if self.is_dirty() {
            self.gui.dlg = GameDialog::Unsaved(Pending::OpenScene(path));
        } else {
            self.open_and_report(path);
        }
    }

    pub fn open_and_report(&mut self, path: PathBuf) {
        match self.open_scene(path.clone()) {
            Ok(()) => self.gui.say(format!("Opened {}", self.scene_name())),
            Err(e) => {
                self.log(format!("✖ {e}"));
                self.gui.say(format!("Could not open the scene: {e}"));
            }
        }
    }

    pub fn do_pending(&mut self, p: Pending) {
        match p {
            Pending::NewScene(m) => self.new_scene(m),
            Pending::OpenScene(path) => self.open_and_report(path),
        }
    }

    /// Ctrl+S: saves to the known path, or opens "Save as".
    pub fn quick_save(&mut self) {
        match self.scene_path.clone() {
            Some(p) => self.save_and_report(p),
            None => self.open_save_as(),
        }
    }

    pub fn open_save_as(&mut self) {
        let name = match &self.scene_path {
            Some(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            None => format!("scene.{SCENE_EXT}"),
        };
        self.gui.browser.start(&[SCENE_EXT], &name);
        if let Some(parent) = self.scene_path.as_ref().and_then(|p| p.parent()) {
            if parent.is_dir() && !parent.as_os_str().is_empty() {
                self.gui.browser.go(parent.to_path_buf());
            }
        }
        self.gui.dlg = GameDialog::SaveAs;
    }

    pub fn save_and_report(&mut self, path: PathBuf) {
        match self.save_scene_to(path) {
            Ok(()) => self.gui.say(format!("Saved {}", self.scene_name())),
            Err(e) => {
                self.log(format!("✖ {e}"));
                self.gui.say(format!("Could not save: {e}"));
            }
        }
    }

    pub fn import_texture(&mut self, path: &Path) -> Result<u32, String> {
        let (w, h, rgba) = crate::image_editor::io::load(path)?;
        let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "texture".into());
        let id = self.textures.insert(&name, w, h, rgba);
        self.log(format!("Imported texture '{name}' ({w}x{h})"));
        Ok(id)
    }

    // ---------- 2D object creation ----------

    pub fn create_sprite(&mut self, parent: Option<EntityId>) -> EntityId {
        self.create("Sprite", vec![Component::default_sprite()], parent)
    }

    pub fn create_tilemap(&mut self, parent: Option<EntityId>) -> EntityId {
        let id = self.create("Tilemap", vec![Component::default_tilemap()], parent);
        // start at the lower-left of the view so the grid is visible
        if parent.is_none() {
            if let Some(e) = self.scene.get_mut(id) {
                e.pos = Vec3::new(-10.0, -6.0, 0.0);
            }
        }
        self.gui.painting = true;
        id
    }

    // =================================================================
    //  Save
    // =================================================================

    pub fn save_scene_to(&mut self, path: PathBuf) -> Result<(), String> {
        let path = if path.extension().is_none() { path.with_extension(SCENE_EXT) } else { path };
        let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "scene".into());
        let assets_name = format!("{stem}_assets");

        let mut tex_ids: BTreeSet<u32> = BTreeSet::new();
        let mut mesh_ids: BTreeSet<u32> = BTreeSet::new();
        for e in &self.scene.entities {
            for c in &e.components {
                match c {
                    Component::Texture { id, .. } if *id != 0 => {
                        tex_ids.insert(*id);
                    }
                    Component::Sprite { tex, .. } | Component::Tilemap { tex, .. } if *tex != 0 => {
                        tex_ids.insert(*tex);
                    }
                    Component::Mesh { prim: Primitive::Custom(i), .. } => {
                        mesh_ids.insert(*i);
                    }
                    _ => {}
                }
            }
        }

        let mut s = String::new();
        let _ = writeln!(s, "{MAGIC} 1");
        let _ = writeln!(s, "mode {}", if self.mode2d { "2d" } else { "3d" });
        let c2 = &self.gui.cam2d;
        let _ = writeln!(s, "cam2d {} {} {}", c2.pos[0], c2.pos[1], c2.zoom);
        let c = &self.cam;
        let _ = writeln!(s, "cam {} {} {} {} {} {} {}", c.yaw, c.pitch, c.dist, c.target.x, c.target.y, c.target.z, c.fov);

        // textures -> PNG files
        if !tex_ids.is_empty() {
            fs::create_dir_all(dir.join(&assets_name)).map_err(|e| e.to_string())?;
        }
        for id in &tex_ids {
            let Some(td) = self.textures.get(*id) else { continue };
            let file = format!("{}_{}.png", sanitize(&td.name), id);
            crate::image_editor::io::save(&dir.join(&assets_name).join(&file), td.w, td.h, &td.rgba)?;
            let _ = writeln!(s, "texture {id} {assets_name}/{file}");
        }

        // custom meshes
        for id in &mesh_ids {
            let m = self.meshes.get(Primitive::Custom(*id));
            let _ = writeln!(s, "mesh {id} {}", if m.double_sided { 1 } else { 0 });
            for v in &m.verts {
                let _ = writeln!(s, "v {} {} {}", v.x, v.y, v.z);
            }
            for f in &m.faces {
                let idx: Vec<String> = f.iter().map(|i| i.to_string()).collect();
                let _ = writeln!(s, "f {}", idx.join(" "));
            }
            let _ = writeln!(s, "endmesh");
        }

        // entities
        for e in &self.scene.entities {
            let _ = writeln!(s, "entity {}", e.id);
            let _ = writeln!(s, "name {}", e.name.replace(['\n', '\r'], " "));
            match e.parent {
                Some(p) => {
                    let _ = writeln!(s, "parent {p}");
                }
                None => {
                    let _ = writeln!(s, "parent -");
                }
            }
            let _ = writeln!(s, "active {}", if e.active { 1 } else { 0 });
            let _ = writeln!(s, "pos {} {} {}", e.pos.x, e.pos.y, e.pos.z);
            let _ = writeln!(s, "rot {} {} {}", e.rot.x, e.rot.y, e.rot.z);
            let _ = writeln!(s, "scale {} {} {}", e.scale.x, e.scale.y, e.scale.z);
            for c in &e.components {
                match c {
                    Component::Mesh { prim, color } => {
                        let _ = writeln!(s, "c mesh {} {} {} {}", prim_token(*prim), color[0], color[1], color[2]);
                    }
                    Component::Texture { id, tiling } => {
                        let _ = writeln!(s, "c texture {id} {tiling}");
                    }
                    Component::Light { kind, color, intensity } => {
                        let k = if *kind == LightKind::Point { "Point" } else { "Directional" };
                        let _ = writeln!(s, "c light {k} {} {} {} {intensity}", color[0], color[1], color[2]);
                    }
                    Component::Camera { fov } => {
                        let _ = writeln!(s, "c camera {fov}");
                    }
                    Component::Script { path } => {
                        let _ = writeln!(s, "c script {path}");
                    }
                    Component::Spin { speed } => {
                        let _ = writeln!(s, "c spin {speed}");
                    }
                    Component::Rigidbody { gravity, bounce } => {
                        let _ = writeln!(s, "c rigidbody {} {bounce}", if *gravity { 1 } else { 0 });
                    }
                    Component::Sprite { tex, color, size, cols, rows, frame, fps, flip_x, flip_y, layer } => {
                        let _ = writeln!(
                            s,
                            "c sprite {tex} {} {} {} {} {} {} {cols} {rows} {frame} {fps} {} {} {layer}",
                            color[0],
                            color[1],
                            color[2],
                            color[3],
                            size[0],
                            size[1],
                            if *flip_x { 1 } else { 0 },
                            if *flip_y { 1 } else { 0 }
                        );
                    }
                    Component::Shape2D { kind, color, size } => {
                        let _ = writeln!(
                            s,
                            "c shape2d {} {} {} {} {} {} {}",
                            kind.name(),
                            color[0],
                            color[1],
                            color[2],
                            color[3],
                            size[0],
                            size[1]
                        );
                    }
                    Component::UIPanel { color, size, border_radius } => {
                        let _ = writeln!(
                            s,
                            "c uipanel {} {} {} {} {} {} {border_radius}",
                            color[0],
                            color[1],
                            color[2],
                            color[3],
                            size[0],
                            size[1]
                        );
                    }
                    Component::UIButton { text, bg_color, text_color, size } => {
                        let clean_text = text.replace(['\n', '\r'], " ");
                        let _ = writeln!(
                            s,
                            "c uibutton {} {} {} {} {} {} {} {} {} {} {clean_text}",
                            bg_color[0],
                            bg_color[1],
                            bg_color[2],
                            bg_color[3],
                            text_color[0],
                            text_color[1],
                            text_color[2],
                            text_color[3],
                            size[0],
                            size[1]
                        );
                    }
                    Component::Tilemap { tex, cols, rows, width, height, cell, layer, tiles } => {
                        let _ = writeln!(s, "c tilemap {tex} {cols} {rows} {width} {height} {cell} {layer}");
                        let t: Vec<String> = tiles.iter().map(|v| v.to_string()).collect();
                        let _ = writeln!(s, "tiles {}", t.join(","));
                    }
                }
            }
            let _ = writeln!(s, "end");
        }

        if !dir.as_os_str().is_empty() {
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        }
        fs::write(&path, s).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        self.scene_path = Some(path.clone());
        self.saved = Some(self.scene.clone());
        self.gui.add_recent(path);
        self.log(format!("💾 Saved scene '{}'", self.scene_name()));
        Ok(())
    }

    // =================================================================
    //  Open
    // =================================================================

    pub fn open_scene(&mut self, path: PathBuf) -> Result<(), String> {
        let text = fs::read_to_string(&path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
        let parsed = parse(&text)?;
        let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();

        self.reset_session();
        let mut warnings: Vec<String> = Vec::new();

        // textures
        let mut tmap: HashMap<u32, u32> = HashMap::new();
        for (fid, rel) in &parsed.textures {
            let p = dir.join(rel);
            match crate::image_editor::io::load(&p) {
                Ok((w, h, rgba)) => {
                    let name = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "texture".into());
                    let nid = self.textures.insert(&name, w, h, rgba);
                    tmap.insert(*fid, nid);
                }
                Err(e) => {
                    warnings.push(format!("texture {rel}: {e}"));
                    tmap.insert(*fid, 0);
                }
            }
        }
        // custom meshes
        let mut mmap: HashMap<u32, u32> = HashMap::new();
        for m in parsed.meshes {
            let nid = self.alloc_model_id();
            self.meshes.set_custom(nid, m.verts, m.faces, m.double_sided);
            mmap.insert(m.id, nid);
        }

        // entities
        let mut scene = Scene::empty();
        let mut idmap: HashMap<u64, EntityId> = HashMap::new();
        let mut parents: Vec<(u64, u64)> = Vec::new();
        for pe in parsed.entities {
            let mut comps = pe.comps;
            for c in comps.iter_mut() {
                remap(c, &tmap, &mmap);
            }
            let id = scene.spawn(&pe.name, comps, pe.pos);
            idmap.insert(pe.fid, id);
            if let Some(p) = pe.parent {
                parents.push((pe.fid, p));
            }
            if let Some(e) = scene.get_mut(id) {
                e.rot = pe.rot;
                e.scale = pe.scale;
                e.active = pe.active;
            }
        }
        for (child, parent) in parents {
            if let (Some(c), Some(p)) = (idmap.get(&child), idmap.get(&parent)) {
                if let Some(e) = scene.get_mut(*c) {
                    e.parent = Some(*p);
                }
            }
        }

        self.scene = scene;
        self.mode2d = parsed.mode2d;
        self.gui.cam2d = match parsed.cam2d {
            Some(c) => Cam2D { pos: [c[0], c[1]], zoom: c[2].clamp(2.0, 1024.0) },
            None => Cam2D::new(),
        };
        if let Some(c) = parsed.cam {
            self.cam.yaw = c[0];
            self.cam.pitch = c[1];
            self.cam.dist = c[2];
            self.cam.target = Vec3::new(c[3], c[4], c[5]);
            self.cam.fov = c[6];
        }
        self.scene_path = Some(path.clone());
        self.saved = Some(self.scene.clone());
        self.gui.add_recent(path);
        for w in warnings {
            self.log(format!("⚠ {w}"));
        }
        self.log(format!("📂 Opened scene '{}'", self.scene_name()));
        Ok(())
    }
}

fn remap(c: &mut Component, tmap: &HashMap<u32, u32>, mmap: &HashMap<u32, u32>) {
    match c {
        Component::Texture { id, .. } => *id = tmap.get(id).copied().unwrap_or(0),
        Component::Sprite { tex, .. } | Component::Tilemap { tex, .. } => *tex = tmap.get(tex).copied().unwrap_or(0),
        Component::Mesh { prim, .. } => {
            if let Primitive::Custom(i) = *prim {
                *prim = match mmap.get(&i) {
                    Some(n) => Primitive::Custom(*n),
                    None => Primitive::Cube,
                };
            }
        }
        _ => {}
    }
}

// =====================================================================
//  Parser
// =====================================================================

struct PMesh {
    id: u32,
    double_sided: bool,
    verts: Vec<Vec3>,
    faces: Vec<Vec<usize>>,
}

struct PEntity {
    fid: u64,
    name: String,
    parent: Option<u64>,
    active: bool,
    pos: Vec3,
    rot: Vec3,
    scale: Vec3,
    comps: Vec<Component>,
}

struct Parsed {
    mode2d: bool,
    cam2d: Option<[f32; 3]>,
    cam: Option<[f32; 7]>,
    textures: Vec<(u32, String)>,
    meshes: Vec<PMesh>,
    entities: Vec<PEntity>,
}

struct Args<'a> {
    v: Vec<&'a str>,
    ln: usize,
}

impl<'a> Args<'a> {
    fn new(s: &'a str, ln: usize) -> Self {
        Self { v: s.split_whitespace().collect(), ln }
    }
    fn get(&self, i: usize) -> Result<&'a str, String> {
        self.v.get(i).copied().ok_or_else(|| format!("line {}: missing value", self.ln))
    }
    fn f(&self, i: usize) -> Result<f32, String> {
        let t = self.get(i)?;
        t.parse::<f32>().map_err(|_| format!("line {}: '{t}' is not a number", self.ln))
    }
    fn u(&self, i: usize) -> Result<u32, String> {
        let t = self.get(i)?;
        t.parse::<u32>().map_err(|_| format!("line {}: '{t}' is not a whole number", self.ln))
    }
    fn i(&self, i: usize) -> Result<i32, String> {
        let t = self.get(i)?;
        t.parse::<i32>().map_err(|_| format!("line {}: '{t}' is not a whole number", self.ln))
    }
    fn b(&self, i: usize) -> Result<bool, String> {
        Ok(self.get(i)? == "1")
    }
    fn v3(&self, i: usize) -> Result<Vec3, String> {
        Ok(Vec3::new(self.f(i)?, self.f(i + 1)?, self.f(i + 2)?))
    }
}

fn parse_comp(rest: &str, ln: usize) -> Result<Option<Component>, String> {
    let (kind, args) = rest.split_once(' ').unwrap_or((rest, ""));
    let a = Args::new(args, ln);
    let comp = match kind {
        "mesh" => {
            let tok = a.get(0)?;
            let prim = parse_prim(tok).ok_or_else(|| format!("line {ln}: unknown shape '{tok}'"))?;
            Component::Mesh { prim, color: [a.f(1)?, a.f(2)?, a.f(3)?] }
        }
        "texture" => Component::Texture { id: a.u(0)?, tiling: a.f(1)? },
        "light" => {
            let k = if a.get(0)? == "Point" { LightKind::Point } else { LightKind::Directional };
            Component::Light { kind: k, color: [a.f(1)?, a.f(2)?, a.f(3)?], intensity: a.f(4)? }
        }
        "camera" => Component::Camera { fov: a.f(0)? },
        "script" => Component::Script { path: args.trim().to_string() },
        "spin" => Component::Spin { speed: a.f(0)? },
        "rigidbody" => Component::Rigidbody { gravity: a.b(0)?, bounce: a.f(1)? },
        "sprite" => Component::Sprite {
            tex: a.u(0)?,
            color: [a.f(1)?, a.f(2)?, a.f(3)?, a.f(4)?],
            size: [a.f(5)?, a.f(6)?],
            cols: a.u(7)?.max(1),
            rows: a.u(8)?.max(1),
            frame: a.u(9)?,
            fps: a.f(10)?,
            flip_x: a.b(11)?,
            flip_y: a.b(12)?,
            layer: a.i(13)?,
        },
        "shape2d" => {
            let k = if a.get(0)?.eq_ignore_ascii_case("circle") {
                ShapeKind2D::Circle
            } else {
                ShapeKind2D::Rectangle
            };
            Component::Shape2D {
                kind: k,
                color: [a.f(1)?, a.f(2)?, a.f(3)?, a.f(4)?],
                size: [a.f(5)?, a.f(6)?],
            }
        }
        "uipanel" => Component::UIPanel {
            color: [a.f(0)?, a.f(1)?, a.f(2)?, a.f(3)?],
            size: [a.f(4)?, a.f(5)?],
            border_radius: a.f(6)?,
        },
        "uibutton" => {
            let label = a.v.get(10..).map(|slice| slice.join(" ")).unwrap_or_default();
            Component::UIButton {
                text: label,
                bg_color: [a.f(0)?, a.f(1)?, a.f(2)?, a.f(3)?],
                text_color: [a.f(4)?, a.f(5)?, a.f(6)?, a.f(7)?],
                size: [a.f(8)?, a.f(9)?],
            }
        }
        "tilemap" => {
            let width = a.u(3)?.clamp(1, 1024);
            let height = a.u(4)?.clamp(1, 1024);
            Component::Tilemap {
                tex: a.u(0)?,
                cols: a.u(1)?.max(1),
                rows: a.u(2)?.max(1),
                width,
                height,
                cell: a.f(5)?,
                layer: a.i(6)?,
                tiles: vec![0; width as usize * height as usize],
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(comp))
}

fn parse(text: &str) -> Result<Parsed, String> {
    let mut lines = text.lines().enumerate();
    match lines.next() {
        Some((_, first)) if first.trim_start().starts_with(MAGIC) => {}
        _ => return Err("This is not a LoadEngine scene file".into()),
    }
    let mut p = Parsed {
        mode2d: false,
        cam2d: None,
        cam: None,
        textures: Vec::new(),
        meshes: Vec::new(),
        entities: Vec::new(),
    };
    let mut cur: Option<PEntity> = None;
    let mut mesh: Option<PMesh> = None;

    for (n, raw) in lines {
        let ln = n + 1;
        let line = raw.trim_end();
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let line = line.trim_start();
        let (key, rest) = line.split_once(' ').unwrap_or((line, ""));

        if mesh.is_some() {
            let mut done = false;
            if let Some(m) = mesh.as_mut() {
                match key {
                    "v" => m.verts.push(Args::new(rest, ln).v3(0)?),
                    "f" => {
                        let idx: Result<Vec<usize>, _> = rest.split_whitespace().map(|t| t.parse::<usize>()).collect();
                        m.faces.push(idx.map_err(|_| format!("line {ln}: bad face"))?);
                    }
                    "endmesh" => done = true,
                    _ => return Err(format!("line {ln}: unexpected '{key}' inside a mesh")),
                }
            }
            if done {
                if let Some(m) = mesh.take() {
                    p.meshes.push(m);
                }
            }
            continue;
        }

        if cur.is_some() {
            let mut done = false;
            if let Some(e) = cur.as_mut() {
                match key {
                    "name" => e.name = rest.to_string(),
                    "parent" => e.parent = if rest.trim() == "-" { None } else { rest.trim().parse().ok() },
                    "active" => e.active = rest.trim() == "1",
                    "pos" => e.pos = Args::new(rest, ln).v3(0)?,
                    "rot" => e.rot = Args::new(rest, ln).v3(0)?,
                    "scale" => e.scale = Args::new(rest, ln).v3(0)?,
                    "c" => {
                        if let Some(c) = parse_comp(rest, ln)? {
                            e.comps.push(c);
                        }
                    }
                    "tiles" => {
                        if let Some(Component::Tilemap { tiles, .. }) = e.comps.last_mut() {
                            for (i, t) in rest.split(',').enumerate() {
                                if i >= tiles.len() {
                                    break;
                                }
                                tiles[i] = t.trim().parse::<u16>().unwrap_or(0);
                            }
                        }
                    }
                    "end" => done = true,
                    _ => {}
                }
            }
            if done {
                if let Some(e) = cur.take() {
                    p.entities.push(e);
                }
            }
            continue;
        }

        match key {
            "mode" => p.mode2d = rest.trim() == "2d",
            "cam2d" => {
                let a = Args::new(rest, ln);
                p.cam2d = Some([a.f(0)?, a.f(1)?, a.f(2)?]);
            }
            "cam" => {
                let a = Args::new(rest, ln);
                p.cam = Some([a.f(0)?, a.f(1)?, a.f(2)?, a.f(3)?, a.f(4)?, a.f(5)?, a.f(6)?]);
            }
            "texture" => {
                let (id, path) = rest.split_once(' ').ok_or_else(|| format!("line {ln}: bad texture line"))?;
                let id = id.parse::<u32>().map_err(|_| format!("line {ln}: bad texture id"))?;
                p.textures.push((id, path.trim().to_string()));
            }
            "mesh" => {
                let a = Args::new(rest, ln);
                mesh = Some(PMesh { id: a.u(0)?, double_sided: a.b(1)?, verts: Vec::new(), faces: Vec::new() });
            }
            "entity" => {
                let fid = rest.trim().parse::<u64>().map_err(|_| format!("line {ln}: bad entity id"))?;
                cur = Some(PEntity {
                    fid,
                    name: String::new(),
                    parent: None,
                    active: true,
                    pos: Vec3::ZERO,
                    rot: Vec3::ZERO,
                    scale: Vec3::ONE,
                    comps: Vec::new(),
                });
            }
            _ => {}
        }
    }
    if cur.is_some() || mesh.is_some() {
        return Err("The file ends in the middle of an object (it may be damaged)".into());
    }
    Ok(p)
}