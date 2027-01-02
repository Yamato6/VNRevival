//! The running game: [`Flow`] driven in real time, with its scenes, music,
//! voices, sound effects and movies.
//!
//! The flow asks for one thing at a time ([`Request`]); the session shows
//! or plays it and answers with the milliseconds it took. The game's own
//! screens (logo, title, continue, game over, staff roll) are `Game_Run`'s
//! (`Screen_Open`, `Screen_RunMenu`, `Game_StaffRoll`); started on
//! VNRevival's menu the game skips the logo and the title.
//!
//! VNRevival's own: saves (the state a stage began with, [`Resume`]),
//! the extras ([`extras`]: staff pictures, music, endings and movies seen,
//! kept in [`Store`]) and translations (`data.po`, `m-unity.po`).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use overflow_mainsystem::stages::{Command, Scene};
use overflow_mainsystem::unity_text::Translation;
use overflow_mainsystem::{GameModule, Quiz};
use serde::de::IgnoredAny;
use vnr_core::mods::{self, ModEntry};
use vnr_core::ui::Surface;
use vnr_core::{
    BackendError, Canvas, Clip, Color, FPS, Font, FontChoice, FontFamily, Frame, GalleryEntry,
    GameOption, InputEvent, Key, Language, Mixer, MouseButton, ReplayScene, SaveData, Session,
    SessionEvent, Settings as PlayerSettings, Sprite, Start, Track,
};
use vnr_mainsystem::assets::{Assets, Picture};
use vnr_mainsystem::game::{MOUTH_LEVEL, MOUTH_WINDOW};
use vnr_mainsystem::manpu::Anim;
use vnr_mainsystem::message::Pen;
use vnr_mainsystem::movie::Movie;
use vnr_mainsystem::stage::{HEIGHT, WIDTH};
use vnr_mainsystem::wipe::{Kind as WipeKind, Wipe};

use crate::extras::{self, ENDINGS, Replay, STAFF_PICTURES, TRACKS};
use crate::flow::{Flow, HURRY_MS, Reply, Request, Resume, SceneRef};
use crate::quiz::MsvcRand;
use crate::store::{self, Store};
use crate::{MODULE, MOVIES, PACKS};

mod hud;
mod look;
mod screens;

use hud::{Hud, Pictures, QuizKey, QuizScreen};
#[cfg(test)]
use look::TEXT_LINES;
use look::{BREAK, Layout, Look};
use screens::{Answer, Kind as MenuKind, Menu, MenuKey, QuitDialog};

/// `Sound_PlaySe` channel 0 (the right answer's SE 001).
pub const CHANNEL_SE0: usize = 0;
/// `Sound_PlaySe` channel 1 (a scene line's sound).
pub const CHANNEL_SE1: usize = 1;
pub const CHANNEL_MUSIC: usize = 2;
pub const CHANNEL_VOICE: usize = 3;
pub const CHANNEL_MOVIE: usize = 4;
const CHANNELS: usize = 5;

/// `Game_Logo`: `LOGO.CGD` for 3 s or until a click.
const LOGO: &str = "GRAPHIC/Logo.CGD";
const LOGO_MS: u64 = 3000;
const GAME_OVER: &str = "GRAPHIC/gameover.CGD";
/// `Screen_Open` state 4: BGM `gameover`, once.
const GAME_OVER_MUSIC: &str = "gameover";
/// A screen comes in from black over 500 ms (`FUN_100011e0`; the continue
/// screen fades in over what was shown) and goes out to black over 500 ms
/// with the music (`FUN_10001410`).
const SCREEN_FADE_MS: u32 = 500;
/// `Game_StaffRoll`: BGM `ending_short` once; each picture fades in over
/// the last in 1 s (`StaffRoll_ShowPicture`) and stays 5.5 s, `Fin<k>a`
/// 2 s; only `ED14` can be clicked away; then `KRO` (black).
const STAFF_MUSIC: &str = "ending_short";
const STAFF_DIR: &str = "GRAPHIC/EVT";
const STAFF_FADE_MS: u32 = 1000;
const STAFF_MS: u64 = 0x157c;
const STAFF_SHORT_MS: u64 = 2000;
const STAFF_BLACK: &str = "KRO";
/// A movie's thumbnail in the scene list: its picture this far in.
const MOVIE_THUMBNAIL_MS: u64 = 2000;
const TRANSLATION_OPTION: &str = "translation";

/// The scene's frame, `QUIZ/WAKU3.CHR` at (30, 400) (`FUN_10001f90`).
const FRAME: &str = "GRAPHIC/QUIZ/WAKU3.CHR";
const FRAME_AT: (i32, i32) = (0x1e, 400);

/// Each scene comes in through a mask (`FUN_100033c0`): `ALPMASK/0014`
/// when the last transition was a scene's too, else `0030`, over 1 s.
const SCENE_MASK: &str = "GRAPHIC/ALPMASK/0014.ALP";
const FIRST_SCENE_MASK: &str = "GRAPHIC/ALPMASK/0030.ALP";
const SCENE_WIPE_MS: u32 = 1000;
/// `Wipe_AlphaFade`'s edge sharpness as `func_Fade` sets it.
const MASK_SHARPNESS: u32 = 2;

/// `Scene_LipSync`: the mouth moves once more than 0x7c ms have passed.
const MOUTH_MS: u64 = 0x7d;
/// Mouth frames of a `CHR` part.
const MOUTH_FRAMES: u32 = 3;

/// Before a movie or a waited voice (`Stage_Run` codes 5 and 7) the music
/// starts a 500 ms fade and is stopped once the boss movie layer, if any,
/// has faded to black (`Stage_FadeMovieLayer`, 500 ms): at once without
/// one.
const MUSIC_FADE_MS: u64 = 500;
const LAYER_FADE_MS: u32 = 500;

/// `Stage_TimeOver`: `timeover.CHR` moved by (0x55, 0xfb) from its own
/// place, in front of everything (z 0); the music fades over 1000 ms and
/// the sign stays one second.
const TIME_OVER: &str = "GRAPHIC/timeover.CHR";
const TIME_OVER_AT: (i32, i32) = (0x55, 0xfb);
const TIME_OVER_MS: u64 = 1000;
/// Out of lives: the music fades over 1000 ms.
const LOST_MUSIC_FADE_MS: u64 = 1000;
/// `Stage_TimeOver` after the time-over scene: the music fades 500 ms.
const TIME_OVER_MUSIC_FADE_MS: u64 = 500;

/// The enemy's `MANP` sequences (`Stage_Run` code 4): 0 comes in, 1 idle,
/// 2 the player is hit, 3 the enemy is hit, 4 beaten.
const SEQ_APPEAR: i32 = 0;
const SEQ_IDLE: i32 = 1;
const SEQ_PLAYER_HIT: i32 = 2;
const SEQ_ENEMY_HIT: i32 = 3;
const SEQ_BEATEN: i32 = 4;
/// A battle's voices (FORMATS "Stage tables", word 6).
const VOICE_APPEARS: usize = 0;
const VOICE_QUESTION: usize = 1;
const VOICE_HURRY: usize = 2;
const VOICE_HIT: usize = 3;
const VOICE_PLAYER_HIT: usize = 4;
const VOICE_OUT_OF_LIVES: usize = 5;
const VOICE_DEFEATED: usize = 6;
/// `kagezako` (shadow 0) is only placed in stages 1 and 3.
const MINION_SHADOW_STAGES: [usize; 2] = [1, 3];

fn ms_of(frames: u64) -> u64 {
    frames * 1000 / u64::from(FPS)
}

fn samples_of(ms: u64) -> usize {
    (ms * u64::from(vnr_core::audio::SAMPLE_RATE) / 1000) as usize
}

/// A scene line on the screen.
struct Shown {
    /// Speaker and text, as `Scene_ShowLine` writes them.
    parts: Vec<String>,
    /// Laid out with the player's text settings.
    layout: Layout,
    lip_sync: bool,
}

/// What the session is doing for the flow's request.
enum Doing {
    /// Waiting this long (or until a click when `click`).
    Wait {
        ms: u64,
        click: bool,
    },
    /// A scene's wipe.
    SceneWipe,
    /// A line's voice plays (stopped after `cut` ms if given).
    Voice {
        cut: Option<u64>,
    },
    /// The boss movie layer fades (`ms`), then the movie plays.
    MovieFade {
        name: String,
        ms: u64,
    },
    Movie,
    /// The boss movie layer fades (`ms`), then the voice plays and is
    /// waited for.
    VoiceFade {
        name: String,
        ms: u64,
    },
    WaitedVoice,
    /// A question (`Quiz_Run`): it ends on a pick or after `limit` ms (the
    /// question's or the stage's clock); the enemy's "hurry" voice plays at
    /// `hurry_at`.
    Ask {
        limit: u64,
        hurry_at: u64,
        hurry: Option<String>,
    },
    /// The boss movie plays, stopped after `cut` ms (the stage clock).
    BossMovie {
        cut: u64,
    },
    /// The steps in `Game::acts`, one after another.
    Acts,
    /// The title or the continue screen (`Screen_RunMenu`).
    Menu,
    /// A scene of the extras is to begin (once the mixer is there).
    Replay(Replay),
    /// The flow has quit.
    Over,
}

/// How a picture of the game's own comes in.
#[derive(Debug, Clone, Copy)]
enum Fade {
    /// From black (`FUN_100011e0`).
    FromBlack(u32),
    /// Over what was shown (`StaffRoll_ShowPicture`).
    Cross(u32),
}

