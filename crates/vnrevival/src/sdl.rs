//! The SDL2 frontend: a window that shows the interface scaled to fit
//! (letterboxed, keeping the aspect ratio), an audio device fed by the
//! mixer, and input translated to canvas coordinates.
//!
//! Game logic runs at a fixed [`FPS`]; drawing happens once per display
//! refresh with vsync. Alt+Enter toggles full screen.
//!
//! Text input (with the system's input method, for Japanese) is on only
//! while the interface asks for it ([`Shell::text_input`]), so that the
//! input method does not take the keys of the game.

use std::sync::Arc;
use std::time::{Duration, Instant};

use sdl2::audio::{AudioCallback, AudioSpecDesired};
use sdl2::event::Event;
use sdl2::keyboard::{Keycode, Mod};
use sdl2::mouse::{Cursor, MouseButton as SdlButton, SystemCursor};
use sdl2::pixels::PixelFormatEnum;
use sdl2::render::{BlendMode, ScaleMode, Texture};
use sdl2::video::{FullscreenType, Window};
use vnr_core::app::Frame;
use vnr_core::audio::SAMPLE_RATE;
use vnr_core::shell::Shell;
use vnr_core::ui::Rect;
use vnr_core::upscale::Upscaler;
use vnr_core::{App, Canvas, FPS, Flow, InputEvent, Key, Mixer, MouseButton, Pointer};

/// Most logic frames run back to back when the window falls behind (for
/// example while it is being dragged); after that, time is dropped.
const MAX_CATCH_UP: u32 = 4;

struct Feed(Mixer);

impl AudioCallback for Feed {
    type Channel = i16;

    fn callback(&mut self, out: &mut [i16]) {
        self.0.mix(out);
    }
}

fn key(code: Keycode) -> Option<Key> {
    Some(match code {
        Keycode::RETURN | Keycode::KP_ENTER => Key::Enter,
        Keycode::SPACE => Key::Space,
        Keycode::ESCAPE => Key::Escape,
        Keycode::LCTRL | Keycode::RCTRL => Key::Control,
        Keycode::UP => Key::Up,
        Keycode::DOWN => Key::Down,
        Keycode::LEFT => Key::Left,
        Keycode::RIGHT => Key::Right,
        Keycode::PAGEUP => Key::PageUp,
        Keycode::PAGEDOWN => Key::PageDown,
        Keycode::BACKSPACE => Key::Backspace,
        Keycode::F1 => Key::F(1),
        Keycode::F2 => Key::F(2),
        Keycode::F3 => Key::F(3),
        Keycode::F4 => Key::F(4),
        Keycode::F5 => Key::F(5),
        Keycode::F6 => Key::F(6),
        Keycode::F7 => Key::F(7),
        Keycode::F8 => Key::F(8),
        Keycode::F9 => Key::F(9),
        Keycode::F10 => Key::F(10),
        Keycode::F11 => Key::F(11),
        Keycode::F12 => Key::F(12),
        Keycode::KP_0 => Key::Char('0'),
        Keycode::KP_1 => Key::Char('1'),
        Keycode::KP_2 => Key::Char('2'),
        Keycode::KP_3 => Key::Char('3'),
        Keycode::KP_4 => Key::Char('4'),
        Keycode::KP_5 => Key::Char('5'),
        Keycode::KP_6 => Key::Char('6'),
        Keycode::KP_7 => Key::Char('7'),
        Keycode::KP_8 => Key::Char('8'),
        Keycode::KP_9 => Key::Char('9'),
        _ => {
            let c = u8::try_from(code.into_i32()).ok()?;
            return (c.is_ascii_lowercase() || c.is_ascii_digit())
                .then_some(Key::Char(char::from(c)));
        }
    })
}

fn button(b: SdlButton) -> Option<MouseButton> {
    match b {
        SdlButton::Left => Some(MouseButton::Left),
        SdlButton::Right => Some(MouseButton::Right),
        SdlButton::Middle => Some(MouseButton::Middle),
        _ => None,
    }
}

/// The place of a pressed key (not a repeat), with Shift.
fn position(event: &Event) -> Option<InputEvent> {
    match *event {
        Event::KeyDown {
            scancode: Some(code),
            keymod,
            repeat: false,
            ..
        } => Some(InputEvent::KeyPosition {
            code: u16::try_from(code as i32).ok()?,
            shift: keymod.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD),
        }),
        _ => None,
    }
}

