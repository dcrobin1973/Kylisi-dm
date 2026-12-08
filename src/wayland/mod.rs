//! Minimal Wayland client: one xdg-shell window and a keyboard.

use std::sync::mpsc::{channel, Receiver, Sender};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_compositor, delegate_keyboard, delegate_output, delegate_registry, delegate_seat,
    delegate_shm, delegate_xdg_shell, delegate_xdg_window,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers},
        SeatHandler, SeatState,
    },
    shm::{slot::SlotPool, Shm, ShmHandler},
    shell::{
        xdg::{
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
            XdgShell,
        },
        WaylandSurface,
    },
};
use wayland_client::{
    globals::GlobalList,
    protocol::{wl_keyboard, wl_seat, wl_shm, wl_surface},
    Connection, QueueHandle,
};

/// A key press handed to the application.
#[derive(Debug, Clone)]
pub struct KeyPress {
    pub keysym: Keysym,
    pub text: Option<String>,
    pub ctrl: bool,
}

pub struct WaylandState {
    pub registry_state: RegistryState,
    pub compositor_state: CompositorState,
    pub xdg_shell: XdgShell,
    pub shm: Shm,
    pub pool: SlotPool,
    pub output_state: OutputState,
    pub seat_state: SeatState,
    pub window: Option<Window>,
    pub surface: Option<wl_surface::WlSurface>,
    pub width: u32,
    pub height: u32,
    pub configured: bool,
    pub needs_redraw: bool,
    pub running: bool,
    modifiers: Modifiers,
    keys: Option<Sender<KeyPress>>,
}

impl WaylandState {
    fn new(
        globals: &GlobalList,
        qh: &QueueHandle<Self>,
        keys: Sender<KeyPress>,
    ) -> Result<Self, String> {
        let shm = Shm::bind(globals, qh).map_err(|e| format!("wl_shm unavailable: {}", e))?;
        let pool = SlotPool::new(1024 * 1024, &shm)
            .map_err(|e| format!("failed to create the shm pool: {}", e))?;

        Ok(Self {
            registry_state: RegistryState::new(globals),
            compositor_state: CompositorState::bind(globals, qh)
                .map_err(|e| format!("wl_compositor unavailable: {}", e))?,
            xdg_shell: XdgShell::bind(globals, qh)
                .map_err(|e| format!("xdg_shell unavailable: {}", e))?,
            output_state: OutputState::new(globals, qh),
            shm,
            pool,
            seat_state: SeatState::new(globals, qh),
            window: None,
            surface: None,
            width: 1280,
            height: 720,
            configured: false,
            needs_redraw: false,
            running: true,
            modifiers: Modifiers::default(),
            keys: Some(keys),
        })
    }
}

impl CompositorHandler for WaylandState {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_factor: i32,
    ) {
    }

    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _transform: wayland_client::protocol::wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
        // Redraws are paced by the main loop's timer, not by frame callbacks;
        // the compositor telling us it is ready is not needed here.
        let _ = _time;
    }

    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wayland_client::protocol::wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wayland_client::protocol::wl_output::WlOutput,
    ) {
    }
}

impl WindowHandler for WaylandState {
    fn request_close(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _window: &Window) {
        self.running = false;
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        window: &Window,
        configure: WindowConfigure,
        serial: u32,
    ) {
        if let (Some(w), Some(h)) = configure.new_size {
            self.width = w.get();
            self.height = h.get();
        }
        self.configured = true;
        self.needs_redraw = true;
        // sctk acknowledges the configure; committing applies the new size.
        let _ = serial;
        window.commit();
    }
}

impl SeatHandler for WaylandState {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _seat: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: smithay_client_toolkit::seat::Capability,
    ) {
        log::debug!("seat capability: {:?}", capability);
        if capability == smithay_client_toolkit::seat::Capability::Keyboard {
            match self.seat_state.get_keyboard(qh, &seat, None) {
                Ok(_) => log::debug!("keyboard bound"),
                Err(e) => log::error!("failed to get keyboard: {}", e),
            }
        }
    }

    fn remove_capability(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _seat: wl_seat::WlSeat,
        _capability: smithay_client_toolkit::seat::Capability,
    ) {
    }

    fn remove_seat(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _seat: wl_seat::WlSeat) {
    }
}