/// One step of a battle's or a stage end's script (`Stage_Run` code 4,
/// `Stage_TimeOver`, `Game_Run`).
#[derive(Debug, Clone)]
enum Act {
    /// Until the wipe or fade is over.
    Wipe,
    /// Until the enemy changes to this sequence at a rest (message 8 of
    /// `GObj_Manpu.mod`, `FUN_1000b2c0`).
    Change(i32),
    /// A sound effect on a channel.
    Se(usize, u32),
    Voice(String),
    /// Until the voice ends; then it stops (`FUN_10007000`).
    WaitVoice,
    Stop(usize),
    FadeMusic(u64),
    /// The screen fades to black (`Stage_FadeMovieLayer`).
    FadeScreen,
    Sleep(u64),
    /// The ○ or × goes (`FUN_10002e70`).
    HideMark,
    /// `Stage_End`: the music stops and the stage's pictures go.
    EndStage,
    /// A full-screen picture of the game's own comes in; waited for as
    /// `Wipe`.
    Show(String, Fade),
    /// Until this long has passed or a click.
    SleepOrClick(u64),
}

/// `FUN_10001410`: the music fades over 500 ms while the screen fades to
/// black, then stops.
fn close_screen() -> Vec<Act> {
    vec![
        Act::FadeMusic(u64::from(SCREEN_FADE_MS)),
        Act::FadeScreen,
        Act::Stop(CHANNEL_MUSIC),
    ]
}

/// The game.
pub struct Game {
    title: String,
    root: PathBuf,
    assets: Assets,
    flow: Flow,
    /// The last request and the frame it began.
    request: Request,
    since: u64,
    doing: Doing,
    start: Start,
    /// `DATA.INI`.
    quiz: Quiz,
    player: PlayerSettings,
    look: Look,
    /// The text is left for [`Session::draw_overlay`], kept by `pen`.
    overlay: bool,
    pen: Pen,
    fonts: Font,
    /// ＭＳ ゴシック for the question (font 0 of `Game_Construct`) when the
    /// original font is chosen; else `fonts`.
    mono: Option<Font>,
    mixer: Option<Mixer>,
    frame: u64,
    event: Option<SessionEvent>,
    skipping: bool,
    clicked: bool,

    /// The stage's background (`Stage + 0x9c`); a scene's replaces it.
    background: Option<Picture>,
    /// A full-screen picture of the game's own (logo, game over).
    full: Option<Picture>,
    /// The scene's sprite (`Stage + 0x130`), shown while a scene is.
    sprite: Option<Picture>,
    frame_picture: Option<Picture>,
    scene_shown: bool,
    text: Option<Shown>,
    wipe: Option<Wipe>,
    /// Drawn screen, the wipe's old picture.
    shown_canvas: Canvas,
    movie: Option<Movie>,
    /// `Scene_LipSync`: its own `rand`, the frame it keeps across lines
    /// (`DAT_1001cde0`) and when it last moved.
    lip_rand: MsvcRand,
    mouth: u32,
    mouth_shown: u32,
    mouth_moved: u64,
    /// The music playing, for a new stage's.
    music: Option<String>,
    /// A stage has begun since the start.
    played: bool,

    /// The HUD and the quiz's pictures.
    pictures: Pictures,
    /// The `TOPBAR` is up (`Stage + 0x99`: stages 1 to 4).
    hud_shown: bool,
    /// The question on the screen.
    asking: Option<QuizScreen>,
    /// The ○ (true) or × of the last answer, while it shows.
    mark: Option<bool>,
    /// The battle's enemy (`Stage + 0xdc`, z 1000) and its shadow with
    /// where it goes (`Stage + 0xe0`, z 1001), shown until a scene comes,
    /// the screen fades or the stage ends.
    enemy: Option<Anim>,
    shadow: Option<(Picture, i32, i32)>,
    /// The boss movie (`Stage + 0x134`, z 100) while it plays.
    boss_movie: Option<Movie>,
    /// `timeover.CHR` while it shows.
    time_over: Option<Picture>,
    /// What [`Doing::Acts`] has left to do, and when the current step
    /// began.
    acts: VecDeque<Act>,
    act_since: u64,
    /// The reply once the acts are done, if not the time they took.
    after: Option<Reply>,
    /// The title or continue screen, and the quit dialog over the title.
    menu: Option<Menu>,
    dialog: Option<QuitDialog>,
    /// The menus' keys and where the left button went up this frame.
    menu_keys: Vec<MenuKey>,
    release_at: Option<(i32, i32)>,
    /// Where the pointer is, a click and the quiz's keys this frame.
    pointer: (i32, i32),
    click_at: Option<(i32, i32)>,
    keys: Vec<QuizKey>,

    /// What is kept across games, and the options.
    store: Store,
    mods_dir: Option<PathBuf>,
    mods: Vec<ModEntry<IgnoredAny>>,
    /// The texts without a translation.
    original_module: GameModule,
    original_quiz: Quiz,
    /// The scene of the extras being replayed.
    replay: Option<Replay>,
}

fn no_font(e: String) -> String {
    format!("no font for the text: {e}")
}

/// ＭＳ ゴシック, the first face of the file ＭＳ Ｐゴシック is in, when the
/// original font is chosen.
fn mono_font(choice: FontChoice) -> Option<Font> {
    if choice != FontChoice::Original {
        return None;
    }
    let (path, _) = choice.find(FontFamily::Gothic)?;
    let msgothic = path
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("msgothic.ttc"));
    msgothic.then(|| Font::load(&path, 0).ok()).flatten()
}

impl Game {
    pub fn new(root: &Path, title: String) -> Result<Self, BackendError> {
        let mut assets = Assets::open_packs(root, &PACKS)?;
        let module = vnr_core::resolve_ci(root, MODULE).ok_or("module/M-UNITY.sdll is missing")?;
        let data = std::fs::read(&module).map_err(|e| format!("{}: {e}", module.display()))?;
        let module = GameModule::read(&data).map_err(|e| format!("M-UNITY.sdll: {e}"))?;
        let quiz = assets
            .read("QUIZ/DATA.INI")
            .ok_or("QUIZ/DATA.INI is missing")?;
        let quiz = Quiz::parse(&quiz).map_err(|e| format!("DATA.INI: {e}"))?;
        let questions = quiz.questions.len();
        if questions == 0 {
            return Err("DATA.INI has no questions".into());
        }
        let seed = seed();
        let player = PlayerSettings::default();
        let fonts = player.game_font.load(FontFamily::Gothic).map_err(no_font)?;
        let mono = mono_font(player.game_font);
        let pictures = Pictures::load(&mut assets);
        let mut shown_canvas = Canvas::new(WIDTH, HEIGHT);
        shown_canvas.clear(Color::BLACK);
        Ok(Self {
            title,
            root: root.to_path_buf(),
            assets,
            flow: Flow::new(module.clone(), questions, seed),
            request: Request::Logo,
            since: 0,
            doing: Doing::Over,
            start: Start::NewGame,
            original_quiz: quiz.clone(),
            quiz,
            player,
            look: Look::default(),
            overlay: false,
            pen: Pen::default(),
            fonts,
            mono,
            mixer: None,
            frame: 0,
            event: None,
            skipping: false,
            clicked: false,
            background: None,
            full: None,
            sprite: None,
            frame_picture: None,
            scene_shown: false,
            text: None,
            wipe: None,
            shown_canvas,
            movie: None,
            lip_rand: MsvcRand::new(seed),
            mouth: 0,
            mouth_shown: 0,
            mouth_moved: 0,
            music: None,
            played: false,
            pictures,
            hud_shown: false,
            asking: None,
            mark: None,
            enemy: None,
            shadow: None,
            boss_movie: None,
            time_over: None,
            acts: VecDeque::new(),
            act_since: 0,
            after: None,
            menu: None,
            dialog: None,
            menu_keys: Vec::new(),
            release_at: None,
            pointer: (0, 0),
            click_at: None,
            keys: Vec::new(),
            store: Store::default(),
            mods_dir: None,
            mods: Vec::new(),
            original_module: module,
            replay: None,
        })
    }

    /// Where VNRevival keeps this game's saves, record and options.
    pub fn set_saves_dir(&mut self, dir: Option<PathBuf>) {
        let Some(dir) = dir else { return };
        self.store = Store::open(dir);
        self.load_translation();
    }

    pub fn set_mods_dir(&mut self, dir: Option<PathBuf>) {
        self.mods = dir.as_deref().map(mods::list).unwrap_or_default();
        self.mods_dir = dir;
        self.load_translation();
    }

    fn load_translation(&mut self) {
        // Without a mod the texts are the original ones already.
        let Some(wanted) =
            (self.store.options.translation.clone()).filter(|_| self.mods_dir.is_some())
        else {
            return;
        };
        if let Err(e) = self.use_translation(Some(&wanted)) {
            eprintln!("could not use the translation: {e}");
        }
    }

