//! The pictures of VNRevival's gallery (D19), and its scene list (D21,
//! [`SCENES`]).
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
//! - The event pictures ([`EVENTS`]), after the wallpapers. They are what
//!   `usr 89 (number, variant)` of `pbox.obj` (0084–1516) draws, by the
//!   scripts that call it, plus the staff roll's pictures
//!   ([`crate::roll`]). Each is a background (`sys 30`) and at most one
//!   full-screen layer at 0, 0 with id 0 (`sys 31`). The layers ending in
//!   `h` are drawn only while the heroine's switch of the settings is on,
//!   and `_p` pictures only with the quiz's ぽんぽん option; such an
//!   `h` layer has the same id as the plain one, so it replaces it. The
//!   cases of `usr 89` no script calls (30/0 and 31/0, `midori` again)
//!   are left out, and so are the quiz's stage backgrounds (`qd*`), which
//!   are scenery. A variant is seen when the scene on screen is it: its
//!   background with its layer on top, or with no layer.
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

/// One variant of an event picture: a background and the layer over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shot {
    pub background: &'static str,
    pub layer: Option<&'static str>,
}

impl Shot {
    /// The name it is recorded under: its layer, or its background when
    /// it has none.
    pub fn key(&self) -> &'static str {
        self.layer.unwrap_or(self.background)
    }

    /// The picture, 800 × 600.
    pub fn picture(&self, assets: &mut Assets) -> Option<Arc<Sprite>> {
        let background = assets.picture(self.background, &["crgb"])?;
        let Some(layer) = self.layer else {
            return Some(background);
        };
        let layer = assets.picture(layer, &["char"])?;
        let mut canvas = Canvas::new(background.width, background.height);
        canvas.draw(&background, 0, 0, 255);
        canvas.draw(&layer, 0, 0, 255);
        let (w, h) = (canvas.width(), canvas.height());
        Some(Arc::new(Sprite::from_rgba(w, h, canvas.rgba().to_vec())))
    }

    /// The picture scaled down for the gallery's grid.
    pub fn thumbnail(&self, assets: &mut Assets) -> Option<Arc<Sprite>> {
        Some(Arc::new(shrink(&*self.picture(assets)?, THUMBNAIL)))
    }
}

const fn bg(background: &'static str) -> Shot {
    Shot {
        background,
        layer: None,
    }
}

const fn on(background: &'static str, layer: &'static str) -> Shot {
    Shot {
        background,
        layer: Some(layer),
    }
}

