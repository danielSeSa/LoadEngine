<div align="center">

<img src="https://capsule-render.vercel.app/api?type=waving&color=0:9b1c31,100:4b7df5&height=200&section=header&text=LoadEngine&fontSize=70&fontColor=ffffff&animation=fadeIn&fontAlignY=38&desc=Game%20Engine%20%C2%B7%20Modeling%20%C2%B7%20Image%20Editor%20%C2%B7%20Code%20Editor%20%C2%B7%20Audio%20%E2%80%94%20in%20one%20Rust%20app&descAlignY=60&descSize=18" alt="LoadEngine banner"/>

<a href="https://git.io/typing-svg"><img src="https://readme-typing-svg.demolab.com?font=Fira+Code&weight=600&size=20&pause=1200&color=FF9628&center=true&vCenter=true&width=700&lines=Built+with+Rust+%F0%9F%A6%80;Game+engine+%C2%B7+modeler+%C2%B7+image+editor+%C2%B7+code+editor;Edit+a+mesh+and+see+it+live+in+the+game+%F0%9F%A7%8A;Workspaces+that+are+off+use+no+resources+%E2%9A%A1;Source-available.+Free+to+create+with." alt="Typing animation"/></a>
<br/>

![Rust](https://img.shields.io/badge/Rust-1.85%2B-orange?style=for-the-badge&logo=rust)
![Edition](https://img.shields.io/badge/edition-2024-blue?style=for-the-badge)
![egui](https://img.shields.io/badge/egui-0.26-ff9628?style=for-the-badge)
![wgpu](https://img.shields.io/badge/wgpu-0.19-6a5acd?style=for-the-badge)
![Status](https://img.shields.io/badge/status-early%20alpha-red?style=for-the-badge)
![PRs](https://img.shields.io/badge/PRs-welcome-brightgreen?style=for-the-badge)

**One window. Five workspaces. One Rust binary.**

**English** | [فارسی](README.fa.md)

[Getting Started](#-getting-started) •
[Features](#-features) •
[Controls](#-controls) •
[Architecture](#-architecture) •
[Extending](#-extending-the-engine) •
[Contributing](#-contributing) •
[License](#-license)

</div>

---

LoadEngine is a game-development studio written in Rust. A game engine, a mesh modeler, an image editor, a code editor and an early audio workspace live in one window and one binary, and they work on the same project data: select an object, press `Tab`, edit its mesh, and the game viewport updates immediately.

**Status: early alpha.** The architecture is stable, but many features are intentionally minimal. See [Known limitations](#-known-limitations).

---

## 📖 Contents

- [Workspaces](#-workspaces)
- [Features](#-features)
- [Getting started](#-getting-started)
- [Workflow](#-workflow)
- [Controls](#-controls)
- [Project structure](#-project-structure)
- [Architecture](#-architecture)
- [Extending the engine](#-extending-the-engine)
- [Known limitations](#-known-limitations)
- [Troubleshooting](#-troubleshooting)
- [Contributing](#-contributing)
- [License](#-license)

---

## 🧩 Workspaces

On the start screen you choose which workspaces to turn on. A workspace that is off uses no memory, CPU or GPU. You can turn workspaces on or off at any time with the `➕` and `✕` buttons in the top bar.

| Workspace | Purpose | Resource use |
| --- | --- | --- |
| 🎮 **Game Engine** | Build scenes, place objects, edit 2D and 3D games, play them | Uses the GPU (3D renderer) |
| 🧊 **Modeling** | Edit polygon meshes (vertices, edges, faces) | CPU only, light |
| 💻 **Code Editor** | Edit scripts and text files | Very light |
| 🖼️ **Image Editor** | Paint, edit layers, apply filters, make textures | Grows with open images |
| 🎵 **Audio Studio** | Mixer, playlist, step sequencer (interface only, no sound output yet) | Very light |

---

## ✨ Features

### 🎮 Game Engine

- Hierarchy with search, parenting, duplicate, delete and a context menu; Inspector for the Transform and components: Mesh, Texture, Light, Camera, Script, Spin, Rigidbody, Sprite, Tilemap, 2D Shape, UI Panel, UI Button.
- 3D viewport rendered on the GPU with wgpu: Solid / Wire / Solid+Wire shading, directional and point lights (up to 8), frustum culling, batched draw calls, MSAA, selection outline, grid.
- 2D mode: sprites, sprite-sheet animation, tilemap painting, shapes, draw layers.
- Move / Rotate / Scale gizmos with optional snapping; orbit, pan, zoom, fly camera.
- Play mode with Pause and Stop (the scene is restored on Stop); simple gravity and bounce physics.
- Undo / redo, scene files (`.lescene`, plain text), image import into the project.

### 🧊 Modeling

- Vertex / Edge / Face modes; box, loop, ring, linked, more/less, boundary and random selection.
- Modal Grab / Rotate / Scale with axis lock, numeric input, snapping and proportional editing.
- Tools: extrude, inset, loop cut, fill, bridge, spin, subdivide, poke, triangulate, solidify, shrink/fatten, merge, collapse, dissolve, flip and recalculate normals, smooth, mirror, separate.
- Non-destructive Mirror and Subdivision modifiers; 3D cursor; orthographic or perspective view; OBJ import and export; command search (`F3`).
- Live sync with Game Engine objects.

### 🖼️ Image Editor

- Documents with layers (visibility, opacity, blend modes Normal / Multiply / Screen / Overlay / Add).
- Tools: brush, eraser, bucket, gradient, eyedropper, line, rectangle, ellipse, rectangle / ellipse / lasso selection, move, text.
- Filters: brightness/contrast, hue/saturation, Gaussian and box blur, sharpen, invert, grayscale, sepia, threshold, posterize, vignette, noise, pixelate, edge detect, auto levels. Filters respect the selection.
- Crop, resize, rotate, flip. PNG, JPEG, BMP and TGA, up to 4096 × 4096 pixels.

### 💻 Code Editor

- Tabs, file explorer, syntax highlighting (Rust-like scripts, C-like, Lua, Python, JSON/TOML), four themes.
- Auto-indent, auto-close brackets, auto-complete (snippets, keywords, words from the project), comment toggle, line operations.
- Find and replace, find in project, go to line, command palette, bracket diagnostics, console with filters.

---

## ⚡ Getting started

Requirements:

- Rust 1.85 or newer (the project uses `edition = "2024"`)
- A GPU and driver with DirectX 12 (Windows), Vulkan (Linux) or Metal (macOS)

```bash
rustup update
git clone https://github.com/danielSeSa/LoadEngine.git
cd LoadEngine
cargo run --release
```

Always use `--release` for normal use; debug builds are much slower. Run the unit tests (mesh topology and image canvas) with `cargo test`.

Run the program from the project root. It creates these files in the working directory:

| File or folder | Content |
| --- | --- |
| `scripts/` | Script project of the Code Editor (a sample `main.les` is created on first start) |
| `loadengine_workspaces.cfg` | Which workspaces are on, "skip start screen" |
| `loadengine_editor.cfg` | Code Editor settings and open tabs |
| `loadengine_game.cfg` | Recently opened scenes |

Optional environment variables: `LOADENGINE_GPU=high|low` chooses the high-performance or low-power GPU; `LOADENGINE_GPU_DEBUG=1` turns on GPU validation layers (slower).

The versions of `winit`, `wgpu` and `egui*` depend on each other. Do not change one without migrating all of them.

| Crate | Version | Use |
| --- | --- | --- |
| winit | 0.29 | Window and events |
| wgpu | 0.19 | GPU |
| egui, egui-winit, egui-wgpu | 0.26 | Interface |
| glam | 0.24 | Math |
| image | 0.25 | PNG / JPEG / BMP / TGA (only these formats enabled) |
| bytemuck | 1 | GPU data layout |
| pollster | 0.3 | Async start-up |

---

## 🎬 Workflow

1. **Build a scene.** Add objects from the GameObject menu or the Hierarchy, move them with `W` / `E` / `R`, and set values in the Inspector.
2. **Model an object.** Select it and press `Tab`. Its mesh opens in Modeling; every change appears in the game viewport at once. Press `Tab` again to return. If several objects share one mesh, editing first makes an independent copy.
3. **Make textures.** In the Image Editor, create or open an image. In the Game Engine, import it from the Inspector of a Sprite or Tilemap.
4. **Play.** Press `Ctrl+P` to test; press it again to stop and restore the scene.
5. **Save.** `Ctrl+S` saves the scene as a `.lescene` file; its images go into a `<scene>_assets` folder.

Scripts can be written and attached to objects, but they are not executed yet (see [Known limitations](#-known-limitations)).

---

## 🎹 Controls

`Ctrl` means `Cmd` on macOS. Every workspace has a help window on `F1`.

<details open>
<summary><b>🎮 Game Engine</b></summary>

| Action | Input |
| --- | --- |
| New / open / save / save as scene | `Ctrl+N` / `Ctrl+O` / `Ctrl+S` / `Ctrl+Shift+S` |
| Select / Move / Rotate / Scale tool | `Q` / `W` / `E` / `R` |
| Orbit (3D) | Right mouse drag, or `Alt` + left drag |
| Pan | Middle mouse drag (2D: middle or right drag) |
| Zoom | Mouse wheel |
| Fly (3D) | Hold right mouse + `W A S D Q E` (`Shift` = faster) |
| Focus selected | `F` |
| Duplicate / delete | `Ctrl+D` / `Delete` |
| Undo / redo | `Ctrl+Z` / `Ctrl+Y` (or `Ctrl+Shift+Z`) |
| Play / stop | `Ctrl+P` |
| Edit mesh in Modeling | `Tab` |
| 2D drag: keep to one axis, snap rotation | Hold `Shift` |

</details>

<details>
<summary><b>🧊 Modeling</b></summary>

| Action | Input |
| --- | --- |
| Orbit / pan / zoom | Right drag or `Alt` + left drag / middle drag / wheel |
| Frame selected | `Home` |
| Orthographic / perspective | `5` |
| Vertex / edge / face mode | `1` / `2` / `3` |
| Select (add) | Click (`Shift` + click) |
| Box select | Left drag |
| Edge loop | `Alt` + click |
| All / none / invert / linked | `A` / `Alt+A` / `Ctrl+I` / `L` |
| Grab / rotate / scale | `G` / `R` / `S` |
| Lock axis or normal while transforming | `X` / `Y` / `Z` / `N` |
| Exact value while transforming | Type digits, `Backspace` |
| Snap | Hold `Ctrl` |
| Confirm / cancel | Click or `Enter` / `Esc` or right click |
| Proportional editing | `O` (wheel changes the radius) |
| Extrude / inset | `E` / `I` |
| Duplicate / fill / merge at center | `Shift+D` / `F` / `M` |
| Delete / dissolve | `X` or `Delete` / `Ctrl+X` |
| Loop cut | `Ctrl+R` |
| Recalculate normals | `Shift+N` |
| Add menu | `Shift+A` |
| X-Ray | `Alt+Z` |
| Undo / redo | `Ctrl+Z` / `Ctrl+Y` |
| Search commands | `F3` |
| Back to Game Engine | `Tab` |

</details>

<details>
<summary><b>🖼️ Image Editor</b></summary>

| Action | Input |
| --- | --- |
| Brush / eraser | `B` / `E` |
| Bucket / gradient | `G` / `D` |
| Eyedropper (right click picks a color with any tool) | `I` |
| Line / rectangle / ellipse | `U` / `R` / `O` |
| Rectangle / ellipse / lasso selection | `M` / `N` / `L` |
| Move selection or layer / text | `V` / `T` |
| Swap foreground and background colors | `X` |
| Pan | `Space` + drag, or middle mouse drag |
| Zoom / fit to window | Mouse wheel / `Ctrl+0` |
| Copy / cut / paste (as new layer) | `Ctrl+C` / `Ctrl+X` / `Ctrl+V` |
| Select all / deselect / invert | `Ctrl+A` / `Ctrl+D` / `Ctrl+Shift+I` |
| Erase selection | `Delete` |
| New / open / save | `Ctrl+N` / `Ctrl+O` / `Ctrl+S` |
| Undo / redo | `Ctrl+Z` / `Ctrl+Y` |

</details>

<details>
<summary><b>💻 Code Editor</b></summary>

| Action | Input |
| --- | --- |
| New file / save / save all / close tab | `Ctrl+N` / `Ctrl+S` / `Ctrl+Shift+S` / `Ctrl+W` |
| Go to file / command palette | `Ctrl+P` / `Ctrl+Shift+P` |
| Find and replace / find in project | `Ctrl+F` / `Ctrl+Shift+F` |
| Next / previous find result | `F3` / `Shift+F3` |
| Go to line | `Ctrl+G` |
| Build check | `F5` or `Ctrl+Enter` |
| Next / previous tab | `Ctrl+PageDown` / `Ctrl+PageUp` |
| Show / hide explorer / console | `Ctrl+B` / `Ctrl+J` |
| Text size | `Ctrl+Wheel`, reset with `Ctrl+0` |
| Auto-complete | `Ctrl+Space` (accept with `Enter` or `Tab`) |
| Indent / dedent | `Tab` / `Shift+Tab` |
| Toggle comment | `Ctrl+/` |
| Duplicate / delete line | `Ctrl+Shift+D` / `Ctrl+Shift+K` |
| Move line up / down | `Alt+Up` / `Alt+Down` |

</details>

---

## 🗂️ Project structure

Every workspace has its own folder. Inside it, `logic/` holds data and rules (no egui drawing) and `ui/` holds drawing and input.

```
LoadEngine/
├── Cargo.toml, Cargo.lock, LICENSE, README.md, README.fa.md
├── docs/
│   ├── ARCHITECTURE.md      folder map, dependency rules, how to add things
│   └── PROJECT_MAP.md       every file with its public API (generated)
├── tools/
│   ├── gen_project_map.py   regenerates PROJECT_MAP.md
│   └── check_structure.py   checks modules and paths without Rust
└── src/
    ├── main.rs              entry point, winit event loop
    ├── app/                 shell: state, window and frame loop, start screen, top bar, close dialog
    ├── shared/              code used by several workspaces: image I/O, textures, geometry
    ├── game_engine/         logic/ (scene, entities, scene files), render/ (wgpu renderer), ui/
    ├── modeling/            logic/ (edit mesh, operators), ui/
    ├── image_editor/        logic/ (layers, tools, filters), ui/
    ├── code_editor/         logic/ (documents, lexer, completion), ui/
    └── audio_studio/        logic/, ui/ (work in progress)
```

---

## 🏛️ Architecture

- **Logic is separate from drawing.** `logic/` never draws; `ui/` only draws state and forwards input. Logic can be tested without a window.
- **Dependency direction:** `app` → workspaces → `shared`. `shared` never imports a workspace, and a workspace never imports another workspace's `ui/` or `render/`. For now `modeling` and `image_editor` use `game_engine::logic` (live mesh sync, sending images to scenes).
- **Workspaces cost nothing when off.** `AppState` keeps each heavy workspace in an `Option`; turning one on creates it, turning it off frees it. The GPU renderer exists only while the Game Engine is on.
- **Event-driven loop.** The window sleeps until an event arrives, and a frame identical to the previous one is not sent to the GPU.
- **Undo** uses snapshots: the game scene (100 steps) and the edit mesh in Modeling. Snapshots are simple and safe; large scenes would need command-based undo.

Frame flow: `winit` events go to `egui-winit` → `State::render` (`app/window.rs`) runs `app::draw`, which draws the start screen or the active workspace → egui output and the 3D scene are rendered and presented.

Modeling to Game Engine sync: an edit sets `needs_sync`, the evaluated mesh (with Mirror and Subdivision modifiers) is registered as a custom mesh in the mesh library, and the object is pointed at it.

More detail, including a "which file do I change for X" table, is in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

---

## 🧰 Extending the engine

The step-by-step lists are in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). In short:

- **New component:** add a variant to `Component` in `game_engine/logic/mod.rs`, draw its fields in the Inspector (`game_engine/ui/panels.rs`), and give it behavior in `GameState::step()`.
- **New primitive:** add a variant to `Primitive` and a builder in `game_engine/logic/mesh.rs`. The compiler points to every `match` that needs updating.
- **New mesh operator:** write it in `modeling/logic/ops.rs`, add a command in `modeling/ui/actions.rs` and a menu entry in `modeling/ui/menu.rs`, and add a unit test.
- **New image filter:** add a variant to `Filter` in `image_editor/logic/filters.rs` and its controls in `image_editor/ui/`.
- **New workspace:** create `src/<name>/{logic,ui}`, register it in `app/state.rs` and `app/mod.rs` (checklist in the architecture document).

After structural changes run `python tools/check_structure.py`, then `cargo check`, then `python tools/gen_project_map.py`.

---

## ⚠️ Known limitations

- Scripts (`.les`) can be edited and attached to objects, but no interpreter runs them yet. The Code Editor's build check only verifies bracket balance.
- Physics is a placeholder: gravity and a ground bounce.
- The audio workspace has an interface only; there is no sound output.
- Modeling has no Bevel, Knife or Edge Slide, and works with faces only (no loose edges or vertices).
- Rotation uses Euler angles (gimbal lock is possible).
- The default egui font has no Persian or Arabic glyphs and lacks some symbols; icons may show as squares.
- Custom meshes made in Modeling are stored in the scene file, but a mesh that is not attached to an object is lost; use OBJ export to keep standalone meshes.
- Early alpha: expect rough edges and breaking changes (including scene file format).

---

## 🩹 Troubleshooting

| Problem | Fix |
| --- | --- |
| `edition 2024 is not supported` | Run `rustup update` (Rust 1.85 or newer is required). |
| Compile errors after changing dependencies | Keep `winit`, `wgpu`, `egui`, `egui-winit` and `egui-wgpu` at the listed versions, or migrate all of them together. |
| No window or a black window | Update the GPU driver. Windows uses DirectX 12; Linux needs Vulkan; macOS needs Metal. Try `LOADENGINE_GPU=low` or `high`. |
| Very slow | Use `cargo run --release`. |
| The 3D view is missing | The Game Engine workspace is off. Turn it on with `➕` in the top bar. |
| Icons show as squares | The font lacks that symbol. It is cosmetic only. |

---

## 🤝 Contributing

Bug reports, documentation, tests and features are welcome.

1. Fork the repository (only to develop and submit contributions to the official repository) and create a branch.
2. Keep the structure: logic in `logic/`, drawing and input in `ui/`, shared code in `shared/`. Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) first.
3. Make sure `cargo build --release` and `cargo test` pass, and run `cargo fmt` and `cargo clippy`.
4. Add a unit test for any new topology, text or image algorithm.
5. Open a Pull Request that says what changed and why.

Rules:

- Do not copy code from other projects, especially GPL or AGPL ones. Write algorithms from your own understanding or from permissively licensed sources.
- Never commit secrets, personal paths or large binary assets.
- By submitting a contribution you agree to Section 3 of the [LoadEngine Community Source-Available License](LICENSE) and give the project owner the rights to integrate, maintain and distribute it as part of LoadEngine.

---

## 📄 License

LoadEngine is licensed under the **LoadEngine Community Source-Available License (LCSAL) v1.0**. See [LICENSE](LICENSE) for the full text.

- You can use LoadEngine to make personal, educational and commercial games, with no royalties, and keep your own code and assets private.
- Games distributed publicly or commercially must show the "Made with LoadEngine" notice or the LoadEngine logo at startup, unless you have a written exemption.
- The source is available for reading, bug fixes and Pull Requests.
- You may not redistribute or sell the engine itself, publish its binaries as a standalone product, or present a fork as an independent engine.

---

<div align="center">

If LoadEngine is useful to you, consider giving the repository a star.

<img src="https://capsule-render.vercel.app/api?type=waving&color=0:4b7df5,100:9b1c31&height=100&section=footer" alt="footer"/>

</div>
