//! Turning application state into a draw list.
//!
//! This is deliberately free of GPU and font code: given a state, a viewport
//! size and the clock text, it produces a [`Scene`], so the whole layout can be
//! asserted in tests.

use crate::app::{App, AppState};
use crate::config::{BackgroundMode, Config};
use crate::graphics::scene::{Label, Scene};
use crate::ui::{Color, Rect};

/// Clock strings, formatted by the caller so this module stays deterministic.
#[derive(Debug, Clone, Default)]
pub struct Now {
    pub date: String,
    pub time: String,
}

/// Card metrics, in logical pixels at a 720p viewport.
const CARD_WIDTH: f32 = 380.0;
const CARD_PADDING: f32 = 24.0;
const FIELD_HEIGHT: f32 = 44.0;
const FIELD_SPACING: f32 = 18.0;
const LABEL_SIZE: f32 = 12.0;
const FIELD_TEXT_SIZE: f32 = 16.0;
const HINT_SIZE: f32 = 12.0;
const TIME_SIZE: f32 = 46.0;
const DATE_SIZE: f32 = 14.0;

/// Every size above, scaled to the actual viewport so the card fits on small
/// outputs instead of running off the bottom.
#[derive(Debug, Clone, Copy)]
struct Metrics {
    card_width: f32,
    padding: f32,
    field_height: f32,
    field_spacing: f32,
    label: f32,
    field_text: f32,
    hint: f32,
    time: f32,
    date: f32,
}

impl Metrics {
    fn for_viewport(width: u32, height: u32) -> Self {
        let scale = (height as f32 / 720.0)
            .min(width as f32 / 1280.0)
            .clamp(0.6, 1.6);

        Self {
            card_width: CARD_WIDTH * scale,
            padding: CARD_PADDING * scale,
            field_height: FIELD_HEIGHT * scale,
            field_spacing: FIELD_SPACING * scale,
            label: LABEL_SIZE * scale,
            field_text: FIELD_TEXT_SIZE * scale,
            hint: HINT_SIZE * scale,
            time: TIME_SIZE * scale,
            date: DATE_SIZE * scale,
        }
    }
}

const TEXT_PRIMARY: Color = Color::rgba(0.94, 0.94, 0.97, 1.0);
const TEXT_DIM: Color = Color::rgba(0.94, 0.94, 0.97, 0.55);
const FIELD_BACKDROP: Color = Color::rgba(1.0, 1.0, 1.0, 0.06);
const FIELD_BACKDROP_FOCUSED: Color = Color::rgba(1.0, 1.0, 1.0, 0.12);
const CARD_BACKDROP: Color = Color::rgba(0.04, 0.04, 0.07, 0.78);
const ERROR_COLOR: Color = Color::rgba(1.0, 0.42, 0.42, 1.0);

