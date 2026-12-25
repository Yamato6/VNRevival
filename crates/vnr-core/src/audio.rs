//! A small software mixer: a fixed number of channels, each playing one
//! clip of 44.1 kHz 16-bit stereo, optionally looping.
//!
//! The frontend pulls samples with [`Mixer::mix`] (from its audio
//! callback, or once per frame in headless mode); games start and stop
//! clips from the main thread. The mixer is cheap to clone and shared
//! between both.
//!
//! Three things keep the output free of clicks and harsh distortion
//! without changing how the clips sound:
//!
//! * a clip that is stopped or replaced fades out over
//!   [`RAMP_FRAMES`] instead of being cut (the channel is free at once);
//! * volume changes (of a channel or the master) slide over the same
//!   time instead of jumping;
//! * when the channels add up to more than full scale, a limiter lowers
//!   the whole mix for a moment instead of clipping each sample.
//!
//! [`Mixer::set_clean`] adds an optional filter for lossy clips (see
//! [`Clip::lossy`]): see [`Dehiss`]. [`Mixer::set_ducking`] lowers the
//! other channels while one of them (the voices) plays: see [`Ducking`].
//!
//! Besides clips, a channel can play a [`Stream`], which makes its samples
//! as they are needed (a MIDI synthesizer, for example).

use std::sync::{Arc, Mutex, MutexGuard};

/// Output rate of the mixer.
pub const SAMPLE_RATE: u32 = 44_100;

/// Full volume for [`Mixer::play`] and [`Mixer::set_volume`].
pub const FULL_VOLUME: u16 = 256;

/// Length of the short fades that keep stops and volume changes from
/// clicking: 5 ms.
pub const RAMP_FRAMES: usize = 220;

/// Gain of a voice at full channel and master volume.
const UNIT_GAIN: i32 = FULL_VOLUME as i32 * FULL_VOLUME as i32;

/// Most voices kept fading out after being stopped.
const MAX_TAILS: usize = 16;

/// Audio made while it plays: interleaved stereo 16-bit samples at
/// [`SAMPLE_RATE`]. [`Mixer::mix`] calls it from the audio thread, so it
/// should be quick.
pub trait Stream: Send {
    /// Fills `out` with the next samples. Returns `false` once the stream
    /// is over; the samples written in that call still play.
    fn fill(&mut self, out: &mut [i16]) -> bool;
}

/// Lowering every other channel to half while one channel plays (the
/// voices, usually), and for a while after it stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ducking {
    /// The channel that lowers the others.
    pub channel: usize,
    /// Stereo frames the others stay lowered after it stops.
    pub hold: usize,
}

/// What a channel plays.
enum Source {
    Clip(Arc<Clip>),
    Stream {
        stream: Box<dyn Stream>,
        /// The block made for the current [`Voice::render`].
        buffer: Vec<i16>,
        /// The stream said it is over.
        ended: bool,
    },
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Source::Clip(clip) => f.debug_tuple("Clip").field(&clip.frames()).finish(),
            Source::Stream { ended, .. } => f.debug_struct("Stream").field("ended", ended).finish(),
        }
    }
}

/// Decoded audio: interleaved stereo 16-bit samples at [`SAMPLE_RATE`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clip {
    samples: Vec<i16>,
    /// Frame where playback continues after the end, when looping.
    loop_start: Option<usize>,
    /// Decoded from a lossy format (see [`Clip::lossy`]).
    lossy: bool,
}

impl Clip {
    /// From interleaved stereo samples.
    pub fn stereo(samples: Vec<i16>) -> Self {
        assert!(
            samples.len().is_multiple_of(2),
            "stereo clip with an odd sample count"
        );
        Self {
            samples,
            loop_start: None,
            lossy: false,
        }
    }

    /// From mono samples (played on both channels).
    pub fn mono(samples: &[i16]) -> Self {
        Self::stereo(samples.iter().flat_map(|&s| [s, s]).collect())
    }

    /// Makes the clip repeat from `frame` (0 = the whole clip) after it
    /// reaches its end.
    pub fn looping_from(mut self, frame: usize) -> Self {
        self.loop_start = Some(frame.min(self.frames().saturating_sub(1)));
        self
    }

