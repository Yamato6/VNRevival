//! Access to the game's packs, with decoded pictures cached.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;

use overflow_adv2::anim::FrameEncoding;
use overflow_adv2::script::Script;
use overflow_adv2::text::{Library, Translation};
use overflow_adv2::{Anim, Image, Pack, PixelFormat, audio, graphic, image};
use vnr_core::audio::SAMPLE_RATE;
use vnr_core::{BackendError, Clip, Color, Sprite};

use crate::character::{MOUTH_FRAMES, Mouth, PictureMouth};

type PackFile = Pack<BufReader<File>>;

fn open_pack(root: &Path, name: &str) -> Result<Option<PackFile>, BackendError> {
    let Some(path) = vnr_core::resolve_ci(root, &format!("PACK/{name}")) else {
        return Ok(None);
    };
    Ok(Some(
        Pack::open(&path).map_err(|e| format!("{}: {e}", path.display()))?,
    ))
}

/// The four packs of an install.
pub struct Assets {
    script: PackFile,
    graphic: PackFile,
    sound: Option<PackFile>,
    voice: Option<PackFile>,
    pictures: HashMap<String, Option<Arc<Sprite>>>,
    animations: HashMap<String, Option<Arc<Vec<Sprite>>>>,
    mouths: HashMap<String, Option<Arc<Mouth>>>,
    /// The translation applied to the scripts as they are read.
    translation: Option<Translated>,
    /// Rate the sounds and voices play at (`Layout::sample_rate`): 44 100
    /// Hz for Pure Mail, 22 050 Hz for build 201.
    rate: u32,
}

/// A translation in use.
struct Translated {
    /// The mod it comes from, for messages.
    id: String,
    translation: Translation,
    /// Which parameters of the shared functions are text.
    library: Library,
    /// Scripts whose problems were already printed.
    reported: HashSet<String>,
}

impl Assets {
    pub fn open(root: &Path) -> Result<Self, BackendError> {
        let required = |name: &str| -> Result<PackFile, BackendError> {
            open_pack(root, name)?.ok_or_else(|| format!("PACK/{name} is missing").into())
        };
        let script = required("SCRIPT.DAT")?;
        let rate = script.layout().sample_rate();
        Ok(Self {
            script,
            graphic: required("GRAPHIC.DAT")?,
            sound: open_pack(root, "SOUND.DAT")?,
            voice: open_pack(root, "VOICE.DAT")?,
            pictures: HashMap::new(),
            animations: HashMap::new(),
            mouths: HashMap::new(),
            translation: None,
            rate,
        })
    }

    /// The rate the packs' sounds were made for.
    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    /// Translates the scripts read from now on with the texts of mod
    /// `id`, or stops translating them (`None`). The text parameters of
    /// the shared functions are learnt from every script of the pack, as
    /// `vntools adv2 text export` learns them.
    pub fn set_translation(
        &mut self,
        translation: Option<(String, Translation)>,
    ) -> Result<(), BackendError> {
        self.translation = None;
        let Some((id, translation)) = translation else {
            return Ok(());
        };
        let names: Vec<String> = self
            .script
            .entries()
            .iter()
            .map(|e| e.name.clone())
            .collect();
        crate::mods::report(
            &id,
            &translation.unknown_scripts(names.iter().map(String::as_str)),
        );
        let mut scripts = Vec::with_capacity(names.len());
        for name in &names {
            if name.to_ascii_lowercase().ends_with(".obj") {
                scripts.push(self.script(name)?);
            }
        }
        let library = Library::from_scripts_in(&scripts, self.script.layout());
        self.translation = Some(Translated {
            id,
            translation,
            library,
            reported: HashSet::new(),
        });
        Ok(())
    }

    /// Puts the translation in use, if any, into `script` (named `name`),
    /// in place of an earlier one.
    pub fn translate(&mut self, name: &str, script: &mut Script) {
        script.clear_texts();
        let Some(t) = &mut self.translation else {
            return;
        };
        let (_, issues) = t.translation.apply(name, script, &t.library);
        if t.reported.insert(name.to_ascii_lowercase()) {
            crate::mods::report(&t.id, &issues);
        }
    }