/// Translates an SDL event. Mouse coordinates are already in canvas
/// pixels because the renderer has a logical size.
fn translate(event: &Event) -> Option<InputEvent> {
    match event {
        Event::TextInput { text, .. } => return Some(InputEvent::Text(text.clone())),
        Event::TextEditing { text, .. } => return Some(InputEvent::Composition(text.clone())),
        _ => {}
    }
    Some(match *event {
        Event::KeyDown {
            keycode: Some(code),
            repeat: false,
            ..
        } => InputEvent::KeyDown(key(code)?),
        Event::KeyUp {
            keycode: Some(code),
            ..
        } => InputEvent::KeyUp(key(code)?),
        Event::MouseMotion { x, y, .. } => InputEvent::MouseMove { x, y },
        Event::MouseButtonDown {
            mouse_btn, x, y, ..
        } => InputEvent::MouseDown {
            button: button(mouse_btn)?,
            x,
            y,
        },
        Event::MouseButtonUp {
            mouse_btn, x, y, ..
        } => InputEvent::MouseUp {
            button: button(mouse_btn)?,
            x,
            y,
        },
        Event::MouseWheel { y, .. } if y != 0 => InputEvent::Wheel(y),
        _ => return None,
    })
}

/// `r`, in canvas pixels, in window coordinates (the canvas is scaled to
/// fit the window, centred).
fn to_window(window: &Window, (width, height): (u32, u32), r: Rect) -> sdl2::rect::Rect {
    let (ww, wh) = window.size();
    let scale = f64::min(
        f64::from(ww) / f64::from(width),
        f64::from(wh) / f64::from(height),
    );
    let ox = (f64::from(ww) - f64::from(width) * scale) / 2.0;
    let oy = (f64::from(wh) - f64::from(height) * scale) / 2.0;
    sdl2::rect::Rect::new(
        (ox + f64::from(r.x) * scale) as i32,
        (oy + f64::from(r.y) * scale) as i32,
        (f64::from(r.w) * scale).max(1.0) as u32,
        (f64::from(r.h) * scale).max(1.0) as u32,
    )
}

/// The interface is drawn at most this many times its own size
/// (2560 × 1440); larger windows stretch that.
const MAX_UI_SCALE: f64 = 2.0;

/// Size of the canvas the interface (of `ui` size) is drawn on for a
/// window of `out` real pixels: the size it takes on screen, up to
/// [`MAX_UI_SCALE`]. Also whether that is its real size on screen.
fn ui_canvas_size(out: (u32, u32), ui: (u32, u32)) -> ((u32, u32), bool) {
    let fit = f64::min(
        f64::from(out.0) / f64::from(ui.0),
        f64::from(out.1) / f64::from(ui.1),
    );
    let scale = fit.min(MAX_UI_SCALE);
    let size = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
    ((size(ui.0), size(ui.1)), fit <= MAX_UI_SCALE)
}

/// VNRevival's icon, for the title bar and the task bar.
const ICON_PNG: &[u8] = include_bytes!("../../../assets/icon/vnrevival-256.png");

/// Gives the window VNRevival's icon. A window without it still works,
/// so a failure is ignored.
fn set_icon(window: &mut Window) {
    let decoder = png::Decoder::new(std::io::Cursor::new(ICON_PNG));
    let Ok(mut reader) = decoder.read_info() else {
        return;
    };
    let Some(size) = reader.output_buffer_size() else {
        return;
    };
    let mut pixels = vec![0; size];
    let Ok(info) = reader.next_frame(&mut pixels) else {
        return;
    };
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return;
    }
    if let Ok(surface) = sdl2::surface::Surface::from_data(
        &mut pixels,
        info.width,
        info.height,
        info.line_size as u32,
        PixelFormatEnum::RGBA32,
    ) {
        window.set_icon(surface);
    }
}

/// A game's own mouse pointer as an SDL cursor; `None` if SDL does not
/// take it (the system's arrow stays).
fn make_cursor(pointer: &Pointer) -> Option<Cursor> {
    let sprite = &pointer.sprite;
    let mut pixels = sprite.pixels.clone();
    let surface = sdl2::surface::Surface::from_data(
        &mut pixels,
        sprite.width,
        sprite.height,
        sprite.width * 4,
        PixelFormatEnum::RGBA32,
    )
    .ok()?;
    Cursor::from_surface(surface, pointer.hot.0 as i32, pointer.hot.1 as i32).ok()
}

