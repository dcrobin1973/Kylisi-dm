use crate::config::{Config, UserMode};
use crate::greetd::{self, AuthState, GreetdClient, GreetdError};
use crate::sessions::Session;
use crate::ui::{InputField, Rect};

/// greetd may send several informational messages before the real prompt; the
/// loop below stops if a backend keeps talking forever.
const MAX_AUTH_MESSAGES: usize = 16;

#[derive(Debug, Clone, PartialEq)]
pub enum AppState {
    Init,
    UserSelect,
    Password,
    Authenticating,
    SessionSelect,
    Launching,
    Exit,
}

/// A key press, independent of the input backend so the login flow can be
/// tested without a compositor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Backspace,
    Delete,
    Enter,
    Tab,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    /// Ctrl+U: clear the active field.
    Clear,
    Escape,
}

#[derive(Debug, PartialEq)]
enum AuthOutcome {
    Success,
    Failed(String),
    /// The PAM stack asked for something this UI cannot collect.
    UnsupportedPrompt(String),
}

pub struct App {
    pub state: AppState,
    pub config: Config,
    pub sessions: Vec<Session>,
    pub username: InputField,
    pub password: InputField,
    pub selected_session: Option<usize>,
    pub error_message: Option<String>,
    pub error_is_stale: bool,
    greetd: Option<GreetdClient>,
    demo_mode: bool,
}

impl App {
    pub fn new(config: Config, sessions: Vec<Session>, demo_mode: bool) -> Self {
        Self {
            state: AppState::Init,
            config,
            sessions,
            username: InputField::new(Rect::default(), "username", false),
            password: InputField::new(Rect::default(), "password", true),
            selected_session: None,
            error_message: None,
            error_is_stale: false,
            greetd: None,
            demo_mode,
        }
    }

    pub fn init(&mut self) -> Result<(), GreetdError> {
        if !self.demo_mode {
            let client = GreetdClient::connect(self.config.advanced.greetd_socket.as_deref())?;
            self.greetd = Some(client);
        }

        self.username.set_text(&self.config.general.default_user);

        match self.config.general.user_mode {
            UserMode::Single => {
                if self.config.general.default_user.is_empty() {
                    log::warn!(
                        "user_mode = \"single\" but general.default_user is empty; \
                         the login will fail"
                    );
                }
                self.state = if self.config.general.auto_login {
                    AppState::SessionSelect
                } else {
                    AppState::Password
                };
            }
            UserMode::List | UserMode::Manual => {
                self.username.clear();
                self.state = AppState::UserSelect;
            }
        }

        if let Some(idx) = self
            .sessions
            .iter()
            .position(|s| s.name == self.config.sessions.default)
        {
            self.selected_session = Some(idx);
        } else if !self.sessions.is_empty() {
            log::warn!(
                "Configured default session {:?} not found, using {:?}",
                self.config.sessions.default,
                self.sessions[0].name
            );
            self.selected_session = Some(0);
        }

        self.focus_active_field();
        log::info!("App initialized, state: {:?}", self.state);
        Ok(())
    }

    fn focus_active_field(&mut self) {
        self.username.set_focused(self.state == AppState::UserSelect);
        self.password.set_focused(self.state == AppState::Password);
    }

    pub fn select_user(&mut self, username: String) {
        log::info!("user selected: {}", username);
        self.username.set_text(&username);
        self.state = AppState::Password;
        self.password.clear();
        self.error_message = None;
        self.error_is_stale = false;
        self.focus_active_field();
    }

    pub fn submit_password(&mut self) {
        log::info!("password submitted ({} chars), state {:?}", self.password.value().chars().count(), self.state);
        if self.demo_mode {
            log::info!("Demo mode: simulating successful auth");
            self.password.clear();
            self.state = AppState::SessionSelect;
            self.focus_active_field();
            return;
        }

        if self.password.is_empty() {
            self.error_message = Some("Password required".to_string());
            return;
        }

        self.state = AppState::Authenticating;
        self.focus_active_field();
    }