    /// Uses the texts of a mod, or the original ones. What is on screen
    /// stays; an error changes nothing.
    fn use_translation(&mut self, id: Option<&str>) -> Result<(), String> {
        let mut module = self.original_module.clone();
        let mut quiz = self.original_quiz.clone();
        if let Some(id) = id {
            let dir = self.mods_dir.as_deref().ok_or("there is no mods folder")?;
            if !self.mods.iter().any(|m| m.id == id) {
                return Err(format!("there is no mod {id} in {}", dir.display()));
            }
            let (translation, mut issues) =
                Translation::load_dir(&mods::text_dir(&dir.join(id))).map_err(|e| e.to_string())?;
            let mut problems: Vec<String> = issues.drain(..).map(|i| i.to_string()).collect();
            let (_, quiz_issues) = translation.apply_quiz(&mut quiz);
            let (_, module_issues) = translation.apply_module(&mut module);
            problems.extend(
                (quiz_issues.iter().chain(&module_issues))
                    .chain(&translation.unknown_files())
                    .map(|i| i.to_string()),
            );
            mods::report(id, &problems);
        }
        self.quiz = quiz;
        self.flow.set_module(module);
        Ok(())
    }

    fn translation_option(&self, language: Language) -> GameOption {
        let (label, original) = match language {
            Language::English => ("Translation", "Original (Japanese)"),
            Language::Spanish => ("Traducción", "Original (japonés)"),
            Language::Japanese => ("翻訳", "オリジナル（日本語）"),
        };
        let mut choices = vec![(String::new(), original.to_string())];
        choices.extend(self.mods.iter().map(|m| (m.id.clone(), m.label())));
        let value = (self.store.options.translation.as_ref())
            .filter(|id| choices.iter().any(|(c, _)| c == *id))
            .cloned()
            .unwrap_or_default();
        let hint = self.mods_dir.as_ref().map(|d| {
            let folder = d.display();
            match language {
                Language::English => format!("Translations are installed in {folder}"),
                Language::Spanish => format!("Las traducciones se instalan en {folder}"),
                Language::Japanese => format!("翻訳は {folder} に入れます"),
            }
        });
        GameOption {
            id: TRANSLATION_OPTION.into(),
            label: label.into(),
            value,
            default: String::new(),
            max_chars: 0,
            hint,
            choices,
        }
    }

    /// The record of what was seen, for tests.
    pub fn record(&self) -> &store::Record {
        &self.store.record
    }

    /// A picture of `GRAPHIC/EVT` was shown.
    fn see_picture(&mut self, path: &str) {
        let Some(name) = (path.strip_prefix(STAFF_DIR))
            .and_then(|p| p.strip_prefix('/'))
            .and_then(|p| p.rsplit_once('.'))
            .map(|(name, _)| name.to_lowercase())
        else {
            return;
        };
        if extras::gallery().iter().flatten().any(|n| *n == name) {
            self.store.record(|r| r.pictures.insert(name));
        }
    }

    fn see_movie(&mut self, name: &str) {
        let name = name.to_lowercase();
        self.store.record(|r| r.movies.insert(name));
    }

    /// A staff picture, by its name in the gallery.
    fn staff_picture(&mut self, name: &str) -> Option<Arc<Sprite>> {
        self.picture(&format!("{STAFF_DIR}/{name}.CGD"))
            .map(|p| p.sprite)
    }

    /// The flow, for tests.
    pub fn flow(&self) -> &Flow {
        &self.flow
    }

    /// The request being served, for tests.
    pub fn request(&self) -> &Request {
        &self.request
    }

    /// The text box's lines on the screen, for tests.
    pub fn text_lines(&self) -> Vec<String> {
        self.text
            .as_ref()
            .map_or(Vec::new(), |t| t.layout.lines.clone())
    }

    /// The question on the screen, for tests.
    pub fn asking(&self) -> Option<&QuizScreen> {
        self.asking.as_ref()
    }

    fn now(&self) -> u64 {
        ms_of(self.frame)
    }

    fn elapsed(&self) -> u64 {
        ms_of(self.frame.saturating_sub(self.since))
    }

    // --- sound

    fn channel_volume(&self, channel: usize) -> u16 {
        PlayerSettings::volume(match channel {
            CHANNEL_SE0 | CHANNEL_SE1 => self.player.sound,
            CHANNEL_VOICE => self.player.voice,
            _ => self.player.music,
        })
    }

    fn apply_volumes(&self) {
        if let Some(mixer) = &self.mixer {
            for channel in 0..CHANNELS {
                mixer.set_volume(channel, self.channel_volume(channel));
            }
        }
    }

    fn play(&self, channel: usize, clip: Option<Arc<Clip>>) {
        let Some(mixer) = &self.mixer else { return };
        match clip {
            Some(clip) => mixer.play(channel, clip, self.channel_volume(channel)),
            None => mixer.stop(channel),
        }
    }

    fn stop(&self, channel: usize) {
        if let Some(mixer) = &self.mixer {
            mixer.stop(channel);
        }
    }

    fn playing(&self, channel: usize) -> bool {
        (self.mixer.as_ref()).is_some_and(|m| m.is_playing(channel))
    }

    fn fade_music(&mut self, ms: u64) {
        if let Some(mixer) = &self.mixer {
            mixer.fade_out(CHANNEL_MUSIC, samples_of(ms));
        }
        self.music = None;
    }

    /// `SOUND/BGM/INTORO/<name>.ogg` once, if there is one, then
    /// `SOUND/BGM/<name>.ogg` again and again (or once).
    fn play_music(&mut self, name: &str, looping: bool) {
        let Some(clip) = self.music_clip(name, looping) else {
            return;
        };
        self.play(CHANNEL_MUSIC, Some(clip));
        self.music = Some(name.to_string());
        if TRACKS.iter().any(|(track, _)| *track == name) {
            self.store.record(|r| r.tracks.insert(name.to_string()));
        }
    }

    fn music_clip(&mut self, name: &str, looping: bool) -> Option<Arc<Clip>> {
        let track = self
            .assets
            .sound(&format!("SOUND/BGM/{name}.ogg"), looping)?;
        let intro = format!("SOUND/BGM/INTORO/{name}.ogg");
        Some(
            if self.assets.has(&intro)
                && let Some(intro) = self.assets.sound(&intro, false)
            {
                Arc::new((*track).clone().after(&intro))
            } else {
                track
            },
        )
    }

    /// `Sound_PlayVoice`: `SOUND/VOICE/<name>.ogg`; whether it plays.
    fn play_voice(&mut self, name: &str) -> bool {
        let clip = self.assets.sound(&format!("SOUND/VOICE/{name}.ogg"), false);
        let playing = clip.is_some() && self.mixer.is_some();
        self.play(CHANNEL_VOICE, clip);
        playing
    }

    /// `Sound_PlaySe`: `SOUND/SE/%03d.ogg` on channel 0 or 1.
    fn play_se(&mut self, channel: usize, n: u32) {
        let clip = self.assets.sound(&format!("SOUND/SE/{n:03}.ogg"), false);
        self.play(channel, clip);
    }

    // --- the flow

    fn reply(&mut self, reply: Reply) {
        if self.replay.is_some() {
            // The replayed scene is over: back to the interface's list.
            self.end_replay();
            return;
        }
        self.request = self.flow.next(reply);
        self.since = self.frame;
        self.serve();
    }

    fn elapsed_reply(&mut self) {
        let ms = u32::try_from(self.elapsed()).unwrap_or(u32::MAX);
        self.reply(Reply::Elapsed(ms));
    }

    fn scene(&self, scene: SceneRef) -> Option<Scene> {
        self.flow.scene(scene).cloned()
    }

    fn picture(&mut self, path: &str) -> Option<Picture> {
        self.assets.picture(path)
    }