    /// A script by name, with or without `.obj`.
    pub fn script(&mut self, name: &str) -> Result<Script, BackendError> {
        let file = if name.to_ascii_lowercase().ends_with(".obj") {
            name.to_owned()
        } else {
            format!("{name}.obj")
        };
        let entry = self
            .script
            .find(&file)
            .ok_or_else(|| format!("script {file} not found"))?
            .clone();
        let data = self.script.read(&entry)?;
        let mut script = Script::parse(&data).map_err(|e| format!("{file}: {e}"))?;
        self.translate(&file, &mut script);
        Ok(script)
    }

    /// A grey picture (rules, masks) as `(width, height, values)`, rows
    /// top-down. Not cached.
    pub fn gray(&mut self, file: &str) -> Option<(u32, u32, Vec<u8>)> {
        let entry = self.graphic.find(file)?.clone();
        let data = self.graphic.read(&entry).ok()?;
        let image = graphic::decode(&entry.name, &data)
            .ok()?
            .into_iter()
            .next()?
            .image;
        (image.format == PixelFormat::Gray8).then_some((image.width, image.height, image.pixels))
    }

    /// Whether `GRAPHIC.DAT` holds `file` (name and extension, any case).
    pub fn has_graphic(&self, file: &str) -> bool {
        self.graphic.find(file).is_some()
    }

    /// Whether `SOUND.DAT` holds `file` (name and extension, any case).
    pub fn has_sound(&self, file: &str) -> bool {
        self.sound.as_ref().is_some_and(|p| p.find(file).is_some())
    }

    /// Whether `VOICE.DAT` holds `file` (name and extension, any case).
    pub fn has_voice(&self, file: &str) -> bool {
        self.voice.as_ref().is_some_and(|p| p.find(file).is_some())
    }

    /// The first picture of `stem` with one of `extensions`, or `None`
    /// if there is no such file.
    pub fn picture(&mut self, stem: &str, extensions: &[&str]) -> Option<Arc<Sprite>> {
        let key = format!("{}|{}", stem.to_ascii_lowercase(), extensions.join(","));
        if let Some(cached) = self.pictures.get(&key) {
            return cached.clone();
        }
        let sprite = extensions.iter().find_map(|ext| {
            let entry = self.graphic.find(&format!("{stem}.{ext}"))?.clone();
            let data = self.graphic.read(&entry).ok()?;
            let picture = graphic::decode(&entry.name, &data)
                .ok()?
                .into_iter()
                .next()?;
            Some(Arc::new(to_sprite(picture.image)))
        });
        self.pictures.insert(key, sprite.clone());
        sprite
    }

    /// A picture that places itself on screen (build 201's `.sanm`
    /// patches), with that place; not cached.
    pub fn placed_picture(&mut self, file: &str) -> Option<(Sprite, (i32, i32))> {
        let entry = self.graphic.find(file)?.clone();
        let data = self.graphic.read(&entry).ok()?;
        let picture = graphic::decode(&entry.name, &data)
            .ok()?
            .into_iter()
            .next()?;
        let (x, y) = picture.position?;
        Some((to_sprite(picture.image), (x as i32, y as i32)))
    }

    /// The frames of a small sequence animation (`stem.anim`), cut to
    /// `width` × `height`. `None` if missing or undecodable.
    pub fn animation(&mut self, stem: &str, width: u32, height: u32) -> Option<Arc<Vec<Sprite>>> {
        let key = format!("{}|anim", stem.to_ascii_lowercase());
        if let Some(cached) = self.animations.get(&key) {
            return cached.clone();
        }
        let frames = (|| {
            let entry = self.graphic.find(&format!("{stem}.anim"))?.clone();
            let data = self.graphic.read(&entry).ok()?;
            let anim = Anim::parse(&data).ok()?;
            let mut frames = Vec::with_capacity(anim.frames.len());
            for frame in &anim.frames {
                let bytes = data.get(frame.offset..frame.offset + frame.size)?;
                let image = match frame.encoding {
                    FrameEncoding::Char => match char_frame(bytes, width, height) {
                        Some(image) => Ok(image),
                        None => anim.decode_frame(&data, frame),
                    },
                    FrameEncoding::Bgr => anim.decode_frame(&data, frame),
                }
                .ok()?;
                frames.push(to_sprite(image));
            }
            (!frames.is_empty()).then(|| Arc::new(frames))
        })();
        self.animations.insert(key, frames.clone());
        frames
    }