    /// Puts `intro` before the clip: it plays once, and a clip that
    /// loops goes back to where it looped before.
    pub fn after(mut self, intro: &Clip) -> Self {
        let frames = intro.frames();
        self.samples.splice(0..0, intro.samples.iter().copied());
        self.loop_start = self.loop_start.map(|start| start + frames);
        self
    }

    /// Makes the clip play once and end.
    pub fn without_loop(mut self) -> Self {
        self.loop_start = None;
        self
    }

    /// Marks the clip as decoded from a lossy format (ADPCM, for
    /// example), so [`Mixer::set_clean`] filters it.
    pub fn lossy(mut self) -> Self {
        self.lossy = true;
        self
    }

    /// Length in stereo frames.
    pub fn frames(&self) -> usize {
        self.samples.len() / 2
    }

    pub fn is_looping(&self) -> bool {
        self.loop_start.is_some()
    }

    pub fn is_lossy(&self) -> bool {
        self.lossy
    }
}

/// Hiss reduction for lossy clips, mostly 4-bit ADPCM.
///
/// ADPCM's noise follows the signal's level, and it is heard where the
/// signal is quiet: the ends of words, breaths, fades. Measured on Pure
/// Mail's voices, the share of the high band rises from about −27 dB of
/// the signal at a moderate level to −15 dB at the quietest; loud
/// passages and exact silence are clean.
///
/// So this only acts on quiet passages: the signal is split at 4 kHz,
/// and the high band is lowered (down to [`Dehiss::FLOOR`]) as the
/// signal's level falls below [`Dehiss::THRESHOLD`]. Above it the clip
/// passes unchanged.
///
/// The values were tuned on Pure Mail's voices, by the energy of the
/// high band in 10 ms windows: about −6 dB in quiet windows (RMS under
/// 300), −0.4 dB in moderate ones and nothing measurable in loud ones.
#[derive(Debug, Clone)]
struct Dehiss {
    /// Low-pass state (two delayed inputs and outputs), per side.
    low: [[f32; 4]; 2],
    /// Level of the signal (rectified, smoothed).
    level: f32,
    /// Gain of the high band now.
    gain: f32,
}

impl Dehiss {
    /// Level (of the rectified signal) under which the high band is
    /// lowered: about −27 dBFS.
    const THRESHOLD: f32 = 1500.0;
    /// Lowest gain of the high band (about −10 dB).
    const FLOOR: f32 = 0.3;
    /// Second-order Butterworth low pass at 4 kHz (b0, b1, b2, a1, a2);
    /// the high band is what it leaves out.
    const SPLIT: [f32; 5] = [
        0.057_200_4,
        0.114_400_7,
        0.057_200_4,
        -1.218_879_3,
        0.447_680_8,
    ];
    /// Level follower: 1 ms up, 15 ms down.
    const ATTACK: f32 = 0.0224;
    const RELEASE: f32 = 0.001_511;
    /// Gain changes over about 5 ms.
    const GLIDE: f32 = 0.004_53;

    fn new() -> Self {
        Self {
            low: [[0.0; 4]; 2],
            level: 0.0,
            gain: 1.0,
        }
    }

    /// Filters one stereo frame.
    fn process(&mut self, frame: [i16; 2]) -> [i32; 2] {
        let x = frame.map(f32::from);
        let peak = x[0].abs().max(x[1].abs());
        let rate = if peak > self.level {
            Self::ATTACK
        } else {
            Self::RELEASE
        };
        self.level += (peak - self.level) * rate;
        let target = (self.level / Self::THRESHOLD).clamp(Self::FLOOR, 1.0);
        self.gain += (target - self.gain) * Self::GLIDE;
        let mut out = [0i32; 2];
        for side in 0..2 {
            let [b0, b1, b2, a1, a2] = Self::SPLIT;
            let [x1, x2, y1, y2] = self.low[side];
            let low = b0 * x[side] + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
            self.low[side] = [x[side], x1, low, y1];
            let high = x[side] - low;
            out[side] = (x[side] - high * (1.0 - self.gain)).round() as i32;
        }
        out
    }
}

