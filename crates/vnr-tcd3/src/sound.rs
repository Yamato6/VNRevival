//! The engine's 24 sound slots on VNRevival's mixer (`Cmd_Sound`,
//! `0x412f80`; `Cmd_SoundStop`, `0x413220`; `Snd_Play`, `0x42c970`;
//! `Snd_Stop`, `0x42bdb0`).
//!
//! Slots 0–7 are voices (`TALK`, inline `@TALK` uses 0), 8–15 music
//! (`BGM "0"`–`"7"`), 16–23 effects (`SE 1`–`7`). The game uses the voice
//! slot 0, music `"A"` (slots 14 and 15 in turn, so that one can fade out
//! while the next starts) and effects 1–5. Each maps to its own mixer
//! channel: voice 0 → 0, effect n → n, music n → 8 + n.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use vnr_core::{Clip, FULL_VOLUME, Mixer};

use crate::assets::Assets;

/// Mixer channels the game needs.
pub const CHANNELS: usize = 16;
/// The voice channel.
pub const VOICE: usize = 0;

/// What a sound slot plays, as saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playing {
    pub file: String,
    pub looping: bool,
    /// 0–100.
    pub volume: u8,
}

/// Kind of sound, for the player's volume settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Voice,
    Effect,
    Music,
}

/// A mixer channel's kind.
pub fn kind(channel: usize) -> Kind {
    match channel {
        VOICE => Kind::Voice,
        1..=7 => Kind::Effect,
        _ => Kind::Music,
    }
}

/// The music channel for `"0"`–`"7"`, or `"A"`: the one of 6 and 7 that
/// is free when starting (`0x40de60`), the playing one when stopping.
pub fn music_channel(name: &str, starting: bool, busy: impl Fn(usize) -> bool) -> Option<usize> {
    if name.starts_with('A') {
        let (a, b) = (busy(8 + 6), busy(8 + 7));
        let n = if starting {
            if a && !b { 7 } else { 6 }
        } else if b && !a {
            7
        } else {
            6
        };
        return Some(8 + n);
    }
    let n: usize = name.trim().parse().ok()?;
    (n < 8).then_some(8 + n)
}

/// The sound slots.
#[derive(Debug, Default)]
pub struct Sound {
    pub mixer: Option<Mixer>,
    pub playing: Vec<Option<Playing>>,
    /// Player volumes, 0–256 (music, voice, effects).
    pub volumes: [u16; 3],
    /// Music and effects drop to 70 % while a voice plays (`0x42baf0`).
    pub duck: bool,
    ducked: bool,
}

impl Sound {
    pub fn new() -> Self {
        Self {
            mixer: None,
            playing: vec![None; CHANNELS],
            volumes: [FULL_VOLUME; 3],
            duck: false,
            ducked: false,
        }
    }

    fn player_volume(&self, channel: usize) -> u16 {
        match kind(channel) {
            Kind::Music => self.volumes[0],
            Kind::Voice => self.volumes[1],
            Kind::Effect => self.volumes[2],
        }
    }

    fn level(&self, channel: usize, volume: u8) -> u16 {
        let level = u32::from(self.player_volume(channel)) * u32::from(volume.min(100)) / 100;
        if self.ducked && kind(channel) != Kind::Voice {
            (level * 70 / 100) as u16
        } else {
            level as u16
        }
    }

    /// Whether a channel is sounding.
    pub fn busy(&self, channel: usize) -> bool {
        self.mixer.as_ref().is_some_and(|m| m.is_playing(channel))
    }

    /// Plays `file` on `channel`. A looping file already playing there is
    /// not started again.
    pub fn play(
        &mut self,
        assets: &mut Assets,
        channel: usize,
        file: &str,
        looping: bool,
        volume: u8,
    ) {
        if channel >= CHANNELS {
            return;
        }
        let same = self.playing[channel]
            .as_ref()
            .is_some_and(|p| p.file.eq_ignore_ascii_case(file) && p.looping && looping);
        if same && self.busy(channel) {
            return;
        }
        self.playing[channel] = Some(Playing {
            file: file.to_string(),
            looping,
            volume,
        });
        self.start(assets, channel);
    }

    fn start(&mut self, assets: &mut Assets, channel: usize) {
        let Some(p) = self.playing[channel].clone() else {
            return;
        };
        let Some(mixer) = &self.mixer else { return };
        match assets.sound(&p.file, p.looping) {
            Some(clip) => mixer.play(channel, clip, self.level(channel, p.volume)),
            None => mixer.stop(channel),
        }
    }

    /// Stops a channel, fading over `ms` (under 20 ms: at once).
    pub fn stop(&mut self, channel: usize, ms: u32) {
        if channel >= CHANNELS {
            return;
        }
        self.playing[channel] = None;
        if let Some(m) = &self.mixer {
            if ms < 20 {
                m.stop(channel);
            } else {
                m.fade_out(
                    channel,
                    (ms as usize) * vnr_core::audio::SAMPLE_RATE as usize / 1000,
                );
            }
        }
    }

    /// `SND_STOP`: every channel.
    pub fn stop_all(&mut self, ms: u32) {
        for c in 0..CHANNELS {
            self.stop(c, ms);
        }
    }

    /// Forgets sounds that ended by themselves (played once), and lowers
    /// or restores the music and effects around a voice.
    pub fn tidy(&mut self) {
        for c in 0..CHANNELS {
            if self.playing[c].as_ref().is_some_and(|p| !p.looping) && !self.busy(c) {
                self.playing[c] = None;
            }
        }
        let ducked = self.duck && self.busy(VOICE);
        if ducked != self.ducked {
            self.ducked = ducked;
            self.set_volumes(self.volumes);
        }
    }

    /// Applies new player volumes to what plays.
    pub fn set_volumes(&mut self, volumes: [u16; 3]) {
        self.volumes = volumes;
        for c in 0..CHANNELS {
            if let (Some(p), Some(m)) = (&self.playing[c], &self.mixer) {
                m.set_volume(c, self.level(c, p.volume));
            }
        }
    }

    /// Starts again the looping sounds of a restored state.
    pub fn restore(&mut self, assets: &mut Assets, playing: Vec<Option<Playing>>) {
        self.stop_all(0);
        self.playing = playing;
        self.playing.resize(CHANNELS, None);
        for c in 0..CHANNELS {
            if self.playing[c].as_ref().is_some_and(|p| p.looping) {
                self.start(assets, c);
            } else {
                self.playing[c] = None;
            }
        }
    }

    /// A clip for the interface (the music room).
    pub fn clip(assets: &mut Assets, file: &str) -> Option<Arc<Clip>> {
        assets.sound(file, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_a_takes_turns() {
        assert_eq!(music_channel("A", true, |_| false), Some(14));
        assert_eq!(music_channel("A", true, |c| c == 14), Some(15));
        assert_eq!(music_channel("A", true, |c| c == 15), Some(14));
        assert_eq!(music_channel("A", false, |c| c == 15), Some(15));
        assert_eq!(music_channel("2", true, |_| false), Some(10));
        assert_eq!(music_channel("9", true, |_| false), None);
    }
}