/// Build the frame for `app` at `width` x `height`.
///
/// `particles` are `(x, y, size, alpha)` from the background effect.
pub fn build(
    app: &App,
    config: &Config,
    width: u32,
    height: u32,
    now: &Now,
    particles: &[(f32, f32, f32, f32)],
) -> Scene {
    let (w, h) = (width as f32, height as f32);
    let m = Metrics::for_viewport(width, height);
    let accent =
        Color::from_hex(&config.ui.accent_color).unwrap_or(Color::rgba(0.49, 0.23, 0.93, 1.0));
    let background =
        Color::from_hex(&config.visuals.color).unwrap_or(Color::rgba(0.10, 0.10, 0.18, 1.0));

    let mut scene = Scene::new();
    scene.rect(Rect::new(0.0, 0.0, w, h), background);

    if config.visuals.background == BackgroundMode::Effect {
        for (x, y, size, alpha) in particles {
            scene.rect(
                Rect::new(*x, *y, *size, *size),
                accent.with_alpha(alpha.clamp(0.0, 1.0) * 0.7),
            );
        }
    }

    // Clock, top centre.
    let mut cursor_y = h * 0.14;
    if config.ui.show_date && !now.date.is_empty() {
        scene.label(
            Label::new(now.date.clone(), (w / 2.0, cursor_y), m.date, TEXT_DIM).centered(0.0),
        );
        cursor_y += m.date + 6.0 * m.scale();
    }
    if config.ui.show_clock && !now.time.is_empty() {
        scene.label(
            Label::new(now.time.clone(), (w / 2.0, cursor_y), m.time, TEXT_PRIMARY).centered(0.0),
        );
        cursor_y += m.time + 12.0 * m.scale();
    }

    let show_user_fields = app.state != AppState::SessionSelect;

    // Lay the card out from the same metrics it draws with, so it can never be
    // taller than the space it was given.
    let mut card_height = m.padding * 2.0;
    if show_user_fields {
        card_height += 2.0 * (m.label + 6.0 * m.scale() + m.field_height + m.field_spacing);
    }
    card_height += m.field_height + m.field_spacing;
    if app.error_message.is_some() {
        card_height += m.label + 10.0 * m.scale();
    }
    card_height += m.hint;

    let card_x = (w - m.card_width) / 2.0;
    let card_y = (cursor_y + (h - cursor_y - card_height) / 2.0).max(cursor_y);

    scene.rect(
        Rect::new(card_x, card_y, m.card_width, card_height),
        CARD_BACKDROP,
    );
    // Accent strip down the left edge of the card.
    scene.rect(
        Rect::new(card_x, card_y, 3.0 * m.scale(), card_height),
        accent.with_alpha(0.85),
    );

    let inner_x = card_x + m.padding;
    let inner_width = m.card_width - m.padding * 2.0;
    let mut y = card_y + m.padding;

    if show_user_fields {
        let username_box = FieldBox {
            title: "Username",
            x: inner_x,
            y,
            width: inner_width,
        };
        y = draw_field(&mut scene, &m, &app.username, &username_box, accent);

        let password_box = FieldBox {
            title: "Password",
            x: inner_x,
            y,
            width: inner_width,
        };
        y = draw_field(&mut scene, &m, &app.password, &password_box, accent);
    }

    // Session picker.
    let session_text = match app.selected_session_name() {
        Some(name) => format!("{}  (↑/↓ to change)", name),
        None => "No sessions found".to_string(),
    };
    let session_focused = app.state == AppState::SessionSelect;
    scene.rect(
        Rect::new(inner_x, y, inner_width, m.field_height),
        if session_focused {
            FIELD_BACKDROP_FOCUSED
        } else {
            FIELD_BACKDROP
        },
    );
    let text_offset = ((m.field_height - m.field_text) / 2.0).max(0.0);
    scene.label(
        Label::new(
            session_text,
            (inner_x + 12.0 * m.scale(), y + text_offset),
            m.field_text,
            if session_focused {
                TEXT_PRIMARY
            } else {
                TEXT_DIM
            },
        )
        .clipped(inner_width - 24.0 * m.scale()),
    );
    y += m.field_height + m.field_spacing;

    if let Some(error) = &app.error_message {
        scene.label(
            Label::new(
                error.clone(),
                (inner_x, y),
                m.label,
                if app.error_is_stale {
                    ERROR_COLOR.with_alpha(0.7)
                } else {
                    ERROR_COLOR
                },
            )
            .clipped(inner_width),
        );
        y += m.label + 10.0 * m.scale();
    }

    let hint = match app.state {
        AppState::UserSelect => "type your username  ·  Enter to continue",
        AppState::Password => "type your password  ·  Enter to sign in  ·  Esc to go back",
        AppState::Authenticating => "signing in…",
        AppState::SessionSelect => "↑/↓ choose a session  ·  Enter to start  ·  Esc to go back",
        AppState::Launching => "starting session…",
        AppState::Init | AppState::Exit => "",
    };
    scene.label(
        Label::new(hint, (inner_x, y), m.hint, TEXT_DIM.with_alpha(0.45)).clipped(inner_width),
    );

    scene
}

