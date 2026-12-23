//! The pictures of VNRevival's gallery (D19).
//!
//! The game's own extras screens are Pure Mail leftovers no script opens,
//! so the gallery is VNRevival's:
//!
//! - The wallpapers of the extras folder, `OMAKE\bmp\*_800.LZ` (the
//!   1024 × 768 and 1280 × 960 copies are left out), open from the start
//!   since the game ships them as files.
//! - `PB17_800.BMP` from the graphic pack, the wallpaper missing from that
//!   folder: `sys 1c` (`SysInstallWallpaper` `0x430af0`, after the staff
//!   roll) copies it into the Windows folder. Here it opens the picture
//!   instead, and nothing is copied.
//!
//! What was seen is VNRevival's own record ([`SeenPictures`],
//! `pictures.json`): the original keeps none.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use overflow_adv2::image::{self, PixelFormat};
use overflow_adv2::lzfile;
use vnr_adv2::assets::Assets;
use vnr_core::{Canvas, Sprite};

/// The wallpaper `sys 1c` installs, in the graphic pack.
pub const INSTALLED_WALLPAPER: &str = "PB17_800";

/// The folder of the extras' wallpapers.
const WALLPAPER_DIR: &str = "OMAKE/bmp";

/// The size of a wallpaper's thumbnail (a quarter of 800 × 600).
const THUMBNAIL: (u32, u32) = (200, 150);

/// Pictures seen in any playthrough, by name: VNRevival's own record.
#[derive(Debug, Default)]
pub struct SeenPictures {
    names: BTreeSet<String>,
    path: Option<PathBuf>,
}

impl SeenPictures {
    /// Reads `path`; empty if it is missing or unreadable.
    pub fn open(path: PathBuf) -> Self {
        let names = fs::read(&path)
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        Self {
            names,
            path: Some(path),
        }
    }

    pub fn seen(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    /// Records a picture; written at once when it is new.
    pub fn see(&mut self, name: &str) -> io::Result<()> {
        if !self.names.insert(name.to_string()) {
            return Ok(());
        }
        let Some(path) = &self.path else {
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_vec(&self.names).map_err(io::Error::other)?;
        fs::write(path, json)
    }
}

/// Where a wallpaper comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// An `.LZ` file of the extras folder.
    Folder(PathBuf),
    /// The graphic pack ([`INSTALLED_WALLPAPER`]).
    Pack,
}

/// One wallpaper of the gallery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wallpaper {
    /// The file name without its extension (`PB01_800`).
    pub name: String,
    pub source: Source,
}

impl Wallpaper {
    /// Open from the start (a file of the folder), or once seen.
    pub fn open(&self, seen: &SeenPictures) -> bool {
        self.source != Source::Pack || seen.seen(&self.name)
    }

    /// The picture, 800 × 600.
    pub fn picture(&self, assets: &mut Assets) -> Option<Arc<Sprite>> {
        match &self.source {
            Source::Pack => assets.picture(&self.name, &["BMP"]),
            Source::Folder(path) => {
                let data = fs::read(path)
                    .map_err(|e| eprintln!("{}: {e}", path.display()))
                    .ok()?;
                let (_, bmp) = lzfile::read(&data)
                    .map_err(|e| eprintln!("{}: {e}", path.display()))
                    .ok()?;
                let picture = image::decode_bmp(&bmp)
                    .map_err(|e| eprintln!("{}: {e}", path.display()))
                    .ok()?;
                match picture.format {
                    PixelFormat::Rgb8 => Some(Arc::new(Sprite::from_rgb(
                        picture.width,
                        picture.height,
                        &picture.pixels,
                    ))),
                    _ => None,
                }
            }
        }
    }

    /// The picture scaled down for the gallery's grid.
    pub fn thumbnail(&self, assets: &mut Assets) -> Option<Arc<Sprite>> {
        Some(Arc::new(shrink(&*self.picture(assets)?, THUMBNAIL)))
    }
}

/// The wallpapers: the 800 × 600 files of the extras folder (if the game
/// has it) and the one in the pack, the `PBnn` series first, by name.
pub fn wallpapers(root: &Path, assets: &Assets) -> Vec<Wallpaper> {
    let folder = vnr_core::resolve_ci(root, WALLPAPER_DIR)
        .and_then(|dir| fs::read_dir(dir).ok())
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let file = path.file_name()?.to_str()?;
            let name = file.get(..file.len().checked_sub(3)?)?;
            let lz = file[name.len()..].eq_ignore_ascii_case(".lz");
            (lz && name.to_ascii_lowercase().ends_with("_800")).then(|| Wallpaper {
                name: name.to_string(),
                source: Source::Folder(path.clone()),
            })
        });
    let pack = assets
        .has_graphic(&format!("{INSTALLED_WALLPAPER}.BMP"))
        .then(|| Wallpaper {
            name: INSTALLED_WALLPAPER.to_string(),
            source: Source::Pack,
        });
    let mut all: Vec<Wallpaper> = folder.chain(pack).collect();
    all.sort_by_key(|w| {
        let name = w.name.to_ascii_uppercase();
        (!name.starts_with("PB"), name)
    });
    all
}

/// `sprite` scaled to `size`, halving it while it is twice as large so
/// the bilinear scaling does not skip pixels.
fn shrink(sprite: &Sprite, (w, h): (u32, u32)) -> Sprite {
    let (mut cw, mut ch) = (sprite.width, sprite.height);
    let mut canvas: Option<Canvas> = None;
    while cw >= w * 2 && ch >= h * 2 {
        let (nw, nh) = (cw / 2, ch / 2);
        let mut next = Canvas::new(nw, nh);
        match &canvas {
            Some(c) => next.draw_scaled(c, 0, 0, nw, nh),
            None => next.draw_sprite_scaled(sprite, 0, 0, nw, nh),
        }
        (cw, ch, canvas) = (nw, nh, Some(next));
    }
    let mut out = Canvas::new(w, h);
    match &canvas {
        Some(c) => out.draw_scaled(c, 0, 0, w, h),
        None => out.draw_sprite_scaled(sprite, 0, 0, w, h),
    }
    Sprite::from_rgba(w, h, out.rgba().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seen_pictures_are_kept() {
        let dir = std::env::temp_dir().join(format!("vnr-pbox-seen-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("pictures.json");
        let mut seen = SeenPictures::open(path.clone());
        assert!(!seen.seen(INSTALLED_WALLPAPER));
        seen.see(INSTALLED_WALLPAPER).unwrap();
        assert!(SeenPictures::open(path).seen(INSTALLED_WALLPAPER));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn shrinks_to_the_size_asked() {
        let sprite = Sprite::from_rgb(800, 600, &[200; 800 * 600 * 3]);
        let small = shrink(&sprite, THUMBNAIL);
        assert_eq!((small.width, small.height), THUMBNAIL);
        assert_eq!(small.pixels[..4], [200, 200, 200, 255]);
    }
}