/// Lowers the whole mix for a moment when it goes over full scale,
/// instead of clipping: the gain drops at once to what the loudest
/// sample needs and comes back over about 100 ms. Below full scale the
/// mix passes unchanged.
#[derive(Debug, Clone)]
struct Limiter {
    gain: f32,
}

impl Limiter {
    const LIMIT: f32 = i16::MAX as f32;
    /// `1 − e^(−1/(0.1 s · 44100))`.
    const RELEASE: f32 = 0.000_227;

    fn apply(&mut self, acc: &[i32], out: &mut [i16]) {
        let to_i16 = |s: i32| s.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        for (a, o) in acc.chunks_exact(2).zip(out.chunks_exact_mut(2)) {
            let peak = a[0].unsigned_abs().max(a[1].unsigned_abs()) as f32;
            if self.gain < 1.0 {
                self.gain += (1.0 - self.gain) * Self::RELEASE;
                if self.gain > 0.999 {
                    self.gain = 1.0;
                }
            }
            if peak * self.gain > Self::LIMIT {
                self.gain = Self::LIMIT / peak;
            }
            for (o, &a) in o.iter_mut().zip(a) {
                *o = if self.gain < 1.0 {
                    to_i16((a as f32 * self.gain).round() as i32)
                } else {
                    to_i16(a)
                };
            }
        }
        if out.len() % 2 == 1 {
            out[out.len() - 1] = to_i16(acc[acc.len() - 1]);
        }
    }
}

#[derive(Debug)]
struct Voice {
    source: Source,
    /// Frames played (for a stream: made).
    frame: usize,
    volume: u16,
    /// Gain being applied (it slides towards volume × master).
    gain: i32,
    paused: bool,
    /// Fading out: frames left, of how many.
    fade: Option<(usize, usize)>,
    /// Hiss reduction, while [`Mixer::set_clean`] is on.
    dehiss: Option<Dehiss>,
}

impl Voice {
    fn new(source: Source, volume: u16, master: i32) -> Self {
        Self {
            source,
            frame: 0,
            volume,
            gain: i32::from(volume) * master,
            paused: false,
            fade: None,
            dehiss: None,
        }
    }

    /// Fades out over at most [`RAMP_FRAMES`], to be dropped after.
    fn release(mut self) -> Option<Self> {
        if self.paused {
            return None;
        }
        let left = self
            .fade
            .map_or(RAMP_FRAMES, |(left, _)| left.min(RAMP_FRAMES));
        self.fade = Some((left, RAMP_FRAMES.max(left)));
        Some(self)
    }

    /// Slides the gain one frame towards `target` and applies the fade:
    /// the gain for the next frame, or `None` once the fade is over.
    fn next_gain(&mut self, target: i32) -> Option<i32> {
        let step = UNIT_GAIN / RAMP_FRAMES as i32;
        if self.gain != target {
            self.gain = if self.gain < target {
                (self.gain + step).min(target)
            } else {
                (self.gain - step).max(target)
            };
        }
        match &mut self.fade {
            Some((0, _)) => None,
            Some((left, total)) => {
                *left -= 1;
                Some((i64::from(self.gain) * (*left + 1) as i64 / *total as i64) as i32)
            }
            None => Some(self.gain),
        }
    }

    fn fade_over(&self) -> bool {
        self.fade.is_some_and(|(left, _)| left == 0)
    }

