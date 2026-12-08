mod app;
mod color;
mod config;
mod graphics;
mod greetd;
mod sessions;
mod ui;
mod wayland;

use std::path::Path;
use std::time::{Duration, Instant};

use app::{App, Key};
use clap::Parser;
use config::Config;
use graphics::effects::{Effect, ParticleEffect};
use graphics::Renderer;
use smithay_client_toolkit::seat::keyboard::Keysym;

#[derive(Parser, Debug)]
#[command(name = "kylisi-dm")]
#[command(about = "Wayland-native display manager for Hyprland and niri")]
struct Args {
    /// Run in demo mode (no greetd required)
    #[arg(long)]
    demo: bool,

    /// Config file path
    #[arg(short, long)]
    config: Option<String>,

    /// List detected sessions and exit
    #[arg(long)]
    list_sessions: bool,

    /// Test greetd connection and exit
    #[arg(long)]
    test_greetd: bool,

    /// Render one frame to a PPM file and exit (needs no compositor)
    #[arg(long, value_name = "PATH")]
    screenshot: Option<String>,

    /// Size to use with --screenshot, as WIDTHxHEIGHT
    #[arg(long, default_value = "1280x720")]
    size: String,

    /// Type this text into the active field before --screenshot (development aid)
    #[arg(long, value_name = "TEXT")]
    r#type: Option<String>,
}

fn main() {
    env_logger::init();
    let args = Args::parse();

    log::info!("KyLisi-DM starting...");

    let config = match Config::load(args.config.as_deref()) {
        Ok(c) => c,
        Err(e) => {
            // A missing or broken config is a fatal setup problem: continuing
            // with defaults would log the user in differently than configured.
            log::error!("Config error: {}", e);
            eprintln!("kylisi-dm: {}", e);
            std::process::exit(1);
        }
    };

    if args.list_sessions {
        let detected_sessions = sessions::detect_sessions(&config);
        println!("Detected sessions:");
        for session in &detected_sessions {
            println!("  - {} ({}), {:?}", session.name, session.command, session.kind);
        }
        return;
    }

    if args.test_greetd {
        match greetd::GreetdClient::connect(config.advanced.greetd_socket.as_deref()) {
            Ok(_) => println!("Successfully connected to greetd"),
            Err(e) => {
                println!("Failed to connect to greetd: {}", e);
                std::process::exit(1);
            }
        }
        return;
    }

    let detected_sessions = sessions::detect_sessions(&config);
    log::info!("Found {} sessions", detected_sessions.len());
    if detected_sessions.is_empty() {
        log::warn!("No sessions detected; the session picker will be empty");
    }

    if let Some(path) = args.screenshot.as_deref() {
        if let Err(e) = screenshot(&config, detected_sessions, path, &args.size, args.r#type.as_deref()) {
            eprintln!("kylisi-dm: {}", e);
            std::process::exit(1);
        }
        return;
    }

    let mut app = App::new(config.clone(), detected_sessions, args.demo);

    if let Err(e) = app.init() {
        if args.demo {
            log::warn!("Demo mode: ignoring init error: {}", e);
        } else {
            log::error!("Failed to initialize: {}", e);
            std::process::exit(1);
        }
    }

    if args.demo {
        app.run_demo();
        log::info!("KyLisi-DM demo finished in state {:?}", app.state);
        return;
    }

    if let Err(e) = run_greeter(app, &config) {
        log::error!("{}", e);
        eprintln!("kylisi-dm: {}", e);
        std::process::exit(1);
    }

    log::info!("KyLisi-DM exiting");
}

/// Animation frame budget. The particle background is the only thing that needs
/// to redraw without input, and it does not need to run at the compositor's
/// refresh rate.
const FRAME_INTERVAL: Duration = Duration::from_millis(33);

/// The greeter proper: a window, a render loop and keyboard input.
fn run_greeter(mut app: App, config: &Config) -> Result<(), Box<dyn std::error::Error>> {
    let font = load_font(&config.ui.font)?;
    let mut renderer = Renderer::headless(&font)?;
    let mut client = wayland::Client::connect("KyLisi-DM", "kylisi-dm")?;

    let (width, height) = (client.state.width, client.state.height);
    let mut particles = ParticleEffect::new(width, height);
    let mut last_frame = Instant::now();
    let mut rendered_size = (0u32, 0u32);

    let animate_background = config.visuals.background == config::BackgroundMode::Effect;
    let mut next_frame = Instant::now();

    while client.state.running && app.is_running() {
        // Paint on a fixed schedule. Without this the loop redraws as fast as
        // the compositor answers frame callbacks, which pegged a core.
        let now = Instant::now();
        if client.state.configured && (client.state.needs_redraw || animate_background) && now >= next_frame
        {
            let (width, height) = (client.state.width, client.state.height);
            if (width, height) != rendered_size {
                particles.resize(width, height);
                rendered_size = (width, height);
            }

            let scene = ui::build(
                &app,
                config,
                width,
                height,
                &clock_text(config),
                &particles.particle_data(),
            );
            let pixels = renderer.render_to_pixels(&scene, width, height);
            client.present(&pixels, width, height)?;
            client.state.needs_redraw = false;
            next_frame = Instant::now() + FRAME_INTERVAL;
        }

        // Wait for input until the next frame is due (or indefinitely when
        // nothing needs to redraw).
        let timeout = if animate_background {
            next_frame.saturating_duration_since(Instant::now())
        } else {
            Duration::from_secs(60)
        };
        client.wait(timeout)?;

        let mut dirty = false;
        for press in client.drain_keys() {
            if let Some(key) = map_key(press.keysym, press.text.as_deref(), press.ctrl) {
                app.handle_key(key);
                dirty = true;
            }
        }
        client.state.needs_redraw |= dirty;

        // Runs the greetd state machine. Blocking, but only for the duration of
        // one authentication attempt.
        let before = app.state.clone();
        app.update();
        if app.state != before {
            client.state.needs_redraw = true;
        }

        if !app.is_running() {
            break;
        }

        let now = Instant::now();
        let dt = now.duration_since(last_frame).as_secs_f32().min(0.1);
        last_frame = now;
        app.animate(dt);
        if animate_background {
            particles.update(dt);
        }
    }

    Ok(())
}