    /// Starts serving `self.request`.
    fn serve(&mut self) {
        let request = self.request.clone();
        self.doing = match request {
            Request::Logo => {
                if self.start != Start::OriginalTitle {
                    return self.elapsed_reply();
                }
                let mut acts = vec![
                    Act::Show(LOGO.into(), Fade::FromBlack(SCREEN_FADE_MS)),
                    Act::SleepOrClick(LOGO_MS),
                ];
                acts.extend(close_screen());
                self.script(acts)
            }
            // Started on VNRevival's menu: straight into a new game, and
            // back to the menu after it.
            Request::Title if self.start != Start::OriginalTitle => {
                if self.played {
                    self.event = Some(SessionEvent::ToMenu);
                    Doing::Over
                } else {
                    return self.reply(Reply::Start);
                }
            }
            Request::Title => self.open_menu(MenuKind::Title),
            Request::Continue => self.open_menu(MenuKind::Continue),
            Request::GameOver => {
                self.play_music(GAME_OVER_MUSIC, false);
                let mut acts = vec![
                    Act::Show(GAME_OVER.into(), Fade::FromBlack(SCREEN_FADE_MS)),
                    Act::SleepOrClick(u64::MAX),
                ];
                acts.extend(close_screen());
                self.script(acts)
            }
            Request::StaffRoll { ending } => self.staff_roll(ending),
            Request::Quit => {
                self.event = Some(SessionEvent::Exit);
                Doing::Over
            }
            Request::StageBegin { stage } => {
                self.played = true;
                self.full = None;
                self.clear_scene();
                self.hud_shown = stage < 5;
                self.clear_battle();
                self.time_over = None;
                // `Stage_Run` loads the background or clears it.
                let background =
                    (self.flow.module().stages.get(stage - 1)).and_then(|s| s.background.clone());
                self.background =
                    background.and_then(|name| self.picture(&format!("GRAPHIC/BG/{name}.bgd")));
                return self.elapsed_reply();
            }
            Request::Music { name } => {
                self.play_music(&name, true);
                return self.elapsed_reply();
            }
            Request::Movie { name, fade_screen } => {
                let ms = self.fade_layer(fade_screen);
                Doing::MovieFade { name, ms }
            }
            Request::Voice { name, fade_screen } => {
                let ms = self.fade_layer(fade_screen);
                Doing::VoiceFade { name, ms }
            }
            Request::SceneBegin { scene, again } => {
                let Some(shown) = self.scene(scene) else {
                    return self.reply(Reply::Elapsed(0));
                };
                self.show_scene(&shown, again);
                Doing::SceneWipe
            }
            Request::Line {
                scene,
                line,
                cut_ms,
            } => {
                let Some(shown) = self.scene(scene) else {
                    return self.reply(Reply::Elapsed(0));
                };
                self.show_line(&shown, line);
                self.speak(&shown, line, cut_ms)
            }
            Request::Rest { ms, cut_ms } => Doing::Wait {
                ms: u64::from(ms.min(cut_ms)),
                click: false,
            },
            Request::Ask {
                command,
                asked,
                question_ms,
                stage_ms,
            } => self.ask(command, asked, question_ms, stage_ms),
            Request::Hit { command, right } => self.hit(command, right),
            Request::StageEnd {
                time_over,
                fade_screen,
                ..
            } => {
                let mut acts = Vec::new();
                if time_over {
                    acts.extend([Act::FadeMusic(TIME_OVER_MUSIC_FADE_MS), Act::FadeScreen]);
                }
                if fade_screen {
                    acts.push(Act::FadeScreen);
                }
                acts.push(Act::EndStage);
                self.script(acts)
            }
            Request::BattleBegin { command, again } => self.battle_begin(command, again),
            Request::BossMovie { command, cut_ms } => self.boss_movie(command, cut_ms),
            Request::BattleLost { command } => {
                let voice = self.battle_voice(command, VOICE_OUT_OF_LIVES);
                let mut acts = vec![Act::FadeMusic(LOST_MUSIC_FADE_MS)];
                if let Some(v) = voice {
                    acts.extend([Act::Voice(v), Act::WaitVoice]);
                }
                self.script(acts)
            }
            Request::BattleWon { command } => {
                let mut acts = vec![Act::Change(SEQ_BEATEN)];
                // The sound only comes with the "defeated" voice.
                if let Some(v) = self.battle_voice(command, VOICE_DEFEATED) {
                    let sound = self.flow.battle_of(command).and_then(|b| b.sounds[2]);
                    acts.extend(sound.map(|n| Act::Se(CHANNEL_SE0, n)));
                    acts.extend([Act::Voice(v), Act::WaitVoice, Act::Stop(CHANNEL_SE0)]);
                }
                self.script(acts)
            }
            Request::TimeOver => {
                self.time_over = self.picture(TIME_OVER);
                self.fade_music(LOST_MUSIC_FADE_MS);
                self.script(vec![Act::Sleep(TIME_OVER_MS)])
            }
        };
    }

    /// `Screen_Open` 2 or 3 and `FUN_100011e0`: the screen comes in
    /// (from black, or the continue screen over what was shown) with its
    /// music, and the button under the pointer is picked.
    fn open_menu(&mut self, kind: MenuKind) -> Doing {
        let old = self.shown_canvas.clone();
        self.full = None;
        self.clear_scene();
        self.clear_battle();
        self.hud_shown = false;
        self.background = None;
        self.time_over = None;
        self.menu = Some(Menu::load(&mut self.assets, kind, self.pointer));
        self.dialog = None;
        self.play_music(kind.music(), true);
        let fade = match kind {
            MenuKind::Title => Fade::FromBlack(SCREEN_FADE_MS),
            MenuKind::Continue => Fade::Cross(SCREEN_FADE_MS),
        };
        self.fade_in(old, fade);
        Doing::Menu
    }

    /// The screen as it is now comes in over `old`.
    fn fade_in(&mut self, old: Canvas, fade: Fade) {
        if self.skipping {
            return;
        }
        let mut new = Canvas::new(WIDTH, HEIGHT);
        self.paint(&mut new);
        let (kind, ms) = match fade {
            Fade::FromBlack(ms) => (WipeKind::FromColor(Color::BLACK), ms),
            Fade::Cross(ms) => (WipeKind::Cross, ms),
        };
        self.wipe = Some(Wipe::new(kind, old, new, self.frame, ms));
    }

    /// `Game_StaffRoll`: `ED01` … `ED13`, `Fin<k>`, `Fin<k>a`, `Fin<k>b`,
    /// `ED14`, then black; back to the logo.
    fn staff_roll(&mut self, ending: u32) -> Doing {
        self.store.record(|r| r.endings.insert(ending));
        self.play_music(STAFF_MUSIC, false);
        let fade = Fade::Cross(STAFF_FADE_MS);
        let show = |name: String| Act::Show(format!("{STAFF_DIR}/{name}.CGD"), fade);
        let mut acts = Vec::new();
        for n in 1..=STAFF_PICTURES {
            acts.extend([show(format!("ED{n:02}")), Act::Sleep(STAFF_MS)]);
        }
        acts.extend([
            show(format!("Fin{ending}")),
            Act::Sleep(STAFF_MS),
            show(format!("Fin{ending}a")),
            Act::Sleep(STAFF_SHORT_MS),
            show(format!("Fin{ending}b")),
            Act::Sleep(STAFF_MS),
            show(format!("ED{:02}", STAFF_PICTURES + 1)),
            Act::SleepOrClick(STAFF_MS),
            show(STAFF_BLACK.into()),
        ]);
        self.script(acts)
    }

    /// A menu's frame: the quit dialog takes the input while it is open.
    fn run_menu(&mut self) {
        let keys = std::mem::take(&mut self.menu_keys);
        let click = self.click_at.take();
        let release = self.release_at.take();
        if self.wipe.is_some() {
            return;
        }
        if let Some(dialog) = &mut self.dialog {
            match dialog.input(click, release, &keys) {
                Some(Answer::Quit) => {
                    self.dialog = None;
                    self.after = Some(Reply::Quit);
                    self.doing = self.script(close_screen());
                }
                Some(Answer::Cancel) => self.dialog = None,
                None => {}
            }
            return;
        }
        let Some(menu) = &mut self.menu else { return };
        let kind = menu.kind;
        let step = menu.input(self.pointer, click.is_some(), &keys);
        for (channel, n) in step.sounds {
            self.play_se(channel, n);
        }
        let reply = match (kind, step.taken) {
            (_, None) => return,
            (MenuKind::Title, Some(0)) => Reply::Start,
            (MenuKind::Title, Some(_)) => {
                self.dialog = Some(QuitDialog::new());
                return;
            }
            (MenuKind::Continue, Some(b)) => Reply::Continue(b == 0),
        };
        self.after = Some(reply);
        self.doing = self.script(close_screen());
    }

    /// Starts `acts` as [`Doing::Acts`].
    fn script(&mut self, acts: Vec<Act>) -> Doing {
        self.acts = acts.into();
        self.act_since = self.frame;
        Doing::Acts
    }

    /// Voice `i` of the battle of `command` (FORMATS "Stage tables").
    fn battle_voice(&self, command: usize, i: usize) -> Option<String> {
        self.flow
            .battle_of(command)
            .and_then(|b| b.voices[i].clone())
    }

    /// The enemy and its shadow go (`Stage_DrawHud` out of battle mode).
    fn clear_battle(&mut self) {
        self.enemy = None;
        self.shadow = None;
    }

    /// `Stage_Run` code 4 up to the first question: the enemy's `MANP` and
    /// shadow, its sound on channel 1, the wipe, sequence 0 until it rests
    /// and turns to sequence 1, then the "appears" voice.
    fn battle_begin(&mut self, command: usize, again: bool) -> Doing {
        let Some(battle) = self.flow.battle_of(command).cloned() else {
            return self.script(Vec::new());
        };
        let old = self.shown_canvas.clone();
        self.clear_scene();
        let file = format!("GRAPHIC/MANPU/{}.MANP", battle.enemy);
        self.enemy = Anim::load_file(&mut self.assets, &file, &battle.enemy);
        let now = self.now();
        if let Some(enemy) = &mut self.enemy {
            enemy.stop_now();
            enemy.start(SEQ_APPEAR, now);
        }
        let stage = self.flow.stage();
        let shadow = match battle.shadow {
            0 if !MINION_SHADOW_STAGES.contains(&stage) => None,
            _ => battle.shadow_sprite(),
        };
        self.shadow = shadow
            .and_then(|name| self.picture(&format!("GRAPHIC/CHR/{name}.CHR")))
            .map(|p| (p, battle.shadow_x, battle.shadow_y));
        if let Some(n) = battle.sounds[0] {
            self.play_se(CHANNEL_SE1, n);
        }
        self.start_wipe(old, again);
        let mut acts = vec![Act::Wipe, Act::Change(SEQ_IDLE)];
        if let Some(v) = battle.voices[VOICE_APPEARS].clone() {
            acts.extend([Act::Voice(v), Act::WaitVoice]);
        }
        self.script(acts)
    }

    /// `Stage_Run` code 6: the boss movie centred with its sound on
    /// channel 1; the music goes on.
    fn boss_movie(&mut self, command: usize, cut_ms: u32) -> Doing {
        let stage = self.flow.stage();
        let command = (self.flow.module().stages.get(stage.wrapping_sub(1)))
            .and_then(|s| s.commands.get(command))
            .cloned();
        let Some(Command::BossMovie { name, sound }) = command else {
            return self.script(Vec::new());
        };
        if self.open_boss_movie(&name, sound) {
            Doing::BossMovie {
                cut: u64::from(cut_ms),
            }
        } else {
            self.script(Vec::new())
        }
    }