impl Metrics {
    fn scale(&self) -> f32 {
        self.field_height / FIELD_HEIGHT
    }
}

/// Where a labelled field goes inside the card.
struct FieldBox {
    title: &'static str,
    x: f32,
    y: f32,
    width: f32,
}

fn draw_field(
    scene: &mut Scene,
    m: &Metrics,
    field: &crate::ui::InputField,
    layout: &FieldBox,
    accent: Color,
) -> f32 {
    let FieldBox {
        title,
        x,
        y,
        width,
    } = *layout;
    let scale = m.scale();
    scene.label(Label::new(title, (x, y), m.label, TEXT_DIM));
    let field_y = y + m.label + 6.0 * scale;

    scene.rect(
        Rect::new(x, field_y, width, m.field_height),
        if field.is_focused {
            FIELD_BACKDROP_FOCUSED
        } else {
            FIELD_BACKDROP
        },
    );

    if field.is_focused {
        // Focus ring drawn as thin bars so it does not need rounded corners.
        scene.rect(
            Rect::new(x, field_y, width, 2.0 * scale),
            accent,
        );
        scene.rect(
            Rect::new(x, field_y + m.field_height - 2.0 * scale, width, 2.0 * scale),
            accent.with_alpha(0.5),
        );
    }

    let text_y = field_y + ((m.field_height - m.field_text) / 2.0).max(0.0);
    let text = field.display_text();
    let text_color = if field.is_empty() {
        TEXT_DIM.with_alpha(0.5)
    } else {
        TEXT_PRIMARY
    };
    let text_x = x + 12.0 * scale;
    scene.label(
        Label::new(text.clone(), (text_x, text_y), m.field_text, text_color)
            .clipped_tail(width - (text_x - x) - 8.0 * scale),
    );

    if field.is_focused && field.cursor_visible {
        // One mask glyph per character, so the caret is placed by character
        // count rather than by byte length.
        let advance = text.chars().take(field.cursor_pos).count() as f32 * 8.5 * scale;
        scene.rect(
            Rect::new(
                (x + 12.0 * scale + advance).min(x + width - 4.0),
                text_y,
                1.5 * scale,
                m.field_text + 2.0 * scale,
            ),
            accent,
        );
    }

    field_y + m.field_height + m.field_spacing
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Key;
    use crate::config::UserMode;
    use crate::sessions::{Session, SessionKind};

    fn sessions() -> Vec<Session> {
        vec![
            Session {
                name: "Hyprland".into(),
                command: "Hyprland".into(),
                desktop_names: vec!["Hyprland".into()],
                kind: SessionKind::Wayland,
            },
            Session {
                name: "Sway".into(),
                command: "sway".into(),
                desktop_names: vec!["sway".into()],
                kind: SessionKind::Wayland,
            },
        ]
    }

    fn config(mode: UserMode) -> Config {
        let mut config = Config::default();
        config.general.user_mode = mode;
        config.general.default_user = "dc".into();
        config
    }

    /// Demo app: walks the state machine without greetd.
    fn app(mode: UserMode) -> App {
        let mut app = App::new(config(mode), sessions(), true);
        app.init().unwrap();
        app
    }

    /// Real app, which needs greetd to authenticate but renders the same states.
    fn real_app() -> App {
        let mut app = App::new(config(UserMode::Single), sessions(), false);
        app.select_user("dc".into());
        app
    }

    fn now() -> Now {
        Now {
            date: "Saturday, December 05".into(),
            time: "21:39".into(),
        }
    }

    fn texts(scene: &Scene) -> Vec<&str> {
        scene.labels.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn password_state_masks_what_the_user_typed() {
        let mut app = app(UserMode::Single);
        for c in "hunter2".chars() {
            app.handle_key(Key::Char(c));
        }

        let scene = build(&app, &app.config, 1280, 720, &now(), &[]);
        let labels = texts(&scene);

        assert!(
            !labels.iter().any(|t| t.contains("hunter2")),
            "the plaintext password must never reach the draw list: {:?}",
            labels
        );
        assert!(
            labels.iter().any(|t| t == &"●●●●●●●"),
            "expected one mask per character: {:?}",
            labels
        );
    }

    #[test]
    fn error_messages_reach_the_screen() {
        let mut app = real_app();
        app.handle_key(Key::Enter); // empty password

        let scene = build(&app, &app.config, 1280, 720, &now(), &[]);
        assert!(texts(&scene).iter().any(|t| t.contains("Password required")));

        let error = scene
            .labels
            .iter()
            .find(|l| l.text.contains("Password required"))
            .unwrap();
        assert_eq!(error.color, ERROR_COLOR, "a fresh error is fully opaque");
    }

    #[test]
    fn session_picker_shows_the_selected_session() {
        let mut app = app(UserMode::Single);
        app.handle_key(Key::Char('p'));
        app.handle_key(Key::Enter);
        assert_eq!(app.state, AppState::SessionSelect);

        let scene = build(&app, &app.config, 1280, 720, &now(), &[]);
        assert!(texts(&scene).iter().any(|t| t.contains("Hyprland")));

        let mut app2 = app;
        app2.handle_key(Key::Up);
        let scene = build(&app2, &app2.config, 1280, 720, &now(), &[]);
        assert!(texts(&scene).iter().any(|t| t.contains("Sway")));
    }

    #[test]
    fn the_user_field_is_hidden_once_a_session_is_being_picked() {
        let mut app = app(UserMode::Single);
        app.handle_key(Key::Char('p'));
        app.handle_key(Key::Enter);

        let scene = build(&app, &app.config, 1280, 720, &now(), &[]);
        assert!(!texts(&scene).contains(&"Username"));
        assert!(!texts(&scene).contains(&"Password"));
    }

    #[test]
    fn clock_and_date_come_from_the_caller() {
        let app = app(UserMode::Single);
        let scene = build(&app, &app.config, 1280, 720, &now(), &[]);
        let labels = texts(&scene);
        assert!(labels.contains(&"21:39"));
        assert!(labels.contains(&"Saturday, December 05"));

        let mut config = app.config.clone();
        config.ui.show_clock = false;
        config.ui.show_date = false;
        let scene = build(&app, &config, 1280, 720, &now(), &[]);
        assert!(!texts(&scene).contains(&"21:39"));
    }

    #[test]
    fn particles_are_drawn_only_for_the_effect_background() {
        let app = app(UserMode::Single);
        let particles = [(100.0, 100.0, 4.0, 0.8), (200.0, 300.0, 6.0, 0.5)];

        let scene = build(&app, &app.config, 1280, 720, &now(), &particles);
        // Background + card + accent strip + fields + particles.
        assert!(scene.quads.len() >= 2 + particles.len());

        let mut color_only = app.config.clone();
        color_only.visuals.background = BackgroundMode::Color;
        let without = build(&app, &color_only, 1280, 720, &now(), &particles);
        assert_eq!(
            scene.quads.len(),
            without.quads.len() + particles.len(),
            "particles are the only difference between the two backgrounds"
        );
    }

    #[test]
    fn every_quad_stays_inside_the_viewport() {
        for (w, h) in [(640u32, 360u32), (1280, 720), (1920, 1080)] {
            let app = app(UserMode::Single);
            let scene = build(&app, &app.config, w, h, &now(), &[]);

            for quad in &scene.quads {
                assert!(
                    quad.rect.x >= 0.0
                        && quad.rect.y >= 0.0
                        && quad.rect.x + quad.rect.width <= w as f32 + 0.5
                        && quad.rect.y + quad.rect.height <= h as f32 + 0.5,
                    "quad {:?} escapes the {}x{} viewport",
                    quad.rect,
                    w,
                    h
                );
            }

            for label in &scene.labels {
                assert!(label.pos.1 >= 0.0 && label.pos.1 < h as f32, "{:?}", label);
            }
        }
    }
}