/// Render a single frame without a compositor, for development.
fn screenshot(
    config: &Config,
    sessions: Vec<sessions::Session>,
    path: &str,
    size: &str,
    typed: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let (width, height) = parse_size(size)?;

    let font = load_font(&config.ui.font)?;
    let mut renderer = Renderer::headless(&font)?;

    let mut app = App::new(config.clone(), sessions, true);
    app.init()?;

    // Let the caller drive the UI into a particular state for the capture.
    if let Some(text) = typed {
        for c in text.chars() {
            app.handle_key(Key::Char(c));
        }
    }

    let mut particles = ParticleEffect::new(width, height);
    // Run the effect for a moment so the frame has particles in it.
    particles.update(1.0);

    let scene = ui::build(
        &app,
        config,
        width,
        height,
        &clock_text(config),
        &particles.particle_data(),
    );
    let pixels = renderer.render_to_pixels(&scene, width, height);
    graphics::write_ppm(path, &pixels, width, height)?;
    println!("Wrote {} ({}x{})", path, width, height);
    Ok(())
}

fn parse_size(size: &str) -> Result<(u32, u32), String> {
    let (w, h) = size
        .split_once('x')
        .ok_or_else(|| format!("invalid size {:?}, expected WIDTHxHEIGHT", size))?;
    let width = w.trim().parse::<u32>().map_err(|e| e.to_string())?;
    let height = h.trim().parse::<u32>().map_err(|e| e.to_string())?;
    if width == 0 || height == 0 {
        return Err("size must be non-zero".to_string());
    }
    Ok((width, height))
}

fn clock_text(config: &Config) -> ui::Now {
    let now = chrono::Local::now();
    ui::Now {
        date: if config.ui.show_date {
            now.format(&config.ui.date_format).to_string()
        } else {
            String::new()
        },
        time: if config.ui.show_clock {
            now.format(&config.ui.clock_format).to_string()
        } else {
            String::new()
        },
    }
}

/// Map a Wayland keysym onto an application key.
fn map_key(keysym: Keysym, text: Option<&str>, ctrl: bool) -> Option<Key> {
    let key = match keysym.raw() {
        0xff0d | 0xff8d => Key::Enter,     // Return, KP_Enter
        0xff08 => Key::Backspace,
        0xffff => Key::Delete,
        0xff09 => Key::Tab,
        0xff1b => Key::Escape,
        0xff52 => Key::Up,
        0xff54 => Key::Down,
        0xff51 => Key::Left,
        0xff53 => Key::Right,
        0xff50 => Key::Home,
        0xff57 => Key::End,
        0x0075 if ctrl => Key::Clear, // Ctrl+U
        _ => return text.and_then(|t| t.chars().next()).map(Key::Char),
    };
    Some(key)
}

/// Find a font file for the configured family.
fn load_font(name: &str) -> Result<Vec<u8>, String> {
    if Path::new(name).is_file() {
        return std::fs::read(name).map_err(|e| format!("failed to read font: {}", e));
    }

    if let Ok(output) = std::process::Command::new("fc-match")
        .args(["-f", "%{file}", name])
        .output()
    {
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if Path::new(&path).is_file() {
            log::info!("Using font {} for {:?}", path, name);
            return std::fs::read(&path).map_err(|e| format!("failed to read font: {}", e));
        }
    }

    // Last resort: any TrueType font on the system.
    for entry in walkdir::WalkDir::new("/usr/share/fonts")
        .max_depth(4)
        .into_iter()
        .flatten()
    {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "ttf" || e == "otf") {
            log::warn!("Font {:?} not found, falling back to {}", name, path.display());
            return std::fs::read(path).map_err(|e| format!("failed to read font: {}", e));
        }
    }

    Err(format!("no usable font found for {:?}", name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_map_to_application_actions() {
        assert_eq!(map_key(Keysym::new(0xff0d), None, false), Some(Key::Enter));
        assert_eq!(map_key(Keysym::new(0xff08), None, false), Some(Key::Backspace));
        assert_eq!(map_key(Keysym::new(0xff1b), None, false), Some(Key::Escape));
        assert_eq!(map_key(Keysym::new(0xff52), None, false), Some(Key::Up));
        assert_eq!(map_key(Keysym::new(0x0075), Some("u"), true), Some(Key::Clear));
    }

    #[test]
    fn printable_keys_come_from_text() {
        assert_eq!(
            map_key(Keysym::new(0x0061), Some("a"), false),
            Some(Key::Char('a'))
        );
        // Dead keys and modifiers have no text and are ignored.
        assert_eq!(map_key(Keysym::new(0xffe3), None, false), None);
    }

    #[test]
    fn sizes_parse_strictly() {
        assert_eq!(parse_size("800x600").unwrap(), (800, 600));
        assert!(parse_size("800").is_err());
        assert!(parse_size("0x600").is_err());
        assert!(parse_size("axb").is_err());
    }
}
