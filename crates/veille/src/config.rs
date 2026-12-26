use laravel::config::{Section, app::Environment};
use std::path::{Path, PathBuf};
use veille_protocol::DEFAULT_SOCKET;

/// The settings of Veille, read from the environment. The application may change them in its own configuration.
#[derive(Clone, Debug, Section)]
#[non_exhaustive]
pub struct Veille {
    /// Where Veille listens, or "none" to record nothing. By default, the socket of a Veille that runs on this
    /// machine, and nothing in the "testing" environment.
    #[env("VEILLE_SOCKET")]
    pub socket: Option<PathBuf>,

    /// Share of the traces that keep their queries and outgoing requests. All entries are counted, and what fails or
    /// takes more than one second keeps its own.
    #[env("VEILLE_SAMPLE_PERCENT", default = 100)]
    pub sample_percent: u8,

    /// Values, addresses, secrets and long numbers are always masked in the messages of errors. A name written
    /// without quotes is not: enable this setting to mask the whole message. The type and the stack remain.
    /// The lines of the log before an error are masked in the same way, and this setting sends none of them.
    #[env("VEILLE_MASK_MESSAGES", default = false)]
    pub mask_messages: bool,

    /// Sends every line of the log to Veille, which can then search them. They are masked like the message of an error,
    /// except that numbers up to eight digits stay: they lead to an order or a user. The texts of the fields become "?".
    /// A name without quotes in a message is sent as it is.
    #[env("VEILLE_LOGS", default = false)]
    pub logs: bool,

    /// Name of the application in Veille, which shows each one apart. By default, that of Laravel: `APP_NAME`.
    #[env("VEILLE_APP_NAME")]
    pub app_name: Option<String>,

    /// Name of this server, shown with each entry. By default, that of the machine.
    #[env("VEILLE_SERVER_NAME")]
    pub server_name: Option<String>,

    /// The deployed version, shown with each entry.
    #[env("VEILLE_RELEASE", default = "")]
    pub release: String,
}

impl Veille {
    pub(crate) fn destination(&self, environment: &Environment) -> Option<&Path> {
        match &self.socket {
            Some(socket) => Some(socket.as_path()).filter(|socket| *socket != "none"),
            None if matches!(environment, Environment::Testing) => None,
            None => Some(DEFAULT_SOCKET.as_ref()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tests_of_an_application_reach_no_veille_unless_it_asks() {
        let (production, testing) = (Environment::Production, Environment::Testing);
        for (socket, environment, expected) in [
            (None, &production, Some(DEFAULT_SOCKET)),
            (None, &testing, None),
            (Some("/tmp/a.sock"), &testing, Some("/tmp/a.sock")),
            (Some("none"), &production, None),
        ] {
            let settings = Veille {
                socket: socket.map(PathBuf::from),
                sample_percent: 100,
                mask_messages: false,
                logs: false,
                app_name: None,
                server_name: None,
                release: String::new(),
            };
            let destination = settings.destination(environment);
            assert_eq!(destination, expected.map(Path::new));
        }
    }
}
