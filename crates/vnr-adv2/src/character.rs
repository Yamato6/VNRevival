//! Character sprites (`sys 31`).
//!
//! The engine (`0x423740` → `0x408fe0`) takes
//! `x, y, name, id, red, green, blue`:
//!
//! * the `.char` sprite is full-screen with transparency and is drawn
//!   moved by `(x, y)`; `pmail.obj` puts characters at x = −200, 0 or 200
//!   (left, centre, right);
//! * `id` names the character: showing it again replaces the old sprite
//!   and draws it over the others (newest on top);
//! * each colour channel is scaled by its value / 256 (`SubRgbChr` of the
//!   blend DLL). `pmail.obj` passes `256, 256, 256`, a warmer
//!   `256, 256, 200` or a bluer `200, 200, 256` depending on the time of
//!   day;
//! * `name.anim`, when there is one, moves the mouth while the character
//!   speaks: the first track's id is the speaker style of `sys 05`, and
//!   its first three frames are the mouth closed (as in the sprite), half
//!   and fully open. Every seven frames (`0x4093d0`), while that speaker's
//!   voice plays, the engine picks one from the voice's loudness; a pause
//!   in the voice closes the mouth.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use vnr_core::{Canvas, Sprite};

/// Mouth frames the engine reads from a `.anim`.
pub const MOUTH_FRAMES: usize = 3;
/// Frames between mouth changes (the counter of `0x4093d0`).
pub const MOUTH_PERIOD: u64 = 7;
/// Stereo frames of the voice measured for each change (10 ms; the
/// engine reads a single sample).
pub const MOUTH_WINDOW: usize = 441;
/// Peak at or below which the voice counts as a pause.
const QUIET: u16 = 64;
/// Peak below which the voice counts as normal speech, above as loud.
const LOUD: u16 = 0x3ffa;
/// The engine's mouth sequences for normal and loud speech
/// (`0x44fc14`, `0x44fc24`), stepped once per change.
const NORMAL: [u8; 16] = [1, 1, 2, 0, 1, 1, 0, 2, 1, 1, 1, 0, 2, 1, 1, 0];
const LOUD_SEQUENCE: [u8; 16] = [2, 0, 2, 1, 2, 1, 0, 2, 0, 1, 2, 1, 2, 0, 2, 1];

/// Neutral colour scale.
pub const NO_TINT: [i32; 3] = [256, 256, 256];

/// A character's mouth animation.
pub struct Mouth {
    /// Speaker style (`sys 05`) whose voice moves it.
    pub speaker: usize,
    /// Full-screen frames: closed, half open, open.
    pub frames: Vec<Sprite>,
}

/// A mouth that is part of a full-screen picture: opaque patches.
pub struct PictureMouth {
    /// Speaker style whose voice moves it.
    pub speaker: usize,
    pub x: i32,
    pub y: i32,
    /// Closed, half open, open.
    pub frames: Vec<Sprite>,
}

/// A character on the screen.
#[derive(Clone)]
pub struct Character {
    pub id: i32,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub tint: [i32; 3],
    pub sprite: Arc<Sprite>,
    /// Mouth frames, tinted like the sprite.
    pub mouth: Option<Arc<Mouth>>,
    /// Mouth frame on screen (0 = closed, as in the sprite).
    pub mouth_frame: usize,
}

impl Character {
    pub fn draw(&self, canvas: &mut Canvas) {
        canvas.draw(&self.sprite, self.x, self.y, 255);
        if self.mouth_frame > 0
            && let Some(frame) = self
                .mouth
                .as_ref()
                .and_then(|m| m.frames.get(self.mouth_frame))
        {
            canvas.draw(frame, self.x, self.y, 255);
        }
    }

    /// Same picture in the same place (the mouth aside).
    pub fn same_picture(&self, other: &Character) -> bool {
        self.id == other.id
            && self.x == other.x
            && self.y == other.y
            && Arc::ptr_eq(&self.sprite, &other.sprite)
    }

    pub fn state(&self) -> CharacterState {
        CharacterState {
            id: self.id,
            name: self.name.clone(),
            x: self.x,
            y: self.y,
            tint: self.tint,
        }
    }
}

/// The characters on screen, oldest first (drawn in that order).
#[derive(Clone, Default)]
pub struct Cast(pub Vec<Character>);

impl Cast {
    /// Adds a character, replacing the one with the same id; it is drawn
    /// last.
    pub fn show(&mut self, character: Character) {
        self.remove(character.id);
        self.0.push(character);
    }