/// Opens a window and runs `app` until it quits or the window is closed.
pub fn run(app: &mut Shell, mixer: &Mixer, scale: u32) -> Result<(), String> {
    let sdl = sdl2::init()?;
    let video = sdl.video()?;
    let (width, height) = app.resolution();
    // Smooth scaling; must be set before the texture is created.
    sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "linear");
    // The input method draws its own composition and candidate windows.
    sdl2::hint::set("SDL_IME_SHOW_UI", "1");
    let text_input = video.text_input();
    // SDL starts with text input on.
    text_input.stop();
    let mut typing: Option<Rect> = None;

    let mut title = app.title();
    let mut window = video
        .window(&title, width * scale, height * scale)
        .position_centered()
        .resizable()
        .allow_highdpi()
        .build()
        .map_err(|e| e.to_string())?;
    set_icon(&mut window);
    let mut screen = window
        .into_canvas()
        .present_vsync()
        .build()
        .map_err(|e| e.to_string())?;
    screen
        .set_logical_size(width, height)
        .map_err(|e| e.to_string())?;
    let textures = screen.texture_creator();
    // The interface, drawn at the window's resolution; made to measure
    // once something is drawn.
    let mut texture: Option<Texture> = None;
    app.support_game_layer();
    let mut upscaler = Upscaler::new();
    let mut game_texture: Option<Texture> = None;

    // Audio is optional: without a device the game still runs silently.
    let audio_device = sdl.audio().and_then(|audio| {
        let desired = AudioSpecDesired {
            freq: Some(SAMPLE_RATE as i32),
            channels: Some(2),
            samples: Some(1024),
        };
        audio.open_playback(None, &desired, |_| Feed(mixer.clone()))
    });
    match &audio_device {
        Ok(device) => device.resume(),
        Err(e) => eprintln!("audio disabled: {e}"),
    }

    let mut events = sdl.event_pump()?;
    // The canvas the interface is drawn on, in real pixels (the shell
    // draws in interface pixels and scales). `drawn` is false for a new
    // canvas until the shell draws on it.
    let mut canvas = Canvas::new(width, height);
    let mut drawn = false;
    // A picture was drawn that the texture does not have yet.
    let mut fresh = false;
    let step = Duration::from_secs(1) / FPS;
    let mut next = Instant::now();
    let mut number = 0u64;
    let mut pending = Vec::new();
    // The game's own pointer shown, and its cursor (kept alive while it
    // is shown); the system's arrow otherwise.
    let arrow = Cursor::from_system(SystemCursor::Arrow).ok();
    let mut pointer: Option<Arc<Pointer>> = None;
    let mut _cursor: Option<Cursor>;
    // Whether the game hides the pointer (shown at start).
    let mouse = sdl.mouse();
    let mut hidden = false;

    'main: loop {
        for event in events.poll_iter() {
            match event {
                Event::Quit { .. } => break 'main,
                Event::KeyDown {
                    keycode: Some(Keycode::RETURN),
                    keymod,
                    repeat: false,
                    ..
                } if keymod.intersects(Mod::LALTMOD | Mod::RALTMOD) => {
                    let window = screen.window_mut();
                    let mode = match window.fullscreen_state() {
                        FullscreenType::Off => FullscreenType::Desktop,
                        _ => FullscreenType::Off,
                    };
                    window.set_fullscreen(mode)?;
                }
                other => {
                    pending.extend(position(&other));
                    pending.extend(translate(&other));
                }
            }
        }

        if let Some(request) = app.take_window_request() {
            let mode = if request.fullscreen {
                FullscreenType::Desktop
            } else {
                FullscreenType::Off
            };
            screen.window_mut().set_fullscreen(mode)?;
        }

        // Follow the window's size (a resize, full screen, another
        // monitor).
        let (size, actual) = ui_canvas_size(screen.output_size()?, (width, height));
        if size != (canvas.width(), canvas.height()) {
            canvas = Canvas::new(size.0, size.1);
            drawn = false;
        }

        // The logic frames due, all run now; only the last one draws, as
        // only it is shown.
        let now = Instant::now();
        let due = if now < next {
            0
        } else {
            let behind = (now - next).as_nanos() / step.as_nanos();
            u32::try_from(behind).map_or(MAX_CATCH_UP, |b| (b + 1).min(MAX_CATCH_UP))
        };
        for ran in 0..due {
            if ran + 1 < due {
                app.skip_drawing();
            }
            let input = std::mem::take(&mut pending);
            let mut frame = Frame {
                number,
                input: &input,
                canvas: &mut canvas,
                mixer,
            };
            if app.update(&mut frame) == Flow::Quit {
                break 'main;
            }
            let wanted = app.title();
            if wanted != title {
                // A title with a NUL byte is left as it was.
                let _ = screen.window_mut().set_title(&wanted);
                title = wanted;
            }
            number += 1;
            next += step;
        }
        if due > 0 {
            drawn = true;
            fresh = true;
        }
        if due == MAX_CATCH_UP && Instant::now() >= next {
            next = Instant::now() + step;
        }

        let wanted = app.pointer();
        let same = match (&wanted, &pointer) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            let made = wanted.as_deref().and_then(make_cursor);
            match (&made, &arrow) {
                (Some(c), _) | (None, Some(c)) => c.set(),
                (None, None) => {}
            }
            _cursor = made;
            pointer = wanted;
        }
        let wanted = app.hides_pointer();
        if wanted != hidden {
            mouse.show_cursor(!wanted);
            hidden = wanted;
        }

        let wanted = app.text_input();
        if wanted != typing {
            match wanted {
                Some(r) => {
                    text_input.set_rect(to_window(screen.window(), (width, height), r));
                    if typing.is_none() {
                        text_input.start();
                    }
                }
                None => text_input.stop(),
            }
            typing = wanted;
        }

        // Until the new canvas is drawn on, the old picture stays; it is
        // sent to the graphics card once per new picture, not once per
        // refresh of the display.
        if drawn && std::mem::take(&mut fresh) {
            let (cw, ch) = (canvas.width(), canvas.height());
            let fits = texture.as_ref().is_some_and(|t| {
                let q = t.query();
                (q.width, q.height) == (cw, ch)
            });
            if !fits {
                let mut t = textures
                    .create_texture_streaming(PixelFormatEnum::RGBA32, cw, ch)
                    .map_err(|e| e.to_string())?;
                // The interface has a transparent hole where the upscaled
                // game shows through (see Shell::game_layer).
                t.set_blend_mode(BlendMode::BLEND);
                texture = Some(t);
            }
            if let Some(t) = texture.as_mut() {
                // At its real size, sampled pixel for pixel; past the
                // largest size, stretched smoothly.
                t.set_scale_mode(if actual {
                    ScaleMode::Nearest
                } else {
                    ScaleMode::Linear
                });
                t.update(None, canvas.rgba(), cw as usize * 4)
                    .map_err(|e| e.to_string())?;
            }
        }
        screen.clear();
        if let Some((game, v)) = app.game_layer() {
            // The game's rectangle in real pixels of the window (the
            // interface is scaled to fit it, high-DPI included).
            let (out_w, out_h) = screen.output_size()?;
            let scale = f64::min(
                f64::from(out_w) / f64::from(width),
                f64::from(out_h) / f64::from(height),
            );
            let tw = ((f64::from(v.w) * scale).round() as u32).max(1);
            let th = ((f64::from(v.h) * scale).round() as u32).max(1);
            let mut rows = upscaler.update(game, tw, th, app.settings().upscale);
            let fits = game_texture.as_ref().is_some_and(|t| {
                let q = t.query();
                (q.width, q.height) == (tw, th)
            });
            if !fits {
                let mut t = textures
                    .create_texture_streaming(PixelFormatEnum::RGBA32, tw, th)
                    .map_err(|e| e.to_string())?;
                // Already at its size on screen: no further smoothing.
                t.set_scale_mode(ScaleMode::Nearest);
                game_texture = Some(t);
                rows = Some(0..th);
            }
            if let Some(t) = game_texture.as_mut() {
                if let Some(rows) = rows.filter(|r| !r.is_empty()) {
                    let stride = tw as usize * 4;
                    let band =
                        sdl2::rect::Rect::new(0, rows.start as i32, tw, rows.end - rows.start);
                    let pixels = &upscaler.pixels()
                        [rows.start as usize * stride..rows.end as usize * stride];
                    t.update(band, pixels, stride).map_err(|e| e.to_string())?;
                }
                screen.copy(t, None, sdl2::rect::Rect::new(v.x, v.y, v.w, v.h))?;
            }
        }
        if let Some(t) = &texture {
            screen.copy(t, None, None)?;
        }
        screen.present();

        // Without vsync (some drivers ignore it) avoid spinning.
        let now = Instant::now();
        if now < next {
            std::thread::sleep((next - now).min(step));
        }
    }
    mixer.stop_all();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interface_canvas_follows_the_window_up_to_1440p() {
        let ui = (1280, 720);
        assert_eq!(ui_canvas_size((1280, 720), ui), ((1280, 720), true));
        assert_eq!(ui_canvas_size((1920, 1080), ui), ((1920, 1080), true));
        // Letterboxed: the height decides.
        assert_eq!(ui_canvas_size((1920, 1200), ui), ((1920, 1080), true));
        assert_eq!(ui_canvas_size((2560, 1440), ui), ((2560, 1440), true));
        assert_eq!(ui_canvas_size((3840, 2160), ui), ((2560, 1440), false));
        assert_eq!(ui_canvas_size((640, 360), ui), ((640, 360), true));
    }
}
