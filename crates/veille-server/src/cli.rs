//! The command line. Every setting is an option, or the environment variable that `--help` names.
use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};
use secrecy::SecretString;
use std::{env, path::PathBuf};

/// Lightweight monitoring for Laravel applications.
///
/// Without a command, receives the events and serves the dashboard. With --server, relays the events of this
/// machine to another Veille instead.
#[derive(Parser)]
#[command(name = "veille", version)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
    #[command(flatten)]
    pub settings: Settings,
}

#[derive(Clone, Debug, Eq, PartialEq, Subcommand)]
pub enum Command {
    /// Print the address of the dashboard, with its password
    Url,
    /// Fail when Veille does not answer
    Health,
    /// Send a test message to every alert channel
    TestAlerts,
    /// Print the environment file of a relay
    RelayEnv {
        /// Host or host:port where the relay reaches this Veille
        host: String,
    },
    /// Print the settings that let a coding assistant read what Veille knows
    Mcp {
        /// Close this access: the token of the assistants no longer works
        #[arg(long)]
        revoke: bool,
    },
}

#[derive(Args, Debug)]
pub struct Settings {
    /// Unix socket where the agents of this machine send their events
    #[arg(
        long,
        env = "VEILLE_SOCKET",
        value_name = "PATH",
        default_value = veille_protocol::DEFAULT_SOCKET
    )]
    pub socket: PathBuf,

    /// Folder of the database and the keys
    #[arg(
        long,
        env = "VEILLE_DATA",
        value_name = "FOLDER",
        default_value = "/var/lib/veille"
    )]
    pub data: PathBuf,

    /// Address of the dashboard [default: the first free port of 127.0.0.1 from 8345]
    #[arg(long, env = "VEILLE_LISTEN", value_name = "ADDRESS:PORT")]
    pub listen: Option<String>,

    /// Password of the dashboard, 16 characters or more [default: a random one, kept in the data folder]
    #[arg(
        long,
        env = "VEILLE_PASSWORD",
        value_name = "PASSWORD",
        hide_env_values = true
    )]
    pub password: Option<SecretString>,

    /// Address that receives the relays of other machines, over HTTPS [default: none]
    #[arg(long, env = "VEILLE_RELAY_LISTEN", value_name = "ADDRESS:PORT")]
    pub relay_listen: Option<String>,

    /// Days of events to keep
    #[arg(
        long,
        env = "VEILLE_RETENTION_DAYS",
        value_name = "DAYS",
        default_value_t = 7,
        value_parser = retention_days
    )]
    pub retention_days: u64,

    /// Address where you open the dashboard, such as `https://veille.example.com`, for the links of the alerts
    #[arg(
        long,
        env = "VEILLE_PUBLIC_URL",
        value_name = "URL",
        hide_env_values = true
    )]
    pub public_url: Option<SecretString>,

    /// Address of the code on GitHub, such as `https://github.com/acme/shop`, for the links of an issue. With several
    /// applications, `Shop=https://github.com/acme/shop,Blog=https://github.com/acme/blog`
    #[arg(
        long,
        env = "VEILLE_REPOSITORY",
        value_name = "URL",
        hide_env_values = true
    )]
    pub repository: Option<SecretString>,

    /// Webhook of Slack, or a compatible one, that receives the alerts
    #[arg(
        long,
        env = "VEILLE_ALERT_WEBHOOK",
        value_name = "URL",
        hide_env_values = true
    )]
    pub alert_webhook: Option<SecretString>,

    /// Email address that receives the alerts
    #[arg(long, env = "VEILLE_ALERT_EMAIL", value_name = "EMAIL")]
    pub alert_email: Option<String>,

    /// Sender of the alerts [default: the user of the SMTP server]
    #[arg(long, env = "VEILLE_ALERT_FROM", value_name = "EMAIL")]
    pub alert_from: Option<String>,

    /// SMTP server of the alerts, such as `smtps://user:password@host:465`
    #[arg(
        long,
        env = "VEILLE_ALERT_SMTP",
        value_name = "URL",
        hide_env_values = true
    )]
    pub alert_smtp: Option<SecretString>,

    /// Address of a monitoring service, that Veille calls every minute as long as it works
    #[arg(
        long,
        env = "VEILLE_HEARTBEAT_URL",
        value_name = "URL",
        hide_env_values = true
    )]
    pub heartbeat_url: Option<SecretString>,

    /// Relay the events of this machine to this Veille
    #[arg(long, env = "VEILLE_SERVER", value_name = "HOST[:PORT]")]
    pub server: Option<String>,

    /// Key of the relays, 64 hexadecimal characters, printed by relay-env [default: a random one, kept in the data
    /// folder]
    #[arg(long, env = "VEILLE_KEY", value_name = "KEY", hide_env_values = true)]
    pub key: Option<SecretString>,

    /// Certificate authority of the other Veille, printed by relay-env
    #[arg(
        long,
        env = "VEILLE_CA",
        value_name = "CERTIFICATE",
        hide_env_values = true
    )]
    pub ca: Option<String>,

    /// Private key of the certificate authority of this Veille [default: a new one, kept in the data folder]
    #[arg(
        long,
        env = "VEILLE_CA_KEY",
        value_name = "PRIVATE KEY",
        hide_env_values = true
    )]
    pub ca_key: Option<SecretString>,

    /// Token of the coding assistants, 64 hexadecimal characters [default: none until "veille mcp" creates one]
    #[arg(
        long,
        env = "VEILLE_ASSISTANT_KEY",
        value_name = "KEY",
        hide_env_values = true
    )]
    pub assistant_key: Option<SecretString>,

    /// Kubernetes secret where the relays find their key
    #[arg(long, env = "VEILLE_RELAY_SECRET", value_name = "NAME")]
    pub relay_secret: Option<String>,
}