    /// The boss movie `name` starts, with its sound; whether it could.
    fn open_boss_movie(&mut self, name: &str, sound: Option<u32>) -> bool {
        if let Some(n) = sound {
            self.play_se(CHANNEL_SE1, n);
        }
        match Movie::open(&self.root, &format!("{MOVIES}/{name}.avi")) {
            Ok(mut movie) => {
                let volume = self.channel_volume(CHANNEL_MOVIE);
                movie.start(self.mixer.as_ref(), CHANNEL_MOVIE, volume, self.frame);
                self.boss_movie = Some(movie);
                self.see_movie(name);
                true
            }
            Err(e) => {
                self.assets.report(name, &e);
                false
            }
        }
    }

    /// The full-screen movie `name` starts; whether it could.
    fn open_movie(&mut self, name: &str) -> bool {
        match Movie::open(&self.root, &format!("{MOVIES}/{name}.avi")) {
            Ok(mut movie) => {
                let volume = self.channel_volume(CHANNEL_MUSIC);
                movie.start(self.mixer.as_ref(), CHANNEL_MOVIE, volume, self.frame);
                self.movie = Some(movie);
                self.see_movie(name);
                true
            }
            Err(e) => {
                self.assets.report(name, &e);
                false
            }
        }
    }

    /// Begins a scene of the extras, alone: an ending's staff roll or a
    /// movie, over black.
    fn begin_replay(&mut self, replay: Replay) {
        self.since = self.frame;
        self.doing = match replay {
            Replay::Ending(k) => {
                self.request = Request::StaffRoll { ending: k };
                self.staff_roll(k)
            }
            Replay::Movie(name) => {
                let found = extras::movies(self.flow.module())
                    .into_iter()
                    .find(|m| m.name == name);
                let started = match found.and_then(|m| m.boss) {
                    Some(sound) => {
                        self.request = Request::BossMovie {
                            command: 0,
                            cut_ms: u32::MAX,
                        };
                        self.open_boss_movie(&name, sound)
                            .then_some(Doing::BossMovie { cut: u64::MAX })
                    }
                    None => {
                        self.request = Request::Movie {
                            name: name.clone(),
                            fade_screen: false,
                        };
                        self.open_movie(&name).then_some(Doing::Movie)
                    }
                };
                match started {
                    Some(doing) => doing,
                    None => return self.end_replay(),
                }
            }
        };
    }

    /// The replayed scene ends: back to the interface's list.
    fn end_replay(&mut self) {
        self.silence();
        self.replay = None;
        self.movie = None;
        self.boss_movie = None;
        self.acts.clear();
        self.after = None;
        self.doing = Doing::Over;
        self.event = Some(SessionEvent::ToMenu);
    }

    /// Everything on the screen goes; the sound stays.
    fn reset_view(&mut self) {
        self.full = None;
        self.background = None;
        self.clear_scene();
        self.wipe = None;
        self.movie = None;
        self.hud_shown = false;
        self.asking = None;
        self.mark = None;
        self.clear_battle();
        self.boss_movie = None;
        self.time_over = None;
        self.acts.clear();
        self.after = None;
        self.menu = None;
        self.dialog = None;
        self.shown_canvas.clear(Color::BLACK);
    }

    /// `Quiz_Ask`: the question's text and plates, the enemy's "question"
    /// voice, the question clock.
    fn ask(
        &mut self,
        command: usize,
        asked: crate::quiz::Asked,
        question_ms: u32,
        stage_ms: u32,
    ) -> Doing {
        // The scene's layers go (`Stage_DrawHud` out of scene mode).
        self.clear_scene();
        let voices = (self.flow.battle_of(command)).map(|b| b.voices.clone());
        let voice = |i: usize| voices.as_ref().and_then(|v| v[i].clone());
        let question = (self.quiz.questions.get(asked.question))
            .cloned()
            .unwrap_or_default();
        self.asking = Some(QuizScreen::new(
            asked,
            &question,
            self.flow.stage(),
            self.pointer,
            &self.pictures,
        ));
        if let Some(v) = voice(VOICE_QUESTION) {
            self.play_voice(&v);
        }
        Doing::Ask {
            limit: u64::from(question_ms.min(stage_ms)),
            hurry_at: u64::from(question_ms.saturating_sub(HURRY_MS)),
            hurry: voice(VOICE_HURRY),
        }
    }

    /// `Stage_Run` after an answer: the quiz goes, ○ with SE 001 and the
    /// enemy's "hit" voice (sequence 3), or × with the battle's sound and
    /// its "player hit" voice (sequence 2). Once the voice ends the voice
    /// and both sound channels stop; back to sequence 1 while both sides
    /// have lives and hit points left; then the mark goes.
    fn hit(&mut self, command: usize, right: bool) -> Doing {
        self.asking = None;
        self.mark = Some(right);
        let battle = self.flow.battle_of(command).cloned();
        let (sound, voice) = match (&battle, right) {
            (_, true) => (
                Some(1),
                battle.as_ref().and_then(|b| b.voices[VOICE_HIT].clone()),
            ),
            (Some(b), false) => (b.sounds[1], b.voices[VOICE_PLAYER_HIT].clone()),
            (None, false) => (None, None),
        };
        if let Some(n) = sound {
            self.play_se(CHANNEL_SE0, n);
        }
        if !(voice.is_some_and(|v| !self.skipping && self.play_voice(&v))) {
            self.stop(CHANNEL_VOICE);
        }
        let sequence = if right { SEQ_ENEMY_HIT } else { SEQ_PLAYER_HIT };
        let mut acts = vec![
            Act::Change(sequence),
            Act::WaitVoice,
            Act::Stop(CHANNEL_SE0),
            Act::Stop(CHANNEL_SE1),
        ];
        let hit_points = self.flow.battle().map_or(0, |(_, hp)| hp);
        if self.flow.lives() > 0 && hit_points > 0 {
            acts.push(Act::Change(SEQ_IDLE));
        }
        acts.push(Act::HideMark);
        self.script(acts)
    }

    /// Codes 5 and 7: the music fades; with anything shown since the
    /// stage began or the last fade the screen fades to black first and
    /// is cleared. How long to wait.
    fn fade_layer(&mut self, fade: bool) -> u64 {
        self.fade_music(MUSIC_FADE_MS);
        if !fade {
            return 0;
        }
        self.fade_screen()
    }

    /// `Stage_FadeMovieLayer`: the screen fades to black over 500 ms and
    /// everything on it goes. How long to wait.
    fn fade_screen(&mut self) -> u64 {
        let old = self.shown_canvas.clone();
        self.clear_scene();
        self.clear_battle();
        self.background = None;
        self.full = None;
        self.menu = None;
        if self.skipping {
            return 0;
        }
        let mut new = Canvas::new(WIDTH, HEIGHT);
        new.clear(Color::BLACK);
        let kind = WipeKind::ToColor(Color::BLACK);
        self.wipe = Some(Wipe::new(kind, old, new, self.frame, LAYER_FADE_MS));
        u64::from(LAYER_FADE_MS)
    }

    /// `FUN_100033c0`: from `old` to the screen as it is now through a
    /// 1 s mask, `ALPMASK/0014` when `again` (the same kind of transition
    /// as the last one) else `0030`.
    fn start_wipe(&mut self, old: Canvas, again: bool) {
        if self.skipping {
            return;
        }
        let mask = if again { SCENE_MASK } else { FIRST_SCENE_MASK };
        let mut new = Canvas::new(WIDTH, HEIGHT);
        self.paint(&mut new);
        if let Some((width, height, values)) = self.assets.mask(mask) {
            let mask = vnr_mainsystem::wipe::Mask {
                width,
                height,
                values,
            };
            let kind = WipeKind::Mask(Arc::new(mask), MASK_SHARPNESS);
            self.wipe = Some(Wipe::new(kind, old, new, self.frame, SCENE_WIPE_MS));
        }
    }

    /// `Stage_PlayScene`: the sprite and the background, the scene's
    /// layers (the enemy goes), then the mask wipe.
    fn show_scene(&mut self, scene: &Scene, again: bool) {
        let old = self.shown_canvas.clone();
        self.sprite =
            (scene.sprite.as_ref()).and_then(|n| self.picture(&format!("GRAPHIC/CHR/{n}.CHR")));
        if let Some(name) = &scene.background {
            self.background = self.picture(&format!("GRAPHIC/BG/{name}.BGD"));
        }
        self.frame_picture = self.picture(FRAME);
        self.scene_shown = true;
        self.clear_battle();
        // The sprite comes with its mouth closed; the frame the lip sync
        // counts from (`DAT_1001cde0`) stays as it was.
        self.mouth_shown = 0;
        self.mouth_moved = self.now();
        self.text = None;
        self.start_wipe(old, again);
    }

    /// The scene's layers go (the quiz screen or a new stage comes).
    fn clear_scene(&mut self) {
        self.scene_shown = false;
        self.sprite = None;
        self.text = None;
    }

    /// `Scene_ShowLine`: speaker, line break, text; lines wrapped to the
    /// box's width.
    fn show_line(&mut self, scene: &Scene, line: usize) {
        let Some(l) = scene.lines.get(line) else {
            return;
        };
        let text = format!("{}{BREAK}{}", l.speaker, l.text);
        let parts: Vec<String> = text.split(BREAK).map(str::to_string).collect();
        let layout = look::layout(&mut self.fonts, &self.look, &parts);
        self.text = Some(Shown {
            parts,
            layout,
            lip_sync: l.lip_sync,
        });
    }