    /// The first `count` frames of sequence animation `stem.anim` as
    /// full-screen pictures, each where the engine draws it (not cached).
    /// `None` if missing, shorter or undecodable.
    pub fn screen_frames(&mut self, stem: &str, count: usize) -> Option<Vec<Sprite>> {
        let entry = self.graphic.find(&format!("{stem}.anim"))?.clone();
        let data = self.graphic.read(&entry).ok()?;
        let anim = Anim::parse(&data).ok()?;
        let frames = anim.frames.get(..count)?;
        frames
            .iter()
            .map(|frame| {
                let bytes = data.get(frame.offset..frame.offset + frame.size)?;
                let image = match frame.encoding {
                    FrameEncoding::Char => {
                        image::decode_char(bytes, image::SCREEN_WIDTH, image::SCREEN_HEIGHT)
                    }
                    FrameEncoding::Bgr => anim.decode_frame(&data, frame),
                }
                .ok()?;
                Some(to_sprite(image))
            })
            .collect()
    }

    /// The mouth of character sprite `stem` (`stem.anim`), if it has one.
    /// The engine takes the first three frames of the first track, each
    /// a full-screen `.char`, whatever their size suggests.
    pub fn mouth(&mut self, stem: &str) -> Option<Arc<Mouth>> {
        let key = stem.to_ascii_lowercase();
        if let Some(cached) = self.mouths.get(&key) {
            return cached.clone();
        }
        let mouth = (|| {
            let entry = self.graphic.find(&format!("{stem}.anim"))?.clone();
            let data = self.graphic.read(&entry).ok()?;
            let anim = Anim::parse(&data).ok()?;
            let track = anim.tracks.first()?;
            let mut frames = Vec::new();
            for slot in 1..=MOUTH_FRAMES {
                let Some(frame) = anim.frames.iter().find(|f| f.track == 0 && f.slot == slot)
                else {
                    break;
                };
                let bytes = data.get(frame.offset..frame.offset + frame.size)?;
                let image =
                    image::decode_char(bytes, image::SCREEN_WIDTH, image::SCREEN_HEIGHT).ok()?;
                frames.push(to_sprite(image));
            }
            (!frames.is_empty()).then(|| {
                Arc::new(Mouth {
                    speaker: track.unknown as usize,
                    frames,
                })
            })
        })();
        self.mouths.insert(key, mouth.clone());
        mouth
    }

    /// The mouths drawn over full-screen picture `stem` (`stem.anim`,
    /// not cached); empty when it has none.
    pub fn picture_mouths(&mut self, stem: &str) -> Vec<PictureMouth> {
        let Some(entry) = self.graphic.find(&format!("{stem}.anim")).cloned() else {
            return Vec::new();
        };
        let Ok(data) = self.graphic.read(&entry) else {
            return Vec::new();
        };
        let Ok(anim) = Anim::parse(&data) else {
            return Vec::new();
        };
        (anim.tracks.iter().enumerate())
            .map(|(n, track)| PictureMouth {
                speaker: track.unknown as usize,
                x: track.rect.x as i32,
                y: track.rect.y as i32,
                frames: (1..=MOUTH_FRAMES)
                    .map_while(|slot| {
                        let frame = (anim.frames.iter())
                            .find(|f| (f.track, f.slot) == (n, slot))
                            .filter(|f| f.encoding == FrameEncoding::Bgr)?;
                        anim.decode_frame(&data, frame).ok().map(to_sprite)
                    })
                    .collect(),
            })
            .filter(|mouth| !mouth.frames.is_empty())
            .collect()
    }

    /// A sound effect or music track from `SOUND.DAT`.
    pub fn sound(&mut self, name: &str) -> Option<Arc<Clip>> {
        load_clip(self.sound.as_mut()?, name, self.rate)
    }

    /// The bytes of `file` (name and extension) in `SOUND.DAT`,
    /// decompressed: build 201's `.midd` music, say.
    pub fn sound_data(&mut self, file: &str) -> Option<Vec<u8>> {
        let pack = self.sound.as_mut()?;
        let entry = pack.find(file)?.clone();
        pack.read(&entry).ok()
    }

