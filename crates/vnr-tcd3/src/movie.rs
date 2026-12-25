//! The opening movie, `TITLE.DAT` (`Title_LogoAndMovie`, `0x433b60`;
//! `Movie_Play`, `0x42b3c0`): an MPEG-1 program stream, 640 × 480 video
//! and Layer II sound, played by [`vnr_core::mpeg`].
//!
//! The original plays it once, the first time the game starts (setting 0
//! marks it seen), at the music volume, and stretches it over the
//! 800 × 600 screen; a click ends it. VNRevival plays it from the scene
//! list of the extras, as Pure Mail's.

pub use vnr_core::mpeg::Movie;

/// The movie's file, next to the executable.
pub const FILE: &str = "TITLE.DAT";