    /// The line's voice and sound; what waits for them.
    fn speak(&mut self, scene: &Scene, line: usize, cut_ms: Option<u32>) -> Doing {
        let Some(l) = scene.lines.get(line) else {
            return Doing::Wait {
                ms: 0,
                click: false,
            };
        };
        self.since = self.frame;
        if let Some(n) = l.sound {
            self.play_se(CHANNEL_SE1, n);
        }
        let voiced = match (&l.voice, self.skipping) {
            (Some(voice), false) => self.play_voice(&voice.clone()),
            _ => false,
        };
        if voiced {
            Doing::Voice {
                cut: cut_ms.map(u64::from),
            }
        } else {
            self.stop(CHANNEL_VOICE);
            Doing::Wait {
                ms: 0,
                click: false,
            }
        }
    }

    // --- time

    fn tick(&mut self) {
        if let Some(wipe) = &self.wipe
            && (wipe.done(self.frame) || self.skipping)
        {
            self.wipe = None;
        }
        let elapsed = self.elapsed();
        let click = std::mem::take(&mut self.clicked);
        match &mut self.doing {
            Doing::Over => {}
            Doing::Replay(replay) => {
                let replay = replay.clone();
                self.begin_replay(replay);
            }
            Doing::Wait {
                ms,
                click: on_click,
            } => {
                let over =
                    elapsed >= *ms || (*on_click && click) || (self.skipping && *ms != u64::MAX);
                if over {
                    if matches!(self.request, Request::Line { .. }) {
                        // A line without a voice: it played for 0 ms.
                        self.reply(Reply::Elapsed(0));
                    } else {
                        self.full = None;
                        self.elapsed_reply();
                    }
                }
            }
            Doing::SceneWipe => {
                // The wipe's time is the stage clock's.
                if self.wipe.is_none() {
                    self.elapsed_reply();
                }
            }
            Doing::BossMovie { cut } => {
                // `Stage_TickTimers` first: the stage clock ends it.
                let cut = *cut;
                let playing = (self.boss_movie.as_mut())
                    .is_some_and(|m| m.advance(self.mixer.as_ref(), CHANNEL_MOVIE, self.frame));
                if elapsed >= cut || !playing || self.skipping {
                    self.stop(CHANNEL_MOVIE);
                    self.boss_movie = None;
                    let ms = u32::try_from(elapsed.min(cut)).unwrap_or(u32::MAX);
                    self.reply(Reply::Elapsed(ms));
                }
            }
            Doing::Acts => self.run_acts(click),
            Doing::Menu => self.run_menu(),
            Doing::Voice { cut } => {
                let cut = *cut;
                let over = !self.playing(CHANNEL_VOICE)
                    || cut.is_some_and(|c| elapsed >= c)
                    || self.skipping;
                if over {
                    self.stop(CHANNEL_VOICE);
                    let ms = match cut {
                        Some(c) => elapsed.min(c),
                        None => elapsed,
                    };
                    self.reply(Reply::Elapsed(u32::try_from(ms).unwrap_or(u32::MAX)));
                }
            }
            Doing::MovieFade { name, ms } => {
                if elapsed >= *ms || self.skipping {
                    let name = name.clone();
                    self.stop(CHANNEL_MUSIC);
                    if self.open_movie(&name) {
                        self.doing = Doing::Movie;
                    } else {
                        self.elapsed_reply();
                    }
                }
            }
            Doing::Movie => {
                let playing = (self.movie.as_mut())
                    .is_some_and(|m| m.advance(self.mixer.as_ref(), CHANNEL_MOVIE, self.frame));
                if !playing || self.skipping {
                    self.stop(CHANNEL_MOVIE);
                    self.movie = None;
                    self.elapsed_reply();
                }
            }
            Doing::VoiceFade { name, ms } => {
                if elapsed >= *ms || self.skipping {
                    let name = name.clone();
                    self.stop(CHANNEL_MUSIC);
                    if !self.skipping && self.play_voice(&name) {
                        self.doing = Doing::WaitedVoice;
                    } else {
                        self.elapsed_reply();
                    }
                }
            }
            Doing::WaitedVoice => {
                if !self.playing(CHANNEL_VOICE) || self.skipping {
                    self.stop(CHANNEL_VOICE);
                    self.elapsed_reply();
                }
            }
            Doing::Ask {
                limit,
                hurry_at,
                hurry,
            } => {
                // `Quiz_Run` checks the clocks before the input.
                let limit = *limit;
                if elapsed >= limit {
                    self.stop(CHANNEL_VOICE);
                    self.asking = None;
                    let ms = u32::try_from(limit).unwrap_or(u32::MAX);
                    return self.reply(Reply::Answer { pick: None, ms });
                }
                if elapsed >= *hurry_at
                    && let Some(name) = hurry.take()
                {
                    self.stop(CHANNEL_VOICE);
                    self.play_voice(&name);
                }
                let keys = std::mem::take(&mut self.keys);
                let click = self.click_at.take();
                let pick = (self.asking.as_mut())
                    .and_then(|q| q.input(&self.pictures, self.pointer, click, &keys));
                if let Some(plate) = pick {
                    self.stop(CHANNEL_VOICE);
                    self.asking = None;
                    let ms = u32::try_from(elapsed).unwrap_or(u32::MAX);
                    self.reply(Reply::Answer {
                        pick: Some(plate),
                        ms,
                    });
                }
            }
        }
    }

    /// Runs [`Game::acts`] until one has to wait; replies once all are
    /// done.
    fn run_acts(&mut self, click: bool) {
        while let Some(act) = self.acts.front().cloned() {
            let waited = ms_of(self.frame.saturating_sub(self.act_since));
            let done = match act {
                Act::Wipe => self.wipe.is_none(),
                Act::Change(sequence) => {
                    let now = self.now();
                    let skipping = self.skipping;
                    self.enemy.as_mut().is_none_or(|enemy| {
                        if skipping {
                            enemy.start(sequence, now)
                        } else {
                            enemy.change_at_rest_from(sequence, now)
                        }
                    })
                }
                Act::Se(channel, n) => {
                    self.play_se(channel, n);
                    true
                }
                Act::Voice(name) => {
                    if self.skipping || !self.play_voice(&name) {
                        self.stop(CHANNEL_VOICE);
                    }
                    true
                }
                Act::WaitVoice => {
                    let over = !self.playing(CHANNEL_VOICE) || self.skipping;
                    if over {
                        self.stop(CHANNEL_VOICE);
                    }
                    over
                }
                Act::Stop(channel) => {
                    self.stop(channel);
                    true
                }
                Act::FadeMusic(ms) => {
                    self.fade_music(ms);
                    true
                }
                Act::FadeScreen => {
                    self.fade_screen();
                    // Waited for as `Wipe`.
                    self.acts[0] = Act::Wipe;
                    continue;
                }
                Act::Sleep(ms) => waited >= ms || self.skipping,
                Act::SleepOrClick(ms) => waited >= ms || click || (self.skipping && ms != u64::MAX),
                Act::Show(path, fade) => {
                    let old = self.shown_canvas.clone();
                    self.full = self.picture(&path);
                    if self.full.is_some() {
                        self.see_picture(&path);
                    }
                    self.fade_in(old, fade);
                    self.acts[0] = Act::Wipe;
                    continue;
                }
                Act::HideMark => {
                    self.mark = None;
                    true
                }
                Act::EndStage => {
                    self.stop(CHANNEL_MUSIC);
                    self.music = None;
                    self.background = None;
                    self.clear_scene();
                    self.clear_battle();
                    self.time_over = None;
                    true
                }
            };
            if !done {
                return;
            }
            self.acts.pop_front();
            self.act_since = self.frame;
        }
        match self.after.take() {
            Some(reply) => self.reply(reply),
            None => self.elapsed_reply(),
        }
    }

    /// `Stage_TickTimers` steps the enemy each frame of a battle
    /// (`Stage_DrawHud`, message 11); not during a wipe, a movie or the
    /// time-over sign.
    fn step_enemy(&mut self) {
        let still = self.wipe.is_some() || self.boss_movie.is_some() || self.time_over.is_some();
        let now = self.now();
        if let Some(enemy) = &mut self.enemy
            && !still
        {
            enemy.step(now);
        }
    }

    /// `Scene_LipSync`: every 125 ms, frame 0 while the voice is quiet,
    /// else one or two frames on (`rand() >> 8 & 1`).
    fn animate(&mut self) {
        let lip_sync = self.text.as_ref().is_some_and(|t| t.lip_sync);
        let speaking = matches!(self.doing, Doing::Voice { .. } | Doing::Wait { .. })
            && matches!(self.request, Request::Line { .. } | Request::Rest { .. });
        if !lip_sync || !speaking {
            self.mouth_shown = 0;
            return;
        }
        let now = self.now();
        if now.saturating_sub(self.mouth_moved) < MOUTH_MS {
            return;
        }
        self.mouth_moved = now;
        let level = (self.mixer.as_ref()).and_then(|m| m.peak(CHANNEL_VOICE, MOUTH_WINDOW));
        let loud = self.playing(CHANNEL_VOICE) && level.is_some_and(|l| l > MOUTH_LEVEL);
        if loud {
            self.mouth += 1 + ((self.lip_rand.rand() >> 8) & 1);
            if self.mouth >= MOUTH_FRAMES {
                self.mouth -= MOUTH_FRAMES;
            }
        } else {
            self.mouth = 0;
        }
        self.mouth_shown = self.mouth;
    }