impl KeyboardHandler for WaylandState {
    fn enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _surface: &wl_surface::WlSurface,
        _serial: u32,
        _raw: &[u32],
        _keysyms: &[Keysym],
    ) {
        log::debug!("keyboard focus entered");
        self.needs_redraw = true;
    }

    fn leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _surface: &wl_surface::WlSurface,
        _serial: u32,
    ) {
        self.needs_redraw = true;
    }

    fn press_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        event: KeyEvent,
    ) {
        log::debug!("press_key sym={:?} text={:?}", event.keysym, event.utf8);
        if let Some(sender) = &self.keys {
            let _ = sender.send(KeyPress {
                keysym: event.keysym,
                text: event.utf8,
                ctrl: self.modifiers.ctrl,
            });
        }
    }

    fn release_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        _event: KeyEvent,
    ) {
    }

    fn update_modifiers(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        modifiers: Modifiers,
        _layout: u32,
    ) {
        self.modifiers = modifiers;
    }
}

impl OutputHandler for WaylandState {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wayland_client::protocol::wl_output::WlOutput,
    ) {
    }

    fn update_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wayland_client::protocol::wl_output::WlOutput,
    ) {
    }

    fn output_destroyed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wayland_client::protocol::wl_output::WlOutput,
    ) {
    }
}

impl ShmHandler for WaylandState {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for WaylandState {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState];
}

delegate_registry!(WaylandState);
delegate_compositor!(WaylandState);
delegate_xdg_shell!(WaylandState);
delegate_xdg_window!(WaylandState);
delegate_seat!(WaylandState);
delegate_keyboard!(WaylandState);
delegate_shm!(WaylandState);
delegate_output!(WaylandState);

/// A connected Wayland client with one window.
pub struct Client {
    pub state: WaylandState,
    queue: wayland_client::EventQueue<WaylandState>,
    keys: Receiver<KeyPress>,
}

impl Client {
    pub fn connect(title: &str, app_id: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let conn = Connection::connect_to_env()?;
        let (globals, mut queue) = wayland_client::globals::registry_queue_init(&conn)?;
        let qh = queue.handle();
        let (sender, keys) = channel();

        let mut state = WaylandState::new(&globals, &qh, sender)?;

        let surface = state.compositor_state.create_surface(&qh);
        let window = state.xdg_shell.create_window(
            surface.clone(),
            WindowDecorations::RequestClient,
            &qh,
        );
        window.set_title(title);
        window.set_app_id(app_id);
        window.commit();

        state.surface = Some(surface);
        state.window = Some(window);

        queue.roundtrip(&mut state)?;

        // `conn` stays alive through `queue`; the display handle is kept by it.
        Ok(Self { state, queue, keys })
    }

    /// Wait up to `timeout` for events, then dispatch whatever is pending.
    ///
    /// A plain blocking dispatch would leave an animated background running as
    /// fast as the compositor answers callbacks (a full core under a nested
    /// compositor), and could not redraw on a timer at all.
    pub fn wait(&mut self, timeout: std::time::Duration) -> Result<(), Box<dyn std::error::Error>> {
        use std::os::fd::AsRawFd;

        self.queue.flush()?;
        self.queue.dispatch_pending(&mut self.state)?;

        if let Some(guard) = self.queue.prepare_read() {
            let mut poll_fd = libc::pollfd {
                fd: guard.connection_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let millis = timeout.as_millis().min(i32::MAX as u128) as i32;
            let ready = unsafe { libc::poll(&mut poll_fd, 1, millis) };

            if ready > 0 {
                match guard.read() {
                    Ok(_) => {}
                    // Spurious wakeup; the next call will pick up the events.
                    Err(wayland_client::backend::WaylandError::Io(e))
                        if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(e) => return Err(e.into()),
                }
            } else {
                // Timed out: dropping the guard cancels the pending read.
                drop(guard);
            }
        }

        self.queue.dispatch_pending(&mut self.state)?;
        Ok(())
    }

    /// Drain key presses collected since the last call.
    pub fn drain_keys(&mut self) -> Vec<KeyPress> {
        self.keys.try_iter().collect()
    }

    /// Upload a BGRA frame into a shared-memory buffer and commit it.
    pub fn present(
        &mut self,
        pixels: &[u8],
        width: u32,
        height: u32,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let stride = (width * 4) as i32;
        let (buffer, canvas) = self
            .state
            .pool
            .create_buffer(width as i32, height as i32, stride, wl_shm::Format::Argb8888)?;

        let bytes = canvas.len().min(pixels.len());
        canvas[..bytes].copy_from_slice(&pixels[..bytes]);

        let Some(surface) = self.state.surface.as_ref() else {
            return Ok(());
        };

        buffer.attach_to(surface)?;
        surface.damage_buffer(0, 0, width as i32, height as i32);
        surface.commit();

        Ok(())
    }
}
