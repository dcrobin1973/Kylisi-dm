mod protocol;

pub use protocol::{GreetdClient, GreetdError};

use greetd_ipc::{AuthMessageType, Response};

#[derive(Debug, Clone, PartialEq)]
pub enum AuthState {
    NeedPassword,
    /// A non-secret prompt (e.g. a one-time code). The UI can only collect
    /// secrets, so callers treat this as an unsupported prompt.
    NeedResponse(String),
    /// Purely informational message. greetd expects an empty acknowledgement
    /// and then another response, so this is not a failure.
    Info(String),
    Success,
    Failed(String),
}

pub fn process_response(response: &Response) -> AuthState {
    match response {
        Response::Success => AuthState::Success,
        Response::Error { description, .. } => AuthState::Failed(description.clone()),
        Response::AuthMessage {
            auth_message_type,
            auth_message,
        } => match auth_message_type {
            AuthMessageType::Secret => AuthState::NeedPassword,
            AuthMessageType::Visible => AuthState::NeedResponse(auth_message.clone()),
            AuthMessageType::Info => AuthState::Info(auth_message.clone()),
            AuthMessageType::Error => AuthState::Failed(auth_message.clone()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_messages_are_not_treated_as_failures() {
        let response = Response::AuthMessage {
            auth_message_type: AuthMessageType::Info,
            auth_message: "Last login: ...".into(),
        };
        assert_eq!(process_response(&response), AuthState::Info("Last login: ...".into()));
    }

    #[test]
    fn error_messages_carry_the_description() {
        let response = Response::Error {
            error_type: greetd_ipc::ErrorType::AuthError,
            description: "invalid password".into(),
        };
        assert_eq!(process_response(&response), AuthState::Failed("invalid password".into()));
    }
}