    // --- drawing

    /// The screen without the wipe: background, sprite, frame, text
    /// (z 2000, 1000, 950, 900: `Stage_DrawHud`).
    fn paint(&mut self, canvas: &mut Canvas) {
        canvas.clear(Color::BLACK);
        if let Some(full) = &self.full {
            canvas.draw(&full.sprite, full.x, full.y, 255);
            return;
        }
        if let Some(menu) = &self.menu {
            menu.draw(canvas);
            if let Some(dialog) = &self.dialog {
                dialog.draw(canvas, &mut self.fonts);
            }
            return;
        }
        if let Some(bg) = &self.background {
            canvas.draw(&bg.sprite, bg.x, bg.y, 255);
        }
        // Placed with `FUN_1000b5b0`, from the CHR's own position.
        if let Some((shadow, x, y)) = &self.shadow {
            canvas.draw(&shadow.sprite, shadow.x + x, shadow.y + y, 255);
        }
        if let Some(enemy) = &self.enemy {
            enemy.draw(canvas);
        }
        self.paint_scene(canvas);
        if self.hud_shown {
            let hud = Hud {
                clock: self.clock_shown(),
                hit_points: self.flow.battle().map_or(0, |(_, hp)| hp),
                lives: self.flow.lives(),
            };
            hud::draw_hud(canvas, &self.pictures, &hud);
        }
        if let Some(quiz) = &self.asking {
            let seconds = self.question_seconds();
            let fonts = (self.mono.as_mut(), &mut self.fonts);
            let pen = (&mut self.pen, self.overlay);
            quiz.draw(canvas, &self.pictures, seconds, fonts, pen);
        }
        if let Some(right) = self.mark {
            hud::draw_mark(canvas, &self.pictures, right);
        }
        if let Some(movie) = &self.boss_movie {
            movie.draw_centred(canvas);
        }
        if let Some(sign) = &self.time_over {
            let (x, y) = (TIME_OVER_AT.0 + sign.x, TIME_OVER_AT.1 + sign.y);
            canvas.draw(&sign.sprite, x, y, 255);
        }
    }

    /// The stage clock as the HUD shows it: the seconds left, rounded up,
    /// while the request runs.
    fn clock_shown(&self) -> Option<u32> {
        let left = self.flow.clock_ms()?;
        let spent = u32::try_from(self.elapsed()).unwrap_or(u32::MAX);
        Some(left.saturating_sub(spent).div_ceil(1000))
    }

    /// The question clock: seconds left, rounded up (`Stage + 0x7c`).
    fn question_seconds(&self) -> u32 {
        let Request::Ask { question_ms, .. } = &self.request else {
            return 0;
        };
        let spent = u32::try_from(self.elapsed()).unwrap_or(u32::MAX);
        question_ms.saturating_sub(spent).div_ceil(1000)
    }

    /// The scene's sprite, frame and text (z 1000, 950, 900).
    fn paint_scene(&mut self, canvas: &mut Canvas) {
        if !self.scene_shown {
            return;
        }
        if let Some(sprite) = &self.sprite {
            canvas.draw(&sprite.sprite, sprite.x, sprite.y, 255);
            if let Some(mouth) = sprite.mouths.first()
                && let Some(f) = mouth.frames.get(self.mouth_shown as usize)
            {
                canvas.draw(f, sprite.x + mouth.x, sprite.y + mouth.y, 255);
            }
        }
        // Placed with `FUN_1000b5b0`, which moves the CHR from its own
        // position.
        // VNRevival's own box stands in for the frame when the text
        // does not fit it.
        let framed = self.text.as_ref().is_none_or(|t| t.layout.framed);
        if let Some(frame) = &self.frame_picture
            && framed
        {
            let (x, y) = (FRAME_AT.0 + frame.x, FRAME_AT.1 + frame.y);
            canvas.draw(&frame.sprite, x, y, 255);
        }
        if let Some(text) = &self.text {
            let rows = look::place(canvas, &self.look, &text.layout);
            for ((x, y, style), line) in rows.into_iter().zip(&text.layout.lines) {
                self.pen.line(canvas, &mut self.fonts, x, y, line, style);
            }
        }
    }

    fn draw(&mut self, canvas: &mut Canvas) {
        self.pen = Pen::new(self.overlay);
        if let Some(movie) = &self.movie {
            movie.draw(canvas);
        } else if let Some(wipe) = &self.wipe {
            wipe.draw(canvas, self.frame);
        } else {
            let mut shown = std::mem::replace(&mut self.shown_canvas, Canvas::new(1, 1));
            self.paint(&mut shown);
            canvas.blend_from(&shown, 255);
            self.shown_canvas = shown;
            return;
        }
        self.shown_canvas.blend_from(canvas, 255);
    }

    fn input(&mut self, frame: &Frame<'_>) {
        self.keys.clear();
        self.menu_keys.clear();
        self.click_at = None;
        self.release_at = None;
        for event in frame.input {
            match *event {
                InputEvent::MouseMove { x, y } => self.pointer = (x, y),
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    self.clicked = true;
                    self.pointer = (x, y);
                    self.click_at = Some((x, y));
                }
                InputEvent::MouseUp {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    self.pointer = (x, y);
                    self.release_at = Some((x, y));
                }
                InputEvent::KeyDown(Key::Control) => self.skipping = true,
                InputEvent::KeyUp(Key::Control) => self.skipping = false,
                InputEvent::KeyDown(key) => {
                    let menu_key = match key {
                        Key::Up => Some(MenuKey::Up),
                        Key::Down => Some(MenuKey::Down),
                        Key::Left => Some(MenuKey::Left),
                        Key::Right => Some(MenuKey::Right),
                        Key::Enter | Key::Space => Some(MenuKey::Confirm),
                        Key::Escape => Some(MenuKey::Cancel),
                        _ => None,
                    };
                    self.menu_keys.extend(menu_key);
                    // The confirm key also ends the logo, the game over
                    // and the last staff picture (`FUN_10008a50`).
                    if menu_key == Some(MenuKey::Confirm) {
                        self.clicked = true;
                    }
                    let key = match key {
                        Key::Up => QuizKey::Up,
                        Key::Down => QuizKey::Down,
                        Key::Left => QuizKey::Left,
                        Key::Right => QuizKey::Right,
                        Key::Enter | Key::Space => QuizKey::Confirm,
                        _ => continue,
                    };
                    self.keys.push(key);
                }
                _ => {}
            }
        }
    }
}

/// `GetTickCount`, as the original seeds `rand`.
fn seed() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_millis() as u32)
}

impl Drop for Game {
    fn drop(&mut self) {
        self.silence();
    }
}

impl Session for Game {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn resolution(&self) -> (u32, u32) {
        (WIDTH, HEIGHT)
    }

    fn start(&mut self, start: Start) -> Result<(), String> {
        self.silence();
        self.reset_view();
        self.replay = None;
        self.event = None;
        if let Start::Scene(id) = &start {
            let replay =
                Replay::from_id(id, self.flow.module()).ok_or_else(|| format!("no scene {id}"))?;
            // Begun at the next frame, once the mixer is there.
            self.replay = Some(replay.clone());
            self.doing = Doing::Replay(replay);
            return Ok(());
        }
        let module = self.flow.module().clone();
        self.flow = Flow::new(module, self.quiz.questions.len(), seed());
        self.start = start;
        self.played = false;
        self.request = self.flow.next(Reply::Elapsed(0));
        self.since = self.frame;
        self.serve();
        Ok(())
    }

    fn update(&mut self, frame: &mut Frame<'_>) -> SessionEvent {
        self.frame = frame.number;
        if self.mixer.is_none() {
            self.mixer = Some(frame.mixer.clone());
            self.apply_volumes();
        }
        self.input(frame);
        self.animate();
        self.step_enemy();
        self.tick();
        self.draw(frame.canvas);
        self.event.take().unwrap_or(SessionEvent::Continue)
    }

    /// Anywhere in a stage; the save is the state the stage began with.
    fn can_save(&self) -> bool {
        self.replay.is_none()
            && self.flow.begun().is_some()
            && !matches!(self.doing, Doing::Menu | Doing::Over)
    }

    fn save(&self) -> Result<SaveData, String> {
        let begun = (self.flow.begun()).ok_or("the game is saved only in a stage")?;
        Ok(SaveData {
            payload: store::save(begun)?,
            chapter: format!("ステージ{}", begun.stage),
            excerpt: format!("ライフ {}", begun.lives),
        })
    }

    /// The stage of the save begins again.
    fn load(&mut self, data: &SaveData) -> Result<(), String> {
        let resume: Resume = store::load(&data.payload)?;
        let module = self.flow.module().clone();
        let flow = Flow::resume(module, self.quiz.questions.len(), &resume)?;
        self.silence();
        self.reset_view();
        self.replay = None;
        self.flow = flow;
        self.played = false;
        self.request = self.flow.next(Reply::Elapsed(0));
        self.since = self.frame;
        self.serve();
        Ok(())
    }

    fn in_scene(&self) -> bool {
        self.replay.is_some()
    }

    fn leave_scene(&mut self) {
        if self.replay.is_some() {
            self.end_replay();
        }
    }