    /// Adds the next frames to `acc`, at half volume when `ducked`.
    /// Returns `false` once over.
    fn render(&mut self, acc: &mut [i32], master: i32, clean: bool, ducked: bool) -> bool {
        if self.paused {
            return true;
        }
        let target = i32::from(self.volume) * master / if ducked { 2 } else { 1 };
        let clip = match &mut self.source {
            Source::Clip(clip) => Arc::clone(clip),
            Source::Stream {
                stream,
                buffer,
                ended,
            } => {
                let mut block = std::mem::take(buffer);
                block.clear();
                block.resize(acc.len() & !1, 0);
                if !*ended {
                    *ended = !stream.fill(&mut block);
                }
                let ended = *ended;
                self.dehiss = None;
                let alive = self.render_block(acc, &block, target);
                if let Source::Stream { buffer, .. } = &mut self.source {
                    *buffer = block;
                }
                return alive && !ended && !self.fade_over();
            }
        };
        let frames = clip.frames();
        if clean && clip.lossy {
            self.dehiss.get_or_insert_with(Dehiss::new);
        } else {
            self.dehiss = None;
        }
        let mut i = 0;
        while i + 1 < acc.len() {
            let Some(gain) = self.next_gain(target) else {
                return false;
            };
            if self.frame >= frames {
                match clip.loop_start {
                    Some(start) if frames > 0 => self.frame = start,
                    _ => return false,
                }
            }
            let s = self.frame * 2;
            let sample = [clip.samples[s], clip.samples[s + 1]];
            let [l, r] = match &mut self.dehiss {
                Some(dehiss) => dehiss.process(sample),
                None => sample.map(i32::from),
            };
            acc[i] += (l * gain) >> 16;
            acc[i + 1] += (r * gain) >> 16;
            self.frame += 1;
            i += 2;
        }
        let ended = self.frame >= frames && !clip.is_looping();
        !(ended || self.fade_over())
    }

    /// Adds a stream's block to `acc`. Returns `false` if a fade ended.
    fn render_block(&mut self, acc: &mut [i32], block: &[i16], target: i32) -> bool {
        for (pair, sample) in acc.chunks_exact_mut(2).zip(block.chunks_exact(2)) {
            let Some(gain) = self.next_gain(target) else {
                return false;
            };
            pair[0] += (i32::from(sample[0]) * gain) >> 16;
            pair[1] += (i32::from(sample[1]) * gain) >> 16;
            self.frame += 1;
        }
        true
    }
}

#[derive(Debug)]
struct State {
    channels: Vec<Option<Voice>>,
    /// Voices stopped or replaced, fading out.
    tails: Vec<Voice>,
    master: u16,
    clean: bool,
    limiter: Limiter,
    ducking: Option<Ducking>,
    /// Frames the other channels stay lowered.
    duck_left: usize,
}

impl State {
    fn release(&mut self, voice: Option<Voice>) {
        if let Some(voice) = voice.and_then(Voice::release) {
            if self.tails.len() >= MAX_TAILS {
                self.tails.remove(0);
            }
            self.tails.push(voice);
        }
    }
}

/// Shared handle to the mixer.
#[derive(Debug, Clone)]
pub struct Mixer {
    state: Arc<Mutex<State>>,
}

impl Mixer {
    /// A mixer with `channels` independent channels.
    pub fn new(channels: usize) -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                channels: (0..channels).map(|_| None).collect(),
                tails: Vec::new(),
                master: FULL_VOLUME,
                clean: false,
                limiter: Limiter { gain: 1.0 },
                ducking: None,
                duck_left: 0,
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // A panic while holding the lock only loses audio state; keep going.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Starts `clip` on `channel`, replacing whatever was playing there
    /// (which fades out quickly).
    pub fn play(&self, channel: usize, clip: Arc<Clip>, volume: u16) {
        self.start(channel, Source::Clip(clip), volume);
    }

    /// Starts `stream` on `channel`, like [`Mixer::play`].
    pub fn play_stream(&self, channel: usize, stream: Box<dyn Stream>, volume: u16) {
        self.start(
            channel,
            Source::Stream {
                stream,
                buffer: Vec::new(),
                ended: false,
            },
            volume,
        );
    }

    fn start(&self, channel: usize, source: Source, volume: u16) {
        let mut state = self.lock();
        let master = i32::from(state.master);
        if channel >= state.channels.len() {
            return;
        }
        let old = state.channels[channel].replace(Voice::new(source, volume, master));
        state.release(old);
    }

    /// Stops a channel (what it played fades out quickly).
    pub fn stop(&self, channel: usize) {
        let mut state = self.lock();
        let old = state.channels.get_mut(channel).and_then(Option::take);
        state.release(old);
    }

    pub fn stop_all(&self) {
        let mut state = self.lock();
        let old: Vec<Voice> = state.channels.iter_mut().filter_map(Option::take).collect();
        for voice in old {
            state.release(Some(voice));
        }
    }

    pub fn is_playing(&self, channel: usize) -> bool {
        self.lock()
            .channels
            .get(channel)
            .is_some_and(Option::is_some)
    }