/// Clap names the option, which someone who gave a variable never typed.
fn retention_days(text: &str) -> Result<u64, &'static str> {
    let days = text.parse().ok().filter(|days| (1..=90).contains(days));
    days.ok_or("VEILLE_RETENTION_DAYS goes from 1 to 90")
}

pub fn read() -> Cli {
    // Compose passes a setting that was not given as an empty variable.
    let mut command = Cli::command().mut_args(|arg| {
        let given = arg.get_env().and_then(env::var_os);
        if given.is_some_and(|value| value.is_empty()) {
            arg.env(None::<&str>)
        } else {
            arg
        }
    });
    let matches = command.get_matches_mut();
    Cli::from_arg_matches(&matches).unwrap_or_else(|error| error.format(&mut command).exit())
}

#[cfg(test)]
impl Settings {
    pub fn from_args(args: &[&str]) -> Self {
        Cli::parse_from([&["veille"], args].concat()).settings
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Arg;

    #[test]
    fn the_program_says_its_name_not_that_of_its_crate() {
        let version = Cli::command().render_version();
        assert_eq!(version, concat!("veille ", env!("CARGO_PKG_VERSION"), "\n"));
    }

    #[test]
    fn the_command_line_is_consistent() {
        Cli::command().debug_assert();
        let cli = Cli::parse_from(["veille", "relay-env", "10.0.0.5"]);
        let host = "10.0.0.5".into();
        assert_eq!(cli.command, Some(Command::RelayEnv { host }));
    }

    #[test]
    fn every_setting_is_documented_and_given_by_artisan() {
        let guide = include_str!("../../../docs/configuration.md");
        let artisan = include_str!("../../../config/veille.php");
        // Artisan chooses the first two itself, and the last one is for Kubernetes.
        let others = ["VEILLE_SOCKET", "VEILLE_DATA", "VEILLE_RELAY_SECRET"];
        for name in Cli::command().get_arguments().filter_map(Arg::get_env) {
            let name = name.to_str().unwrap();
            assert!(guide.contains(&format!("`{name}`")), "{name}");
            let given = artisan.contains(&format!("'{name}' => env('{name}')"));
            assert_eq!(given, !others.contains(&name), "{name}");
        }
    }

    #[test]
    fn events_are_kept_from_1_to_90_days() {
        assert_eq!(Settings::from_args(&[]).retention_days, 7);
        for (days, valid) in [("1", true), ("90", true), ("0", false), ("91", false)] {
            let cli = Cli::try_parse_from(["veille", "--retention-days", days]);
            assert_eq!(cli.is_ok(), valid, "{days}");
        }
    }

    #[test]
    fn no_secret_appears_in_the_settings_or_their_help() {
        let secrets = [
            "--password",
            "--public-url",
            "--repository",
            "--alert-webhook",
            "--alert-smtp",
            "--heartbeat-url",
            "--key",
            "--ca-key",
            "--assistant-key",
        ];
        let args = secrets.map(|name| [name, "hidden-value"]).concat();
        assert!(!format!("{:?}", Settings::from_args(&args)).contains("hidden-value"));
        for argument in Cli::command().get_arguments() {
            let name = argument.get_id().as_str();
            let secrets = [
                "password",
                "public_url",
                "repository",
                "alert_webhook",
                "alert_smtp",
                "heartbeat_url",
                "key",
                "ca",
                "ca_key",
                "assistant_key",
            ];
            let secret = secrets.contains(&name);
            assert_eq!(argument.is_hide_env_values_set(), secret, "{name}");
        }
    }
}
