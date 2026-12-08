use greetd_ipc::codec::SyncCodec;
use greetd_ipc::{Request, Response};
use std::env;
use std::os::unix::net::UnixStream;
use std::time::Duration;
use thiserror::Error;

/// greetd sockets should answer promptly; without a timeout a stuck greetd
/// leaves the greeter blocked forever on a black screen.
const IO_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Error, Debug)]
pub enum GreetdError {
    #[error("Socket not found. Is greetd running? Set GREETD_SOCK or advanced.greetd_socket.")]
    SocketNotFound,
    #[error("Connection failed: {0}")]
    ConnectionFailed(#[from] std::io::Error),
    #[error("Protocol error: {0}")]
    ProtocolError(String),
}

pub struct GreetdClient {
    stream: UnixStream,
}

impl GreetdClient {
    pub fn connect(socket_path: Option<&str>) -> Result<Self, GreetdError> {
        let path = socket_path
            .map(String::from)
            .or_else(|| env::var("GREETD_SOCK").ok())
            .ok_or(GreetdError::SocketNotFound)?;

        log::info!("Connecting to greetd at: {}", path);
        let stream = UnixStream::connect(&path)?;
        stream.set_read_timeout(Some(IO_TIMEOUT))?;
        stream.set_write_timeout(Some(IO_TIMEOUT))?;

        Ok(Self { stream })
    }

    pub fn send(&mut self, request: Request) -> Result<Response, GreetdError> {
        request
            .write_to(&mut self.stream)
            .map_err(|e| GreetdError::ProtocolError(e.to_string()))?;

        Response::read_from(&mut self.stream)
            .map_err(|e| GreetdError::ProtocolError(e.to_string()))
    }

    pub fn create_session(&mut self, username: &str) -> Result<Response, GreetdError> {
        self.send(Request::CreateSession {
            username: username.to_string(),
        })
    }

    pub fn post_auth_message(&mut self, response: Option<String>) -> Result<Response, GreetdError> {
        self.send(Request::PostAuthMessageResponse { response })
    }

    /// Acknowledge an informational auth message and read the next response.
    pub fn acknowledge(&mut self) -> Result<Response, GreetdError> {
        self.post_auth_message(None)
    }

    /// `env` holds `KEY=VALUE` pairs for the session, e.g. `XDG_SESSION_TYPE`.
    pub fn start_session(&mut self, cmd: Vec<String>, env: Vec<String>) -> Result<Response, GreetdError> {
        self.send(Request::StartSession { cmd, env })
    }

    pub fn cancel_session(&mut self) -> Result<Response, GreetdError> {
        self.send(Request::CancelSession)
    }
}