    #[allow(dead_code)] // kept for a future click-to-select session list
    pub fn select_session(&mut self, index: usize) {
        if index < self.sessions.len() {
            self.selected_session = Some(index);
        }
    }

    pub fn selected_session_name(&self) -> Option<&str> {
        self.selected_session
            .and_then(|i| self.sessions.get(i))
            .map(|s| s.name.as_str())
    }

    pub fn cycle_session(&mut self, forward: bool) {
        if self.sessions.is_empty() {
            return;
        }
        let current = self.selected_session.unwrap_or(0);
        let next = if forward {
            (current + 1) % self.sessions.len()
        } else {
            current.checked_sub(1).unwrap_or(self.sessions.len() - 1)
        };
        self.selected_session = Some(next);
    }

    pub fn launch_session(&mut self) {
        self.state = AppState::Launching;
        self.focus_active_field();
    }

    /// Handle one key press according to the current state.
    pub fn handle_key(&mut self, key: Key) {
        // Never log the character itself when it goes into the password field.
        if self.state == AppState::Password && matches!(key, Key::Char(_)) {
            log::debug!("key: <char> in password field");
        } else {
            log::debug!("key: {:?} in state {:?}", key, self.state);
        }

        // Any new input clears a stale error so it does not linger while typing.
        if self.error_is_stale {
            self.error_message = None;
            self.error_is_stale = false;
        }

        match self.state {
            AppState::UserSelect => match key {
                Key::Enter => {
                    let name = self.username.value().trim().to_string();
                    if name.is_empty() {
                        self.fail("Enter a username");
                    } else {
                        self.select_user(name);
                    }
                }
                Key::Escape => self.username.clear(),
                other => edit(&mut self.username, other),
            },
            AppState::Password => match key {
                Key::Enter => {
                    let name = self.username.value().trim().to_string();
                    if name.is_empty() {
                        self.state = AppState::UserSelect;
                        self.focus_active_field();
                        self.fail("Enter a username");
                    } else {
                        self.submit_password();
                    }
                }
                Key::Escape => {
                    if self.config.general.user_mode == UserMode::Single {
                        self.password.clear();
                    } else {
                        self.state = AppState::UserSelect;
                        self.password.clear();
                        self.focus_active_field();
                    }
                }
                other => edit(&mut self.password, other),
            },
            AppState::SessionSelect => match key {
                Key::Enter => {
                    if self.sessions.is_empty() {
                        self.fail("No sessions found");
                    } else {
                        self.launch_session();
                    }
                }
                Key::Up | Key::Tab => self.cycle_session(true),
                Key::Down => self.cycle_session(false),
                Key::Escape => {
                    self.state = AppState::Password;
                    self.error_message = None;
                    self.error_is_stale = false;
                    self.focus_active_field();
                }
                _ => {}
            },
            AppState::Authenticating | AppState::Launching | AppState::Init | AppState::Exit => {}
        }
    }

    fn fail(&mut self, message: impl Into<String>) {
        let message = message.into();
        log::debug!("showing error: {}", message);
        self.error_message = Some(message);
        self.error_is_stale = false;
    }

    pub fn update(&mut self) {
        match self.state {
            AppState::Authenticating => self.handle_authenticating(),
            AppState::Launching => self.handle_launching(),
            _ => {}
        }
    }

    /// Feed time to the input fields so their cursors blink.
    pub fn animate(&mut self, dt: f32) {
        self.username.update(dt);
        self.password.update(dt);
    }

    fn handle_authenticating(&mut self) {
        let username = self.username.value().to_string();
        let password = self.password.value().to_string();

        let Some(client) = self.greetd.as_mut() else {
            self.fail("Not connected to greetd");
            self.state = AppState::Password;
            self.password.clear();
            self.focus_active_field();
            return;
        };

        let result = authenticate(client, &username, &password);

        match result {
            Ok(AuthOutcome::Success) => {
                self.state = AppState::SessionSelect;
                self.error_message = None;
                self.error_is_stale = false;
            }
            Ok(AuthOutcome::Failed(reason)) => {
                self.state = AppState::Password;
                self.fail(reason);
                self.error_is_stale = true;
            }
            Ok(AuthOutcome::UnsupportedPrompt(prompt)) => {
                self.state = AppState::Password;
                self.fail(format!("Unsupported login prompt: {}", prompt));
                self.error_is_stale = true;
            }
            Err(e) => {
                self.state = AppState::Password;
                self.fail(e.to_string());
                self.error_is_stale = true;
            }
        }

        self.password.clear();
        self.focus_active_field();
    }

