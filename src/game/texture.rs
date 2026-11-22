//! CPU-side texture library shared between the image editor and the renderer.
//! The renderer uploads a texture to the GPU lazily and re-uploads when `rev` changes.

use std::collections::HashMap;

pub struct TexData {
    pub name: String,
    pub w: u32,
    pub h: u32,
    /// RGBA8, sRGB, straight alpha.
    pub rgba: Vec<u8>,
    pub rev: u64,
}

pub struct TextureLib {
    map: HashMap<u32, TexData>,
    next_id: u32,
    next_rev: u64,
}

impl TextureLib {
    pub fn new() -> Self {
        Self { map: HashMap::new(), next_id: 1, next_rev: 1 }
    }

    /// Ids start at 1 (0 means "no texture" in the renderer).
    pub fn insert(&mut self, name: &str, w: u32, h: u32, rgba: Vec<u8>) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let rev = self.bump();
        self.map.insert(id, TexData { name: name.to_string(), w, h, rgba, rev });
        id
    }

    pub fn update(&mut self, id: u32, w: u32, h: u32, rgba: Vec<u8>) {
        let rev = self.bump();
        if let Some(t) = self.map.get_mut(&id) {
            t.w = w;
            t.h = h;
            t.rgba = rgba;
            t.rev = rev;
        }
    }

    pub fn get(&self, id: u32) -> Option<&TexData> {
        self.map.get(&id)
    }

    pub fn list(&self) -> Vec<(u32, String)> {
        let mut v: Vec<(u32, String)> = self.map.iter().map(|(k, t)| (*k, t.name.clone())).collect();
        v.sort();
        v
    }

    fn bump(&mut self) -> u64 {
        let r = self.next_rev;
        self.next_rev += 1;
        r
    }
}