    /// Volume of one channel (0..=[`FULL_VOLUME`]).
    pub fn set_volume(&self, channel: usize, volume: u16) {
        if let Some(Some(voice)) = self.lock().channels.get_mut(channel) {
            voice.volume = volume;
        }
    }

    /// Lowers a channel to silence over `frames` stereo frames, then
    /// stops it (at once for 0).
    pub fn fade_out(&self, channel: usize, frames: usize) {
        if frames == 0 {
            return self.stop(channel);
        }
        if let Some(Some(voice)) = self.lock().channels.get_mut(channel) {
            let left = voice.fade.map_or(frames, |(left, _)| left.min(frames));
            voice.fade = Some((left, frames.max(left)));
        }
    }

    /// Holds a channel where it is (`true`) or lets it go on.
    pub fn set_paused(&self, channel: usize, paused: bool) {
        if let Some(Some(voice)) = self.lock().channels.get_mut(channel) {
            voice.paused = paused;
        }
    }

    /// Stereo frames of its clip a channel has played, while it plays.
    pub fn position(&self, channel: usize) -> Option<usize> {
        self.lock()
            .channels
            .get(channel)
            .and_then(|slot| slot.as_ref().map(|voice| voice.frame))
    }

    /// Loudest sample, as a magnitude, in the next `frames` stereo frames
    /// a channel will play (before its volume), while it plays a clip.
    pub fn peak(&self, channel: usize, frames: usize) -> Option<u16> {
        let state = self.lock();
        let voice = state.channels.get(channel)?.as_ref()?;
        let Source::Clip(clip) = &voice.source else {
            return None;
        };
        let start = (voice.frame * 2).min(clip.samples.len());
        let end = (start + frames * 2).min(clip.samples.len());
        Some(
            clip.samples[start..end]
                .iter()
                .map(|s| s.unsigned_abs())
                .max()
                .unwrap_or(0),
        )
    }

    /// Volume applied to everything (0..=[`FULL_VOLUME`]).
    pub fn set_master_volume(&self, volume: u16) {
        self.lock().master = volume;
    }

    /// Hiss reduction for lossy clips (see [`Dehiss`]); off by default.
    pub fn set_clean(&self, clean: bool) {
        self.lock().clean = clean;
    }

    /// Lowers the other channels while `ducking.channel` plays (see
    /// [`Ducking`]); `None` turns it off.
    pub fn set_ducking(&self, ducking: Option<Ducking>) {
        let mut state = self.lock();
        state.ducking = ducking;
        state.duck_left = 0;
    }