    /// Numbers of the music tracks (`MM%03d`) in `SOUND.DAT`, in order.
    pub fn music_tracks(&self) -> Vec<i32> {
        let Some(pack) = &self.sound else {
            return Vec::new();
        };
        let mut tracks: Vec<i32> = pack
            .entries()
            .iter()
            .filter_map(|e| {
                let name = e.name.to_ascii_lowercase();
                let (stem, ext) = name.rsplit_once('.')?;
                let digits = stem.strip_prefix("mm")?;
                (matches!(ext, "adps" | "adp4")
                    && digits.len() == 3
                    && digits.bytes().all(|b| b.is_ascii_digit()))
                .then(|| digits.parse().ok())?
            })
            .collect();
        tracks.sort_unstable();
        tracks.dedup();
        tracks
    }

    /// A voice from `VOICE.DAT`.
    pub fn voice(&mut self, name: &str) -> Option<Arc<Clip>> {
        load_clip(self.voice.as_mut()?, name, self.rate)
    }
}

/// Decodes one sequence frame at the screen size and keeps its top-left
/// `width` × `height`. Decoding at the picture's own size reads the
/// frame's leading transparent rows as the whole picture, so it came out
/// empty. `None` if the frame does not decode or the cut is off screen.
fn char_frame(bytes: &[u8], width: u32, height: u32) -> Option<Image> {
    // Every sequence frame covers the screen; the picture of a pop-up is
    // its top-left part, the size in the table.
    let (screen_w, screen_h) = (image::SCREEN_WIDTH, image::SCREEN_HEIGHT);
    if width > screen_w || height > screen_h {
        return None;
    }
    let full = image::decode_char(bytes, screen_w, screen_h).ok()?;
    let row = screen_w as usize * 4;
    let cut = width as usize * 4;
    let pixels = (0..height as usize)
        .flat_map(|y| full.pixels[y * row..y * row + cut].iter().copied())
        .collect();
    Some(Image {
        width,
        height,
        format: PixelFormat::Rgba8,
        pixels,
    })
}

/// A decoded image as a sprite; grey masks become white with alpha.
fn to_sprite(image: Image) -> Sprite {
    match image.format {
        PixelFormat::Rgb8 => Sprite::from_rgb(image.width, image.height, &image.pixels),
        PixelFormat::Rgba8 => Sprite::from_rgba(image.width, image.height, image.pixels),
        PixelFormat::Gray8 => {
            Sprite::from_mask(image.width, image.height, &image.pixels, Color::WHITE)
        }
    }
}

/// Decodes `name.adp4` or `name.adps` (music loops after its intro),
/// made for `rate` Hz, at the mixer's rate.
fn load_clip(pack: &mut PackFile, name: &str, rate: u32) -> Option<Arc<Clip>> {
    if name.is_empty() {
        return None;
    }
    let entry = pack
        .find(&format!("{name}.adp4"))
        .or_else(|| pack.find(&format!("{name}.adps")))?
        .clone();
    let data = pack.read(&entry).ok()?;
    let clip = if entry.name.to_ascii_lowercase().ends_with(".adps") {
        let music = audio::decode_adps(&data).ok()?;
        // Each block on its own, so the loop starts where it should.
        let mut samples = at_mixer_rate(&music.intro, rate);
        let start = samples.len() / 2;
        samples.extend_from_slice(&at_mixer_rate(&music.looped, rate));
        Clip::stereo(samples).looping_from(start).lossy()
    } else {
        let mono = audio::decode_adp4(&data).ok()?;
        if rate == SAMPLE_RATE {
            Clip::mono(&mono)
        } else {
            let stereo: Vec<i16> = mono.iter().flat_map(|&s| [s, s]).collect();
            Clip::stereo(at_mixer_rate(&stereo, rate))
        }
        .lossy()
    };
    Some(Arc::new(clip))
}

/// Interleaved stereo samples made for `rate` Hz, at the mixer's rate.
fn at_mixer_rate(stereo: &[i16], rate: u32) -> Vec<i16> {
    vnr_core::ogg::resample_stereo(stereo, rate, SAMPLE_RATE)
}