    pub fn remove(&mut self, id: i32) {
        self.0.retain(|c| c.id != id);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn draw(&self, canvas: &mut Canvas) {
        for character in &self.0 {
            character.draw(canvas);
        }
    }

    pub fn same_picture(&self, other: &Cast) -> bool {
        self.0.len() == other.0.len() && self.0.iter().zip(&other.0).all(|(a, b)| a.same_picture(b))
    }

    /// Moves the mouths of `speaker`'s characters to `frame`, the others
    /// closed. Whether anything changed.
    pub fn set_mouths(&mut self, speaker: usize, frame: usize) -> bool {
        let mut changed = false;
        for character in &mut self.0 {
            let Some(mouth) = &character.mouth else {
                continue;
            };
            let wanted = if mouth.speaker == speaker {
                frame.min(mouth.frames.len() - 1)
            } else {
                0
            };
            if character.mouth_frame != wanted {
                character.mouth_frame = wanted;
                changed = true;
            }
        }
        changed
    }
}

/// The mouth frame for a voice peaking at `peak` (`None`: no voice).
/// `step` walks the engine's sequences: it advances whenever one is used.
pub fn mouth_frame(peak: Option<u16>, step: &mut usize) -> usize {
    let sequence = match peak {
        Some(p) if p > QUIET && p < LOUD => &NORMAL,
        Some(p) if p >= LOUD => &LOUD_SEQUENCE,
        _ => return 0,
    };
    *step = (*step + 1) % 16;
    sequence[*step] as usize
}

/// `sprite` with each channel scaled by `tint` / 256 (`SubRgbChr`).
pub fn tinted(sprite: &Sprite, tint: [i32; 3]) -> Sprite {
    if tint == NO_TINT {
        return sprite.clone();
    }
    let scale = tint.map(|v| v.clamp(0, 256) as u32);
    let mut pixels = sprite.pixels.clone();
    for px in pixels.chunks_exact_mut(4) {
        for (c, s) in px[..3].iter_mut().zip(scale) {
            *c = ((u32::from(*c) * s) >> 8) as u8;
        }
    }
    Sprite {
        width: sprite.width,
        height: sprite.height,
        pixels,
    }
}

/// A character in a save.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SavedCharacter")]
pub struct CharacterState {
    pub id: i32,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub tint: [i32; 3],
}

/// What saves hold: a [`CharacterState`], or in saves before positions
/// were known `(x, name)`.
#[derive(Deserialize)]
#[serde(untagged)]
enum SavedCharacter {
    Full {
        id: i32,
        name: String,
        x: i32,
        y: i32,
        tint: [i32; 3],
    },
    Old(i32, String),
}

impl From<SavedCharacter> for CharacterState {
    fn from(saved: SavedCharacter) -> Self {
        match saved {
            SavedCharacter::Full {
                id,
                name,
                x,
                y,
                tint,
            } => Self {
                id,
                name,
                x,
                y,
                tint,
            },
            SavedCharacter::Old(x, name) => Self {
                id: x,
                name,
                x,
                y: 0,
                tint: NO_TINT,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vnr_core::Color;

    fn sprite(rgba: [u8; 4]) -> Arc<Sprite> {
        Arc::new(Sprite {
            width: 2,
            height: 1,
            pixels: [rgba, rgba].concat(),
        })
    }

    fn character(id: i32, x: i32, sprite: Arc<Sprite>) -> Character {
        Character {
            id,
            name: format!("c{id}"),
            x,
            y: 0,
            tint: NO_TINT,
            sprite,
            mouth: None,
            mouth_frame: 0,
        }
    }

    #[test]
    fn tint_scales_each_channel() {
        let s = tinted(&sprite([200, 100, 255, 255]), [256, 128, 200]);
        assert_eq!(&s.pixels[..4], &[200, 50, 199, 255]);
    }

    #[test]
    fn showing_an_id_again_replaces_it_on_top() {
        let mut cast = Cast::default();
        cast.show(character(1, -200, sprite([255, 0, 0, 255])));
        cast.show(character(2, 0, sprite([0, 255, 0, 255])));
        cast.show(character(1, 200, sprite([0, 0, 255, 255])));
        let ids: Vec<(i32, i32)> = cast.0.iter().map(|c| (c.id, c.x)).collect();
        assert_eq!(ids, [(2, 0), (1, 200)]);
        // Drawn at its x, over the older one.
        let mut canvas = Canvas::new(4, 1);
        canvas.clear(Color::BLACK);
        cast.0[0].x = 1;
        cast.0[1].x = 2;
        cast.draw(&mut canvas);
        assert_eq!(canvas.pixel(0, 0), Color::BLACK);
        assert_eq!(canvas.pixel(1, 0), Color::rgb(0, 255, 0));
        assert_eq!(canvas.pixel(2, 0), Color::rgb(0, 0, 255));
        assert_eq!(canvas.pixel(3, 0), Color::rgb(0, 0, 255));
    }

    #[test]
    fn mouths_follow_their_speaker() {
        let mut cast = Cast::default();
        let mut c = character(1, 0, sprite([0, 0, 0, 255]));
        c.mouth = Some(Arc::new(Mouth {
            speaker: 3,
            frames: vec![(*sprite([0, 0, 0, 0])).clone(); 3],
        }));
        cast.show(c);
        assert!(!cast.set_mouths(3, 0));
        assert!(cast.set_mouths(3, 2));
        assert_eq!(cast.0[0].mouth_frame, 2);
        // Another speaker: closed.
        assert!(cast.set_mouths(4, 1));
        assert_eq!(cast.0[0].mouth_frame, 0);
    }

    #[test]
    fn mouth_frames_follow_the_voice() {
        let mut step = 0;
        assert_eq!(mouth_frame(None, &mut step), 0);
        assert_eq!(mouth_frame(Some(64), &mut step), 0);
        assert_eq!(step, 0);
        let speech: Vec<usize> = (0..4).map(|_| mouth_frame(Some(1000), &mut step)).collect();
        assert_eq!(speech, [1, 2, 0, 1]);
        assert_eq!(mouth_frame(Some(30000), &mut step), 1);
        step = 15;
        assert_eq!(mouth_frame(Some(30000), &mut step), 2);
        assert_eq!(step, 0);
    }

    #[test]
    fn old_saves_give_the_x() {
        let old: CharacterState = serde_json::from_str(r#"[200, "STHI01K0"]"#).unwrap();
        assert_eq!((old.id, old.x, old.tint), (200, 200, NO_TINT));
        let new = CharacterState {
            id: 5,
            name: "STHI01K0".into(),
            x: -200,
            y: 0,
            tint: [256, 256, 200],
        };
        let json = serde_json::to_string(&new).unwrap();
        assert_eq!(serde_json::from_str::<CharacterState>(&json).unwrap(), new);
    }
}
