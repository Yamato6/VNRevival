//! The game's data. Packs and pictures are read by
//! [`vnr_mainsystem::assets`]; this adds what the later engine does with
//! names: the folders of a picture, and the music with its intro.
//!
//! A member is named by pack and path, `GRAPHIC/ADDCHAR/ST_YHK2a.CHR`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use overflow_mainsystem::Cmap;
use overflow_mainsystem::ini::Profile;
pub use overflow_mainsystem::ini::read_profile;
use overflow_mainsystem::xml_script::picture_suffix;
use vnr_core::ogg::Ogg;
use vnr_core::{Clip, Sprite};
use vnr_mainsystem::assets::{Assets as Packs, Picture, pack_dir};
use vnr_mainsystem::wipe::Mask;

use crate::PACKS;
use crate::vm::{self, Library};

/// What a picture is loaded as, which gives its folder and extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Background,
    Event,
    Character,
    /// `LOADADDCHAR`.
    Added,
}

/// The member a picture name and its suffix stand for.
pub fn picture_path(kind: Kind, picture: &vm::Picture) -> String {
    let name = format!("{}{}", picture.name, picture_suffix(picture.suffix));
    match kind {
        Kind::Background => format!("GRAPHIC/{name}.BGD"),
        Kind::Event => format!("GRAPHIC/{name}.CGD"),
        Kind::Character => format!("GRAPHIC/{name}.CHR"),
        Kind::Added => format!("GRAPHIC/ADDCHAR/{name}.CHR"),
    }
}

pub fn voice_path(name: &str) -> String {
    format!("VOICE/{name}.ogg")
}

pub fn effect_path(name: &str) -> String {
    format!("SOUND/{name}.ogg")
}

pub fn music_path(name: &str) -> String {
    format!("SOUND/BGM/{name}.ogg")
}

/// Played once before the track of the same name.
pub fn intro_path(name: &str) -> String {
    format!("SOUND/BGM/INTORO/{name}.ogg")
}

/// The open packs.
#[derive(Debug)]
pub struct Assets {
    packs: Packs,
    /// The last track decoded: a whole one takes tens of megabytes.
    music: Option<(String, bool, Arc<Clip>)>,
}

impl Assets {
    pub fn open(root: &Path) -> Result<Self, String> {
        Ok(Self {
            packs: Packs::open_packs(root, &PACKS)?,
            music: None,
        })
    }

    /// Whether `PACK/path` exists.
    pub fn has(&self, path: &str) -> bool {
        self.packs.has(path)
    }

    pub fn picture(&mut self, path: &str) -> Option<Picture> {
        self.packs.picture(path)
    }

    pub fn sprite(&mut self, path: &str) -> Option<Arc<Sprite>> {
        Some(self.packs.picture(path)?.sprite)
    }

    /// A wipe mask (`GRAPHIC/ALPMASK/nnnn.ALP`), `None` without a word when the
    /// game has none (Ver1.1 ships no masks).
    pub fn mask(&mut self, path: &str) -> Option<Mask> {
        let (width, height, values) = self.has(path).then(|| self.packs.mask(path))??;
        Some(Mask {
            width,
            height,
            values,
        })
    }

    pub fn click_map(&mut self, path: &str) -> Option<Cmap> {
        self.packs.click_map(path)
    }

    /// A voice or an effect; `None`, without a word, for one the game
    /// lacks (93 voices of the scripts are in no pack).
    pub fn sound(&mut self, path: &str) -> Option<Arc<Clip>> {
        self.has(path).then(|| self.packs.sound(path, false))?
    }

    /// A settings file of `INI.cmp`.
    pub fn profile(&mut self, name: &str) -> Result<Profile, String> {
        let path = format!("INI/{name}.INI");
        let data = (self.packs.read(&path)).ok_or_else(|| format!("{path} is missing"))?;
        read_profile(&data).map_err(|e| format!("{path}: {e}"))
    }

    fn decode(&mut self, path: &str) -> Option<Clip> {
        let data = self.packs.read(path)?;
        match Ogg::decode(&data) {
            Ok(ogg) => Some(ogg.clip()),
            Err(e) => {
                self.packs.report(path, &e);
                None
            }
        }
    }

    /// A track with its intro before it (`Bgm_Start` `0x10002120`): the
    /// intro plays once, and the track again and again if `looping`.
    pub fn music(&mut self, name: &str, looping: bool) -> Option<Arc<Clip>> {
        let key = name.to_uppercase();
        if let Some((k, l, clip)) = &self.music
            && (k, *l) == (&key, looping)
        {
            return Some(clip.clone());
        }
        let mut clip = self.decode(&music_path(name))?;
        if looping {
            clip = clip.looping_from(0);
        }
        let intro = intro_path(name);
        if self.has(&intro)
            && let Some(intro) = self.decode(&intro)
        {
            clip = clip.after(&intro);
        }
        let clip = Arc::new(clip);
        self.music = Some((key, looping, clip.clone()));
        Some(clip)
    }
}

/// The pack folder of the game in `root`, where the script packs are.
pub fn script_packs(root: &Path) -> Result<PathBuf, String> {
    Ok(pack_dir(root).ok_or("the pack folder is missing")?)
}

/// The scripts of the game in `root`.
pub fn library(root: &Path) -> Result<Library, String> {
    Library::open(&script_packs(root)?)
}
