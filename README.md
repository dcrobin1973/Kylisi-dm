# KyLisi-DM

A Wayland-native display manager for Hyprland and niri.

## Features

- greetd backend for password authentication, with client-side rendering
- Custom wgpu drawing: a scrolling particle background, clock and login card
- TOML configuration
- Auto-detects installed Wayland and X11 sessions
- Configurable user selection (single, list, manual)

Not implemented yet:

- Fingerprint and other non-password PAM prompts (they are reported as
  unsupported instead of silently failing the login)
- Fractional scaling: frames are presented at buffer scale 1, so a HiDPI output
  will be upscaled by the compositor
- Clicking a session in the list (keyboard selection only)

## Dependencies

- greetd
- cage (or any Wayland compositor to host the greeter)
- Rust toolchain
- A font on the system fontconfig can resolve (`fc-match`), or a `.ttf`/`.otf`
  path in `[ui] font`

## Building

```bash
cargo build --release
```

## Installation

1. Install the binary:
```bash
sudo cp target/release/kylisi-dm /usr/local/bin/
```

2. Create greeter user:
```bash
sudo useradd -r -s /usr/bin/nologin greeter
```

3. Create config directory:
```bash
sudo mkdir -p /etc/kylisi-dm
sudo cp config/default.toml /etc/kylisi-dm/config.toml
```

4. Configure greetd (`/etc/greetd/config.toml`):
```toml
[terminal]
vt = 1

[default_session]
command = "cage -s -- kylisi-dm"
user = "greeter"
```

5. Enable greetd:
```bash
sudo systemctl enable greetd.service
```

## Usage

### With greetd (production)

Greetd launches KyLisi-DM on the configured VT; it opens a window and renders the
login card. Keys are handled by the greeter:

| Key | Action |
| --- | --- |
| printable characters | Edit the focused field |
| `Enter` | Continue: pick user, then sign in, then start the session |
| `Tab` / `↑` / `↓` | Change the selected session |
| `Esc` | Clear the field, or go back a step |
| `Ctrl+U` | Clear the focused field |

### Demo mode (development)

Walk the login state machine without greetd or a compositor:
```bash
kylisi-dm --demo
```

### Rendering one frame

`--screenshot` draws a frame offscreen to a PPM file, with no compositor or
greetd involved. Useful for checking the UI after a change:

```bash
kylisi-dm --screenshot /tmp/greeter.ppm --size 1280x720
kylisi-dm --screenshot /tmp/greeter.ppm --size 1280x720 --type hunter2
```

### Command-line options

```
kylisi-dm [OPTIONS]

Options:
  --demo              Run in demo mode (no greetd required)
  -c, --config <PATH> Config file path
  --list-sessions     List detected sessions and exit
  --test-greetd       Test greetd connection and exit
  --screenshot <PATH> Render one frame to a PPM file and exit
  --size <WxH>        Size for --screenshot [default: 1280x720]
  --type <TEXT>       Type into the active field before --screenshot
  -h, --help          Print help
```

## Configuration

See `config/default.toml` for all available options.

Key configuration sections:
- `[general]` - User mode, default user, auto-login
- `[sessions]` - Default session, custom session entries
- `[visuals]` - Background effects, colours, images
- `[ui]` - Clock, date, fonts, accent colour

An explicit `--config` path that does not exist, or a config that fails to parse,
is a hard error: the greeter exits instead of silently using defaults.

## Testing

```bash
cargo test                # 39 unit tests, no display, greetd or GPU needed
cargo clippy --all-targets
scripts/fake-greetd.py &  # stand-in for greetd, logs every request
GREETD_SOCK=/tmp/fake-greetd.sock cargo run
```

`scripts/fake-greetd.py` speaks the greetd wire protocol and prints each request,
which makes the whole login flow testable in a nested compositor.

## How it renders

Frames are drawn with wgpu into an offscreen texture, read back, and handed to
`wl_shm` for presentation. That keeps the drawing code free of raw window
handles and works on any compositor, at the cost of one memory copy per frame.
Text is rasterised with `fontdue` into a single-glyph atlas that is uploaded when
new glyphs appear.

Redraws are paced by a timer at 30 fps while the background animates, and happen
only on input otherwise. Letting frame callbacks drive the loop made the greeter
redraw as fast as the compositor would answer them, which cost a full core.


## License

MIT