    fn handle_launching(&mut self) {
        if self.demo_mode {
            log::info!("Demo mode: would launch session");
            self.state = AppState::Exit;
            return;
        }

        let Some(session) = self.selected_session.and_then(|i| self.sessions.get(i)) else {
            self.state = AppState::SessionSelect;
            self.fail("No session selected");
            return;
        };

        let cmd = session.command_args();
        if cmd.is_empty() {
            self.state = AppState::SessionSelect;
            self.fail(format!("Session {:?} has an empty Exec", session.name));
            return;
        }
        let env = session.greetd_env();

        let Some(client) = self.greetd.as_mut() else {
            self.state = AppState::SessionSelect;
            self.fail("Not connected to greetd");
            return;
        };

        match client.start_session(cmd, env) {
            Ok(_) => self.state = AppState::Exit,
            Err(e) => {
                self.state = AppState::SessionSelect;
                self.fail(e.to_string());
            }
        }
    }

    pub fn is_running(&self) -> bool {
        self.state != AppState::Exit
    }

    /// Walk the whole login flow without a UI or a greetd connection. Used by
    /// `--demo` to check that the state machine is coherent.
    pub fn run_demo(&mut self) {
        self.state = AppState::UserSelect;
        self.focus_active_field();
        for c in "demo".chars() {
            self.handle_key(Key::Char(c));
        }
        self.handle_key(Key::Enter);
        for c in "demo".chars() {
            self.handle_key(Key::Char(c));
        }
        self.handle_key(Key::Enter);
        self.update();
        self.handle_key(Key::Enter);
        self.update();
        log::info!("Demo run finished in state {:?}", self.state);
    }
}

/// Apply editing keys to a field.
fn edit(field: &mut InputField, key: Key) {
    match key {
        Key::Char(c) => field.handle_char(c),
        Key::Backspace => field.handle_backspace(),
        Key::Delete => field.handle_delete(),
        Key::Left => field.handle_left(),
        Key::Right => field.handle_right(),
        Key::Home => field.handle_home(),
        Key::End => field.handle_end(),
        Key::Clear => field.clear(),
        Key::Enter | Key::Tab | Key::Up | Key::Down | Key::Escape => {}
    }
}