    /// Fills `out` (interleaved stereo) with the next samples.
    pub fn mix(&self, out: &mut [i16]) {
        let mut state = self.lock();
        let State {
            channels,
            tails,
            master,
            clean,
            limiter,
            ducking,
            duck_left,
        } = &mut *state;
        let (master, clean) = (i32::from(*master), *clean);
        // The hold counts from the end of the last block the voice played
        // in.
        let speaking = ducking.is_some_and(|ducking| {
            channels
                .get(ducking.channel)
                .and_then(Option::as_ref)
                .is_some_and(|voice| !voice.paused)
        });
        let ducker = ducking
            .filter(|_| speaking || *duck_left > 0)
            .map(|ducking| ducking.channel);
        *duck_left = match ducking {
            Some(ducking) if speaking => ducking.hold,
            _ => duck_left.saturating_sub(out.len() / 2),
        };
        let mut acc = vec![0i32; out.len()];
        for (i, slot) in channels.iter_mut().enumerate() {
            let ducked = ducker.is_some_and(|channel| channel != i);
            if let Some(voice) = slot
                && !voice.render(&mut acc, master, clean, ducked)
            {
                *slot = None;
            }
        }
        tails.retain_mut(|voice| voice.render(&mut acc, master, clean, false));
        limiter.apply(&acc, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn left(out: &[i16]) -> Vec<i16> {
        out.iter().step_by(2).copied().collect()
    }

    #[test]
    fn an_intro_plays_once() {
        let intro = Clip::stereo(vec![1, 1, 2, 2]);
        let track = Clip::stereo(vec![3, 3, 4, 4, 5, 5]);
        let whole = track.clone().looping_from(1).after(&intro);
        assert_eq!(whole.samples, [1, 1, 2, 2, 3, 3, 4, 4, 5, 5]);
        assert_eq!(whole.loop_start, Some(3));
        assert_eq!(track.after(&intro).loop_start, None);
    }

    #[test]
    fn mixes_and_ends_one_shot_clips() {
        let mixer = Mixer::new(2);
        mixer.play(0, Arc::new(Clip::mono(&[1000, 2000])), FULL_VOLUME);
        mixer.play(1, Arc::new(Clip::stereo(vec![10, 20])), FULL_VOLUME / 2);
        let mut out = [0i16; 6];
        mixer.mix(&mut out);
        assert_eq!(out, [1005, 1010, 2000, 2000, 0, 0]);
        assert!(!mixer.is_playing(0));
        assert!(!mixer.is_playing(1));
    }

    #[test]
    fn loops_from_the_loop_point() {
        let mixer = Mixer::new(1);
        let clip = Clip::mono(&[1, 2, 3]).looping_from(1);
        mixer.play(0, Arc::new(clip), FULL_VOLUME);
        let mut out = [0i16; 12];
        mixer.mix(&mut out);
        assert_eq!(left(&out), [1, 2, 3, 2, 3, 2]);
        assert!(mixer.is_playing(0));
        mixer.stop(0);
        assert!(!mixer.is_playing(0));
    }

    #[test]
    fn ducks_the_other_channels_while_the_voice_plays_and_after() {
        let mixer = Mixer::new(2);
        let level = |mixer: &Mixer, frames: usize| {
            let mut out = vec![0i16; frames * 2];
            mixer.mix(&mut out);
            out[out.len() - 2]
        };
        let music = Clip::mono(&[10_000; 64]).looping_from(0);
        mixer.play(0, Arc::new(music), FULL_VOLUME);
        mixer.set_ducking(Some(Ducking {
            channel: 1,
            hold: 1000,
        }));
        assert_eq!(level(&mixer, 500), 10_000);
        // A silent voice of 1000 frames: the music slides down to half.
        mixer.play(1, Arc::new(Clip::mono(&[0; 1000])), FULL_VOLUME);
        assert_eq!(level(&mixer, 500), 5_000);
        assert_eq!(level(&mixer, 500), 5_000);
        assert!(!mixer.is_playing(1));
        // Held for 1000 frames after the voice, then back up.
        assert_eq!(level(&mixer, 500), 5_000);
        assert_eq!(level(&mixer, 500), 5_000);
        assert_eq!(level(&mixer, 500), 10_000);
        // Turned off, nothing is lowered.
        mixer.play(1, Arc::new(Clip::mono(&[0; 1000])), FULL_VOLUME);
        mixer.set_ducking(None);
        assert_eq!(level(&mixer, 500), 10_000);
    }

    #[test]
    fn peak_looks_ahead_of_the_position() {
        let mixer = Mixer::new(2);
        assert_eq!(mixer.peak(0, 4), None);
        mixer.play(0, Arc::new(Clip::mono(&[9000, -300, 20, -7000])), 10);
        let mut out = [0i16; 2];
        mixer.mix(&mut out);
        assert_eq!(mixer.peak(0, 2), Some(300));
        assert_eq!(mixer.peak(0, 10), Some(7000));
    }

    #[test]
    fn paused_channels_hold_their_place() {
        let mixer = Mixer::new(1);
        mixer.play(0, Arc::new(Clip::mono(&[1, 2, 3, 4])), FULL_VOLUME);
        let mut out = [0i16; 2];
        mixer.mix(&mut out);
        assert_eq!(mixer.position(0), Some(1));
        mixer.set_paused(0, true);
        mixer.mix(&mut out);
        assert_eq!(out, [0, 0]);
        assert_eq!(mixer.position(0), Some(1));
        mixer.set_paused(0, false);
        mixer.mix(&mut out);
        assert_eq!(out, [2, 2]);
        assert_eq!(mixer.position(0), Some(2));
        mixer.stop(0);
        assert_eq!(mixer.position(0), None);
    }

    #[test]
    fn fades_out_and_stops() {
        let mixer = Mixer::new(1);
        let clip = Clip::mono(&[1000]).looping_from(0);
        mixer.play(0, Arc::new(clip), FULL_VOLUME);
        mixer.fade_out(0, 4);
        let mut out = [0i16; 10];
        mixer.mix(&mut out);
        assert_eq!(left(&out), [1000, 750, 500, 250, 0]);
        assert!(!mixer.is_playing(0));
        // A fade of nothing frees the channel at once.
        mixer.play(0, Arc::new(Clip::mono(&[1, 2])), FULL_VOLUME);
        mixer.fade_out(0, 0);
        assert!(!mixer.is_playing(0));
    }

    #[test]
    fn stopping_fades_out_instead_of_cutting() {
        let mixer = Mixer::new(1);
        let clip = Arc::new(Clip::mono(&[10_000]).looping_from(0));
        mixer.play(0, clip.clone(), FULL_VOLUME);
        mixer.stop(0);
        assert!(!mixer.is_playing(0));
        let mut out = vec![0i16; (RAMP_FRAMES + 10) * 2];
        mixer.mix(&mut out);
        let l = left(&out);
        assert_eq!(l[0], 10_000);
        assert!(l.windows(2).all(|w| w[1] <= w[0]), "decreasing");
        assert!(l[RAMP_FRAMES / 2] > 4000 && l[RAMP_FRAMES / 2] < 6000);
        assert!(l[RAMP_FRAMES..].iter().all(|&s| s == 0));
        // Replacing a clip fades the old one under the new one.
        mixer.play(0, clip.clone(), FULL_VOLUME / 2);
        mixer.mix(&mut out);
        mixer.play(0, Arc::new(Clip::mono(&[0]).looping_from(0)), FULL_VOLUME);
        mixer.mix(&mut out);
        let l = left(&out);
        assert_eq!(l[0], 5000);
        assert!(l[RAMP_FRAMES..].iter().all(|&s| s == 0));
        assert!(mixer.is_playing(0));
    }

    #[test]
    fn volume_changes_slide() {
        let mixer = Mixer::new(1);
        mixer.play(
            0,
            Arc::new(Clip::mono(&[8000]).looping_from(0)),
            FULL_VOLUME,
        );
        mixer.set_volume(0, 0);
        let mut out = vec![0i16; (RAMP_FRAMES + 10) * 2];
        mixer.mix(&mut out);
        let l = left(&out);
        assert!(l[0] > 7900);
        assert!(l.windows(2).all(|w| w[1] <= w[0]));
        assert!(l[RAMP_FRAMES + 1..].iter().all(|&s| s == 0));
        assert!(mixer.is_playing(0));
        mixer.set_master_volume(FULL_VOLUME / 2);
        mixer.set_volume(0, FULL_VOLUME);
        mixer.mix(&mut out);
        let l = left(&out);
        assert!(l[0] < 100);
        assert_eq!(l[RAMP_FRAMES + 5], 4000);
    }

    #[test]
    fn limits_instead_of_clipping() {
        let mixer = Mixer::new(2);
        for ch in 0..2 {
            mixer.play(ch, Arc::new(Clip::mono(&[30_000])), FULL_VOLUME);
        }
        let mut out = [0i16; 2];
        mixer.mix(&mut out);
        assert_eq!(out, [i16::MAX, i16::MAX]);
        // A loud moment: the gain drops and comes back up.
        let wave: Vec<i16> = (0..44_100)
            .map(|i| if i < 100 { 30_000 } else { 10_000 } * if i % 2 == 0 { 1 } else { -1 })
            .collect();
        let wave = Arc::new(Clip::mono(&wave));
        mixer.play(0, wave.clone(), FULL_VOLUME);
        mixer.play(1, wave, FULL_VOLUME);
        let mut out = vec![0i16; 88_200];
        mixer.mix(&mut out);
        let l = left(&out);
        assert!(l[..100].iter().all(|s| s.unsigned_abs() >= 32_000));
        // Right after, the quieter part is still lower...
        assert!(l[100].unsigned_abs() < 12_000);
        assert!(l[100].unsigned_abs() > 10_000);
        // ...and it is back to unchanged after a while.
        assert_eq!(l[40_000].unsigned_abs(), 20_000);
        mixer.set_master_volume(0);
        mixer.play(0, Arc::new(Clip::mono(&[30_000])), FULL_VOLUME);
        let mut out = [0i16; 2];
        mixer.mix(&mut out);
        assert_eq!(out, [0, 0]);
    }

    /// Counts up on both sides, until `last`.
    struct Ramp {
        next: i16,
        last: i16,
    }

    impl Stream for Ramp {
        fn fill(&mut self, out: &mut [i16]) -> bool {
            for pair in out.chunks_exact_mut(2) {
                if self.next > self.last {
                    return false;
                }
                pair.fill(self.next);
                self.next += 1;
            }
            self.next <= self.last
        }
    }

    #[test]
    fn plays_streams_like_clips() {
        let mixer = Mixer::new(2);
        mixer.play_stream(0, Box::new(Ramp { next: 1, last: 5 }), FULL_VOLUME);
        mixer.play(1, Arc::new(Clip::mono(&[100, 100])), FULL_VOLUME);
        let mut out = [0i16; 6];
        mixer.mix(&mut out);
        assert_eq!(left(&out), [101, 102, 3]);
        assert_eq!(mixer.position(0), Some(3));
        assert_eq!(mixer.peak(0, 4), None);
        mixer.set_paused(0, true);
        mixer.mix(&mut out);
        assert_eq!(left(&out), [0, 0, 0]);
        mixer.set_paused(0, false);
        mixer.mix(&mut out);
        assert_eq!(left(&out), [4, 5, 0]);
        assert!(!mixer.is_playing(0));
        // Fades apply to streams too.
        let ramp = Ramp {
            next: 1000,
            last: 2000,
        };
        mixer.play_stream(0, Box::new(ramp), FULL_VOLUME);
        mixer.fade_out(0, 2);
        mixer.mix(&mut out);
        assert_eq!(left(&out), [1000, 500, 0]);
        assert!(!mixer.is_playing(0));
    }

    /// Amplitude of the part of `samples` above about 8 kHz.
    fn high_band(samples: &[i16]) -> f64 {
        let d: Vec<f64> = samples
            .windows(3)
            .map(|w| (f64::from(w[0]) - 2.0 * f64::from(w[1]) + f64::from(w[2])) / 4.0)
            .collect();
        (d.iter().map(|x| x * x).sum::<f64>() / d.len() as f64).sqrt()
    }

    /// A 300 Hz tone with a little noise at the Nyquist frequency.
    fn tone(amplitude: f64, noise: f64) -> Vec<i16> {
        (0..44_100)
            .map(|i| {
                let t = f64::from(i) / 44_100.0;
                let hiss = if i % 2 == 0 { noise } else { -noise };
                (amplitude * (2.0 * std::f64::consts::PI * 300.0 * t).sin() + hiss).round() as i16
            })
            .collect()
    }

    fn play_clean(clip: Clip, clean: bool) -> Vec<i16> {
        let mixer = Mixer::new(1);
        mixer.set_clean(clean);
        mixer.play(0, Arc::new(clip), FULL_VOLUME);
        let mut out = vec![0i16; 88_200];
        mixer.mix(&mut out);
        left(&out)
    }

    #[test]
    fn cleaning_lowers_hiss_in_quiet_passages_only() {
        // Quiet: the hiss is lowered.
        let quiet = tone(150.0, 20.0);
        let before = high_band(&play_clean(Clip::mono(&quiet).lossy(), false)[4410..]);
        let after = high_band(&play_clean(Clip::mono(&quiet).lossy(), true)[4410..]);
        assert!(after < before * 0.45, "{before} -> {after}");
        // Loud: unchanged (but for rounding).
        let loud = tone(12_000.0, 200.0);
        let plain = play_clean(Clip::mono(&loud).lossy(), false);
        let cleaned = play_clean(Clip::mono(&loud).lossy(), true);
        let diff = plain[4410..]
            .iter()
            .zip(&cleaned[4410..])
            .map(|(a, b)| (a - b).unsigned_abs())
            .max()
            .unwrap();
        assert!(diff <= 1, "{diff}");
        // Clips that are not lossy are never touched.
        assert_eq!(
            play_clean(Clip::mono(&quiet), true),
            play_clean(Clip::mono(&quiet), false)
        );
    }
}