/// The event pictures, each with its variants, in the order of the
/// gallery: ピュアチャッター (`pc*`), クイズDEぽんぽん (`qp*`), the main
/// story (`pm09*`, `usr 89 20 n`), the staff roll.
pub const EVENTS: &[&[Shot]] = &[
    // ピュアチャッター: the heroines (3–9, 32 and 19, variant 0)…
    &[bg("midori"), on("midori", "midorih")],
    &[bg("miki"), on("miki", "mikih")],
    &[bg("ryouka"), on("ryouka", "ryoukah")],
    &[bg("ai"), on("ai", "aih")],
    &[bg("eri"), on("eri", "erih")],
    &[bg("yumi"), on("yumi", "yumih")],
    &[bg("rin")],
    &[bg("mrinn_2"), on("mrinn_2", "mrinnh_2")],
    &[bg("mayo")],
    // … and the endings of the four episodes (3, 30, 31, 32; variant 1).
    &[bg("edmidori")],
    &[bg("edslave")],
    &[bg("edqueen")],
    &[bg("edmagical")],
    // クイズDEぽんぽん: the opponents (3/2, 11–16, 10/0)…
    &[
        bg("qmido"),
        on("qmido", "qmido_h"),
        bg("qmido_p"),
        on("qmido_p", "qmido_ph"),
    ],
    &[
        bg("qmisa"),
        on("qmisa", "qmisa_h"),
        bg("qmisa_p"),
        on("qmisa_p", "qmisa_ph"),
    ],
    &[
        bg("qtour"),
        on("qtour", "qtour_h"),
        bg("qtour_p"),
        on("qtour_p", "qtour_ph"),
    ],
    &[
        bg("qkaor"),
        on("qkaor", "qkaor_h"),
        bg("qkaor_p"),
        on("qkaor_p", "qkaor_ph"),
    ],
    &[
        bg("qyuka"),
        on("qyuka", "qyuka_h"),
        bg("qyuka_p"),
        on("qyuka_p", "qyuka_ph"),
    ],
    &[
        bg("qsatu"),
        on("qsatu", "qsatu_h"),
        bg("qsatu_p"),
        on("qsatu_p", "qsatu_ph"),
    ],
    &[bg("qruri"), on("qruri", "qruri_h")],
    &[bg("qkiri"), bg("qkiri_p")],
    // … and its endings (10/1, 10/2).
    &[bg("qed01")],
    &[bg("qed02")],
    // The main story (20/0–19).
    &[on("maya01_0", "maya01_1"), on("maya01_0", "maya01_2")],
    &[
        on("maya02_0", "maya02_1"),
        on("maya02_0", "maya02_2"),
        on("maya02_0", "maya02_3"),
        on("maya02_0", "maya02_4"),
    ],
    &[
        on("maya03_0", "maya03_1"),
        on("maya03_0", "maya03_2"),
        on("maya03_0", "maya03_3"),
        on("maya03_0", "maya03_4"),
        on("maya03_0", "maya03_5"),
        on("maya03_0", "maya03_6"),
        on("maya03_0", "maya03_7"),
        on("maya03_0", "maya03_8"),
        on("maya03_0", "maya03_9"),
        on("maya03_0", "maya03_a"),
        on("maya03_0", "maya03h_a"),
    ],
    &[
        on("maya04_0", "maya04_1"),
        on("maya04_0", "maya04h_1"),
        on("maya04_0", "maya04_2"),
        on("maya04_0", "maya04h_2"),
    ],
    &[on("maya05_0", "maya05_1"), on("maya05_0", "maya05_2")],
    // The staff roll (`sys d3`).
    &[
        bg("END01_00"),
        bg("END01_01"),
        bg("END01_02"),
        bg("END01_03"),
        bg("END01_04"),
        bg("END01_05"),
        bg("END01_06"),
        bg("END01_07"),
        bg("END01_08"),
    ],
];

/// The groups of the quiz and the side story; ピュアチャッター's scenes go
/// by episode.
const QUIZ: &str = "クイズ";
const STORY: &str = "外伝";

/// A scene of VNRevival's scene replay: a script that shows an event
/// picture, played from its start until it goes on to another script
/// (`sys 10`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scene {
    pub script: &'static str,
    pub group: &'static str,
    pub title: &'static str,
    /// Its event picture (the first it shows), an index into [`EVENTS`]:
    /// its thumbnail, and seeing any variant opens the scene.
    pub event: usize,
}

impl Scene {
    pub fn shots(&self) -> &'static [Shot] {
        EVENTS.get(self.event).copied().unwrap_or_default()
    }
}