/// Run one login attempt against greetd.
///
/// Every exit path other than success cancels the session: the old code
/// returned early on informational or unsupported prompts and left greetd
/// holding a half-started session for that user.
fn authenticate(
    client: &mut GreetdClient,
    username: &str,
    password: &str,
) -> Result<AuthOutcome, GreetdError> {
    let mut response = client.create_session(username)?;
    let mut password = Some(password.to_string());

    for _ in 0..MAX_AUTH_MESSAGES {
        match greetd::process_response(&response) {
            AuthState::Success => return Ok(AuthOutcome::Success),
            AuthState::Failed(reason) => {
                let _ = client.cancel_session();
                return Ok(AuthOutcome::Failed(reason));
            }
            AuthState::Info(message) => {
                log::info!("greetd info: {}", message);
                response = client.acknowledge()?;
            }
            AuthState::NeedPassword => {
                let secret = password.take().unwrap_or_default();
                response = client.post_auth_message(Some(secret))?;
            }
            AuthState::NeedResponse(prompt) => {
                let _ = client.cancel_session();
                return Ok(AuthOutcome::UnsupportedPrompt(prompt));
            }
        }
    }

    log::error!("greetd exceeded {} auth messages", MAX_AUTH_MESSAGES);
    let _ = client.cancel_session();
    Ok(AuthOutcome::Failed(
        "Login aborted: too many prompts".to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::SessionKind;

    fn app(demo: bool) -> App {
        App::new(
            Config::default(),
            vec![Session {
                name: "Hyprland".into(),
                command: "Hyprland".into(),
                desktop_names: vec!["Hyprland".into()],
                kind: SessionKind::Wayland,
            }],
            demo,
        )
    }

    fn typed(app: &mut App, text: &str) {
        for c in text.chars() {
            app.handle_key(Key::Char(c));
        }
    }

    #[test]
    fn single_user_mode_goes_straight_to_password() {
        let mut app = app(true);
        app.config.general.default_user = "dc".into();
        app.init().unwrap();
        assert_eq!(app.state, AppState::Password);
        assert_eq!(app.username.value(), "dc");
        assert!(app.password.is_focused);
        assert!(!app.username.is_focused);
    }

    #[test]
    fn list_mode_asks_for_a_user_then_accepts_it() {
        let mut app = app(true);
        app.config.general.user_mode = UserMode::List;
        app.init().unwrap();
        assert_eq!(app.state, AppState::UserSelect);

        app.handle_key(Key::Enter);
        assert_eq!(app.state, AppState::UserSelect, "empty username is rejected");
        assert_eq!(app.error_message.as_deref(), Some("Enter a username"));

        typed(&mut app, "alice");
        app.handle_key(Key::Enter);
        assert_eq!(app.state, AppState::Password);
        assert_eq!(app.username.value(), "alice");
        assert_eq!(app.error_message, None, "typing clears the stale error");
    }

    #[test]
    fn password_editing_handles_backspace_and_clear() {
        let mut app = app(true);
        app.config.general.default_user = "dc".into();
        app.init().unwrap();

        typed(&mut app, "hunter2");
        assert_eq!(app.password.value(), "hunter2");

        app.handle_key(Key::Backspace);
        assert_eq!(app.password.value(), "hunter");
        app.handle_key(Key::Clear);
        assert!(app.password.is_empty());
    }

    #[test]
    fn empty_password_does_not_start_authentication() {
        let mut app = app(false);
        app.select_user("dc".into());
        app.handle_key(Key::Enter);
        assert_eq!(app.state, AppState::Password);
        assert_eq!(app.error_message.as_deref(), Some("Password required"));
    }

    #[test]
    fn escape_from_password_returns_to_user_select_in_list_mode() {
        let mut app = app(true);
        app.config.general.user_mode = UserMode::List;
        app.init().unwrap();
        typed(&mut app, "alice");
        app.handle_key(Key::Enter);
        typed(&mut app, "secret");

        app.handle_key(Key::Escape);
        assert_eq!(app.state, AppState::UserSelect);
        assert!(app.password.is_empty(), "password must not survive going back");
    }

    #[test]
    fn session_selection_cycles_and_launches() {
        let mut app = app(true);
        app.config.general.default_user = "dc".into();
        app.init().unwrap();
        typed(&mut app, "pw");
        app.handle_key(Key::Enter);
        // Demo mode short-circuits greetd and jumps straight to session select.
        assert_eq!(app.state, AppState::SessionSelect);
        assert!(app.password.is_empty(), "password is wiped after auth");

        app.handle_key(Key::Enter);
        assert_eq!(app.state, AppState::Launching);
        app.update();
        assert_eq!(app.state, AppState::Exit);
        assert!(!app.is_running());
    }

    #[test]
    fn default_session_falls_back_to_first_entry() {
        let mut app = app(true);
        app.config.general.default_user = "dc".into();
        app.config.sessions.default = "Niri".into();
        app.init().unwrap();
        assert_eq!(app.selected_session, Some(0));
        assert_eq!(app.selected_session_name(), Some("Hyprland"));
    }

    #[test]
    fn demo_run_walks_the_whole_flow() {
        let mut app = app(true);
        app.config.general.default_user = "demo".into();
        app.init().unwrap();
        app.run_demo();
        assert_eq!(app.state, AppState::Exit);
        assert!(app.password.is_empty());
    }
}