    fn hides_pointer(&self) -> bool {
        self.movie.is_some()
    }

    fn at_title(&self) -> bool {
        matches!(self.doing, Doing::Menu)
            && self
                .menu
                .as_ref()
                .is_some_and(|m| m.kind == MenuKind::Title)
            && self.dialog.is_none()
    }

    fn own_screen(&self) -> bool {
        self.dialog.is_some()
    }

    fn cover(&mut self) -> Option<Arc<Sprite>> {
        self.picture(&MenuKind::Title.file("CGD")).map(|p| p.sprite)
    }

    fn apply(&mut self, settings: &PlayerSettings) {
        let font_changed = settings.game_font != self.player.game_font;
        self.player = settings.clone();
        self.apply_volumes();
        if font_changed {
            match settings.game_font.load(FontFamily::Gothic) {
                Ok(font) => self.fonts = font,
                Err(e) => eprintln!("{}", no_font(e)),
            }
            self.mono = mono_font(settings.game_font);
        }
        self.look = Look::new(settings);
        if let Some(text) = &mut self.text {
            text.layout = look::layout(&mut self.fonts, &self.look, &text.parts);
        }
    }

    fn set_overlay(&mut self, on: bool) {
        self.overlay = on;
    }

    /// The question is written with ＭＳ ゴシック when it is the game's
    /// (kept as the pen's second font).
    fn draw_overlay(&mut self, surface: &mut Surface) {
        for w in self.pen.kept() {
            let font = match (w.mincho, self.mono.as_mut()) {
                (true, Some(mono)) => mono,
                _ => &mut self.fonts,
            };
            surface.text(font, w.x, w.y, &w.text, w.style);
        }
    }

    fn silence(&mut self) {
        if let Some(mixer) = &self.mixer {
            for channel in 0..CHANNELS {
                mixer.stop(channel);
            }
        }
    }

    fn freeze(&mut self, frozen: bool) {
        if let Some(mixer) = &self.mixer
            && (self.movie.is_some() || self.boss_movie.is_some())
        {
            mixer.set_paused(CHANNEL_MOVIE, frozen);
        }
    }

    fn options(&mut self, language: Language) -> Vec<GameOption> {
        if let Some(dir) = &self.mods_dir {
            self.mods = mods::list(dir);
        }
        vec![self.translation_option(language)]
    }

    fn set_option(&mut self, id: &str, value: &str) -> Result<(), String> {
        if id != TRANSLATION_OPTION {
            return Err(format!("no option {id}"));
        }
        let wanted = (!value.is_empty()).then_some(value);
        self.use_translation(wanted)?;
        self.store.options.translation = wanted.map(str::to_string);
        self.store.store_options();
        Ok(())
    }

    fn gallery(&mut self) -> Vec<GalleryEntry> {
        let seen = &self.store.record.pictures;
        (extras::gallery().iter())
            .map(|names| GalleryEntry {
                variants: names.iter().map(|n| seen.contains(n)).collect(),
            })
            .collect()
    }

    /// The first picture of the entry seen, or its first.
    fn gallery_thumbnail(&mut self, index: usize) -> Option<Arc<Sprite>> {
        let entries = extras::gallery();
        let names = entries.get(index)?;
        let seen = &self.store.record.pictures;
        let name = names
            .iter()
            .find(|n| seen.contains(*n))
            .unwrap_or(&names[0]);
        self.staff_picture(name)
    }

    fn gallery_picture(&mut self, index: usize, variant: usize) -> Option<Arc<Sprite>> {
        let entries = extras::gallery();
        self.staff_picture(entries.get(index)?.get(variant)?)
    }

    fn tracks(&mut self) -> Vec<Track> {
        (TRACKS.iter())
            .map(|(name, _)| Track {
                title: name.to_string(),
                heard: self.store.record.tracks.contains(*name),
            })
            .collect()
    }

    fn track(&mut self, index: usize) -> Option<Arc<Clip>> {
        let (name, looping) = TRACKS.get(index)?;
        self.music_clip(name, *looping)
    }

    /// Each ending's staff roll, then each movie, once seen.
    fn scenes(&mut self) -> Vec<ReplayScene> {
        let record = &self.store.record;
        let mut scenes: Vec<ReplayScene> = (1..=ENDINGS)
            .map(|k| ReplayScene {
                id: Replay::Ending(k).id(),
                title: k.to_string(),
                group: "エンディング".into(),
                unlocked: record.endings.contains(&k),
            })
            .collect();
        scenes.extend(
            extras::movies(self.flow.module())
                .into_iter()
                .map(|m| ReplayScene {
                    id: Replay::Movie(m.name.clone()).id(),
                    unlocked: record.movies.contains(&m.name.to_lowercase()),
                    title: m.name,
                    group: "ムービー".into(),
                }),
        );
        scenes
    }

    /// An ending's `Fin<k>`; a movie's picture two seconds in.
    fn scene_thumbnail(&mut self, index: usize) -> Option<Arc<Sprite>> {
        let id = self.scenes().get(index)?.id.clone();
        match Replay::from_id(&id, self.flow.module())? {
            Replay::Ending(k) => self.staff_picture(&format!("fin{k}")),
            Replay::Movie(name) => {
                let mut movie = Movie::open(&self.root, &format!("{MOVIES}/{name}.avi")).ok()?;
                let frames = MOVIE_THUMBNAIL_MS * FPS as u64 / 1000;
                movie.start(None, CHANNEL_MOVIE, 0, 0);
                movie.advance(None, CHANNEL_MOVIE, frames);
                movie.picture().cloned().map(Arc::new)
            }
        }
    }
}

#[cfg(test)]
mod tests;

/// What the module's code names besides its tables (FORMATS "What the
/// game names"), as pack paths; music without its intro.
pub fn code_names() -> Vec<String> {
    let mut out: Vec<String> = [
        LOGO,
        GAME_OVER,
        "GRAPHIC/timeover.CHR",
        FRAME,
        SCENE_MASK,
        FIRST_SCENE_MASK,
        hud::QUESTION_FRAME,
        hud::ANSWER_FRAME,
        hud::RIGHT_MARK,
        hud::WRONG_MARK,
        hud::TOPBAR,
        hud::TOPBAR_SHEET,
        hud::CHIP_SHEET,
        hud::CLICK_MAP,
        "SOUND/SE/001.ogg",
        "SOUND/SE/031.ogg",
        "SOUND/SE/032.ogg",
        "QUIZ/DATA.INI",
        "GRAPHIC/EVT/KRO.CGD",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for screen in ["TITLE", "CONTINUE"] {
        for ext in ["CGD", "TEXB", "CMAP"] {
            out.push(format!("GRAPHIC/{screen}/{screen}.{ext}"));
        }
    }
    for music in ["opening", "continue", "gameover", "ending_short"] {
        out.push(format!("SOUND/BGM/{music}.ogg"));
    }
    for n in 1..=14 {
        out.push(format!("GRAPHIC/EVT/ED{n:02}.CGD"));
    }
    for k in 1..=8 {
        for suffix in ["", "a", "b"] {
            out.push(format!("GRAPHIC/EVT/Fin{k}{suffix}.CGD"));
        }
    }
    out
}

/// What the stage tables of `module` name, as pack paths; music without
/// its intro, movies as `MOVIE/<name>.avi`.
pub fn named_files(module: &GameModule) -> Vec<String> {
    let mut out = Vec::new();
    let scene = |out: &mut Vec<String>, s: &Scene| {
        if let Some(n) = &s.sprite {
            out.push(format!("GRAPHIC/CHR/{n}.CHR"));
        }
        if let Some(n) = &s.background {
            out.push(format!("GRAPHIC/BG/{n}.BGD"));
        }
        for l in &s.lines {
            if let Some(v) = &l.voice {
                out.push(format!("SOUND/VOICE/{v}.ogg"));
            }
            if let Some(n) = l.sound {
                out.push(format!("SOUND/SE/{n:03}.ogg"));
            }
        }
    };
    for stage in &module.stages {
        if let Some(n) = &stage.background {
            out.push(format!("GRAPHIC/BG/{n}.BGD"));
        }
        for command in &stage.commands {
            match command {
                Command::Music { name, .. } => out.push(format!("SOUND/BGM/{name}.ogg")),
                Command::Scene { scene: s, .. } => scene(&mut out, s),
                Command::Voice(name) => out.push(format!("SOUND/VOICE/{name}.ogg")),
                Command::Movie(name) => out.push(format!("{MOVIES}/{name}.avi")),
                Command::BossMovie { name, sound } => {
                    out.push(format!("{MOVIES}/{name}.avi"));
                    out.extend(sound.map(|n| format!("SOUND/SE/{n:03}.ogg")));
                }
                Command::Battle(b) => {
                    out.push(format!("GRAPHIC/MANPU/{}.MANP", b.enemy));
                    out.extend(b.shadow_sprite().map(|s| format!("GRAPHIC/CHR/{s}.CHR")));
                    out.extend(
                        b.voices
                            .iter()
                            .flatten()
                            .map(|v| format!("SOUND/VOICE/{v}.ogg")),
                    );
                    out.extend(
                        b.sounds
                            .iter()
                            .flatten()
                            .map(|n| format!("SOUND/SE/{n:03}.ogg")),
                    );
                }
            }
        }
        if let Some(s) = &stage.time_over_scene {
            scene(&mut out, s);
        }
    }
    out
}
