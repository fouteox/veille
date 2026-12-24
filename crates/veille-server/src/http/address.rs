//! Where the dashboard is, and whether it answers.
use super::{assistants, auth::ACCOUNT};
use crate::{agent_socket, cli::Settings, credentials, network::direct_client, secret_file};
use anyhow::{Context, Result, bail};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use secrecy::ExposeSecret;
use serde_json::json;
use std::{
    fs,
    io::{self, IsTerminal},
    ops::RangeInclusive,
    path::Path,
    time::Duration,
};
use tokio::{
    net::TcpListener,
    time::{Instant, sleep},
};
use tracing::info;

/// Outside of a container, only this machine can reach Veille. Each application has its own: the first one takes
/// the port 8345, the next ones the ports after it.
const HOST: &str = "127.0.0.1";
const PORTS: RangeInclusive<u16> = 8345..=8444;
/// The address that was found, for `veille url` and the next start.
const FOUND: &str = "address";
const READY: Duration = Duration::from_secs(10);

fn current(settings: &Settings) -> io::Result<String> {
    match &settings.listen {
        Some(address) => Ok(address.clone()),
        None => fs::read_to_string(FOUND),
    }
}

/// The address of the settings. Or else that of the last time, or the first free one.
pub async fn open(settings: &Settings) -> Result<TcpListener> {
    if let Some(address) = &settings.listen {
        return listen("VEILLE_LISTEN", address).await;
    }
    let others = PORTS.map(|port| format!("{HOST}:{port}"));
    for address in current(settings).into_iter().chain(others) {
        if let Ok(listener) = bind(&address).await {
            secret_file::write(Path::new(FOUND), &address)?;
            return Ok(listener);
        }
    }
    bail!("VEILLE_LISTEN: expected a free address")
}

/// The address that this setting gives.
pub async fn listen(setting: &str, address: &str) -> Result<TcpListener> {
    let listener = bind(address).await;
    listener.with_context(|| format!("{setting}: {address}"))
}

pub(super) async fn bind(address: &str) -> io::Result<TcpListener> {
    let listener = TcpListener::bind(address).await?;
    // Every accepted connection inherits it. It counts the time of undelivered bytes: a healthy or idle one has
    // no limit.
    #[cfg(target_os = "linux")]
    socket2::SockRef::from(&listener).set_tcp_user_timeout(Some(Duration::from_secs(10)))?;
    Ok(listener)
}

/// Veille runs, and its dashboard answers. Its socket first: it alone can open it, while its port,
/// once free, may have been taken by another program.
pub async fn check(settings: &Settings) -> Result<()> {
    let socket = &settings.socket;
    agent_socket::check(socket).with_context(|| socket.display().to_string())?;
    let address = current(settings).context("the address of the dashboard is unknown")?;
    // Without the password, "401" is the expected answer: it proves that the program runs its tasks.
    let request = direct_client()
        .tls_certs_only([])
        .build()?
        .head(format!("http://{address}/"));
    request.send().await?;
    Ok(())
}

/// Asked right after the first start, it waits until Veille is ready.
async fn ready(settings: &Settings) -> Result<()> {
    let start = Instant::now();
    while let Err(error) = check(settings).await {
        if start.elapsed() > READY {
            return Err(error.context("Veille does not answer"));
        }
        sleep(Duration::from_millis(50)).await;
    }
    Ok(())
}

pub async fn ready_url(settings: &Settings) -> Result<String> {
    ready(settings).await?;
    url(settings)
}

/// In the format that most assistants read. The access opens at once, without a restart.
pub async fn assistant_settings(settings: &Settings) -> Result<String> {
    ready(settings).await?;
    let url = format!("http://localhost:{}{}", port(settings)?, assistants::PATH);
    let key = credentials::admit_assistants(settings.assistant_key.as_ref())?;
    let authorization = format!("Bearer {}", key.expose_secret());
    let veille = json!({"type": "http", "url": url, "headers": {"Authorization": authorization}});
    Ok(serde_json::to_string_pretty(
        &json!({"mcpServers": {"veille": veille}}),
    )?)
}

fn port(settings: &Settings) -> Result<String> {
    let address = current(settings)?;
    let port = address.rsplit_once(':').map(|(_, port)| port.to_owned());
    port.context("VEILLE_LISTEN: expected address:port")
}

/// One click opens the dashboard: the address holds the password.
fn url(settings: &Settings) -> Result<String> {
    let port = port(settings)?;
    let password = credentials::password(settings.password.as_ref())?;
    let password = utf8_percent_encode(password.expose_secret(), NON_ALPHANUMERIC);
    Ok(format!("http://{ACCOUNT}:{password}@localhost:{port}/"))
}

/// The password only goes to a terminal, never to a log.
pub fn announce(settings: &Settings) -> Result<()> {
    if io::stderr().is_terminal() {
        info!("Veille is ready: {}", url(settings)?);
    } else {
        info!(
            "Veille is ready. For its address and its password: \"veille url\", in its container if it has one, or \
             \"php artisan veille:url\" if Artisan started it"
        );
    }
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use tokio::time::timeout;

    #[tokio::test(start_paused = true)]
    async fn a_stopped_veille_is_not_awaited_for_ever() {
        let settings = Settings::from_args(&["--socket", "/nowhere/events.sock"]);
        let url = timeout(READY * 2, ready_url(&settings)).await.unwrap();
        assert!(url.is_err());
    }

    #[tokio::test]
    async fn accepted_connections_inherit_the_delivery_timeout() {
        let listener = bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let _client = tokio::net::TcpStream::connect(address).await.unwrap();
        let (server, _) = listener.accept().await.unwrap();
        assert_eq!(
            socket2::SockRef::from(&server).tcp_user_timeout().unwrap(),
            Some(Duration::from_secs(10))
        );
    }
}
