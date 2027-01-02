//! The player's text settings (D5) and the overlay.

use vnr_core::ui::{Rect, Surface};

use super::*;

/// As an overlay, the screen comes without its text, and the overlay
/// drawn over it pixel for pixel gives the same picture; at twice the
/// size it is where it was.
fn same_with_overlay(game: &mut Game, what: &str) {
    let (w, h) = (WIDTH, HEIGHT);
    game.set_overlay(false);
    let mut whole = Canvas::new(w, h);
    game.draw(&mut whole);
    assert!(game.pen.kept().is_empty());
    game.set_overlay(true);
    let mut screen = Canvas::new(w, h);
    game.draw(&mut screen);
    assert!(!game.pen.kept().is_empty(), "{what}: no text kept");
    let differs = (0..h).any(|y| (0..w).any(|x| screen.pixel(x, y) != whole.pixel(x, y)));
    assert!(differs, "{what}: the text is still in the screen");
    let mut text = Surface::unscaled(&mut screen);
    game.draw_overlay(&mut text);
    let touched = text.touched_real().expect("no overlay");
    for y in 0..h {
        for x in 0..w {
            assert_eq!(screen.pixel(x, y), whole.pixel(x, y), "{what}: ({x}, {y})");
        }
    }
    let mut large = Canvas::new(w * 2, h * 2);
    large.clear(Color::WHITE);
    let mut surface = Surface::unscaled(&mut large);
    let mut text = surface.region(Rect::new(0, 0, w * 2, h * 2), (w, h));
    game.draw_overlay(&mut text);
    let large_touched = text.touched_real().expect("no overlay");
    assert_eq!(large_touched.y / 2, touched.y, "{what}");
    assert!(large_touched.h >= touched.h * 2 - 4, "{what}");
    game.set_overlay(false);
}

/// A scene's line and a question (with ＭＳ ゴシック) go to the overlay.
#[test]
fn the_overlay_writes_the_text_left_out() {
    let Some(mut player) = Player::open() else {
        return;
    };
    assert!(player.until(3, &[], |g| g.movie.is_some()));
    assert!(player.until(5, &[InputEvent::KeyDown(Key::Control)], |g| {
        g.movie.is_none()
    }));
    player.step(&[InputEvent::KeyUp(Key::Control)]);
    assert!(player.until(5 * SECOND, &[], |g| in_line(g, 0) && g.wipe.is_none()));
    same_with_overlay(&mut player.game, "scene");
    // Larger text, then high contrast, in VNRevival's box (screenshots).
    let large = PlayerSettings {
        text_size: 4,
        ..PlayerSettings::default()
    };
    let contrast = PlayerSettings {
        high_contrast: true,
        ..PlayerSettings::default()
    };
    for (settings, name) in [(large, "large-text"), (contrast, "high-contrast")] {
        player.game.apply(&settings);
        player.game.draw(&mut player.canvas);
        player.shoot(name);
    }
    player.game.apply(&PlayerSettings::default());
    assert!(player.answering(60 * SECOND, true, |g| g.asking.is_some()));
    assert!(player.until(SECOND, &[], |g| g.wipe.is_none()));
    same_with_overlay(&mut player.game, "question");
}

/// Larger text leaves the original's box for VNRevival's when a line no
/// longer fits it; high contrast always takes VNRevival's. Every row is
/// on the screen.
#[test]
fn the_text_settings_fit_or_take_a_box_of_their_own() {
    let Some(dir) = game_dir() else {
        return;
    };
    let mut game = Game::new(&dir, String::new()).unwrap();
    let module = game.flow().module().clone();
    let scenes: Vec<&Scene> = module.scenes().collect();
    let framed = |game: &mut Game, settings: &PlayerSettings| {
        game.apply(settings);
        let mut counts = (0, 0);
        for &scene in &scenes {
            for line in 0..scene.lines.len() {
                game.show_line(scene, line);
                let text = game.text.as_ref().unwrap();
                let mut canvas = Canvas::new(WIDTH, HEIGHT);
                let rows = look::place(&mut canvas, &game.look, &text.layout);
                let (_, last, _) = rows.last().copied().unwrap();
                assert!(last + game.look.size <= HEIGHT as f32, "{:?}", text.layout);
                if text.layout.framed {
                    counts.0 += 1;
                } else {
                    counts.1 += 1;
                }
            }
        }
        counts
    };
    let default = PlayerSettings::default();
    assert_eq!(
        framed(&mut game, &default).1,
        0,
        "all in the original's box"
    );
    let large = PlayerSettings {
        text_size: 4,
        ..default.clone()
    };
    let (inside, outside) = framed(&mut game, &large);
    assert!(inside > 0 && outside > 0, "{inside} {outside}");
    let contrast = PlayerSettings {
        high_contrast: true,
        ..default.clone()
    };
    assert_eq!(framed(&mut game, &contrast).0, 0, "all in VNRevival's box");
}