/// The scenes, in the order of the gallery.
pub const SCENES: &[Scene] = &[
    Scene {
        script: "pc1_epi",
        group: "第1話",
        title: "エンディング",
        event: 9,
    },
    Scene {
        script: "pc2_ai",
        group: "第2話",
        title: "藍",
        event: 3,
    },
    Scene {
        script: "pc2_eri",
        group: "第2話",
        title: "衣里",
        event: 4,
    },
    Scene {
        script: "pc2_miki",
        group: "第2話",
        title: "美紀",
        event: 1,
    },
    Scene {
        script: "pc2_rin",
        group: "第2話",
        title: "リン",
        event: 6,
    },
    Scene {
        script: "pc2_ryou",
        group: "第2話",
        title: "綾華",
        event: 2,
    },
    Scene {
        script: "pc2_epi",
        group: "第2話",
        title: "エンディング",
        event: 10,
    },
    Scene {
        script: "pc3_yumi",
        group: "第3話",
        title: "悠美",
        event: 5,
    },
    Scene {
        script: "pc3_miki",
        group: "第3話",
        title: "美紀",
        event: 1,
    },
    Scene {
        script: "pc3_mrin",
        group: "第3話",
        title: "リン",
        event: 7,
    },
    Scene {
        script: "pc3_ryou",
        group: "第3話",
        title: "綾華",
        event: 2,
    },
    Scene {
        script: "pc3_may2",
        group: "第3話",
        title: "マヨ",
        event: 8,
    },
    Scene {
        script: "pc3_epi",
        group: "第3話",
        title: "エンディング",
        event: 11,
    },
    Scene {
        script: "pc4_mido",
        group: "第4話",
        title: "碧",
        event: 0,
    },
    Scene {
        script: "pc4_ai",
        group: "第4話",
        title: "藍",
        event: 3,
    },
    Scene {
        script: "pc4_eri",
        group: "第4話",
        title: "衣里",
        event: 4,
    },
    Scene {
        script: "pc4_miki",
        group: "第4話",
        title: "美紀",
        event: 1,
    },
    Scene {
        script: "pc4_ryou",
        group: "第4話",
        title: "綾華",
        event: 2,
    },
    Scene {
        script: "pc4_epi",
        group: "第4話",
        title: "エンディング",
        event: 12,
    },
    Scene {
        script: "qp_mido",
        group: QUIZ,
        title: "碧",
        event: 13,
    },
    Scene {
        script: "qp_misa",
        group: QUIZ,
        title: "美咲",
        event: 14,
    },
    Scene {
        script: "qp_tori",
        group: QUIZ,
        title: "桃里",
        event: 15,
    },
    Scene {
        script: "qp_kaor",
        group: QUIZ,
        title: "かおり",
        event: 16,
    },
    Scene {
        script: "qp_yuka",
        group: QUIZ,
        title: "ゆかり",
        event: 17,
    },
    Scene {
        script: "qp_satu",
        group: QUIZ,
        title: "さつき",
        event: 18,
    },
    Scene {
        script: "qp_ruri",
        group: QUIZ,
        title: "るり香",
        event: 19,
    },
    Scene {
        script: "qp_kiri",
        group: QUIZ,
        title: "キリシマ隊長",
        event: 20,
    },
    Scene {
        script: "qp_epi",
        group: QUIZ,
        title: "エンディング",
        event: 21,
    },
    Scene {
        script: "pm0901g",
        group: STORY,
        title: "9月1日",
        event: 23,
    },
    Scene {
        script: "pm0916g",
        group: STORY,
        title: "9月16日",
        event: 24,
    },
    Scene {
        script: "pm0925ga",
        group: STORY,
        title: "9月25日",
        event: 25,
    },
    Scene {
        script: "pm0926ga",
        group: STORY,
        title: "9月26日",
        event: 27,
    },
];

/// The scene that replays `script` (case aside).
pub fn scene(script: &str) -> Option<&'static Scene> {
    SCENES
        .iter()
        .find(|s| s.script.eq_ignore_ascii_case(script))
}

/// The variant of [`EVENTS`] a scene with `background` and `layer` on top
/// shows, if any (names as the scripts write them, case aside).
pub fn event_shot(background: &str, layer: Option<&str>) -> Option<Shot> {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    EVENTS.iter().flat_map(|e| e.iter()).copied().find(|shot| {
        same(shot.background, background)
            && match (shot.layer, layer) {
                (Some(a), Some(b)) => same(a, b),
                (None, None) => true,
                _ => false,
            }
    })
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
    fn scenes_match_their_variant() {
        let key = |bg, layer| event_shot(bg, layer).map(|s| s.key());
        assert_eq!(key("Mrinn_2", None), Some("mrinn_2"));
        assert_eq!(key("mrinn_2", Some("mrinnh_2")), Some("mrinnh_2"));
        assert_eq!(key("maya03_0", Some("maya03h_a")), Some("maya03h_a"));
        assert_eq!(key("maya03_0", None), None);
        assert_eq!(key("midori", Some("SThi01K8")), None);
        assert_eq!(key("bgsc03_0", None), None);
        assert_eq!(key("END01_04", None), Some("END01_04"));
    }

    #[test]
    fn shrinks_to_the_size_asked() {
        let sprite = Sprite::from_rgb(800, 600, &[200; 800 * 600 * 3]);
        let small = shrink(&sprite, THUMBNAIL);
        assert_eq!((small.width, small.height), THUMBNAIL);
        assert_eq!(small.pixels[..4], [200, 200, 200, 255]);
    }
}
