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
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    ops::RangeInclusive,
    path::Path,
    time::Duration,
};
use tokio::{
    net::{TcpListener, lookup_host},
    time::{Instant, sleep},
};
use tracing::info;

/// Outside of a container, only this machine can reach Veille. Each application has its own: the first one takes
/// the port 8345, the next ones the ports after it.
const HOST: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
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
    let listener = TcpListener::bind(resolve(address).await?).await?;
    // Every accepted connection inherits it. It counts the time of undelivered bytes: a healthy or idle one has
    // no limit.
    #[cfg(target_os = "linux")]
    socket2::SockRef::from(&listener).set_tcp_user_timeout(Some(Duration::from_secs(10)))?;
    Ok(listener)
}

/// A name such as "localhost" can have several addresses. The first one serves, or none: another program could hold it.
async fn resolve(address: &str) -> io::Result<SocketAddr> {
    let first = lookup_host(address).await?.next();
    first.ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// Veille runs, and its dashboard answers. Its socket first: it alone can open it, while its port,
/// once free, may have been taken by another program.
pub async fn check(settings: &Settings) -> Result<()> {
    let socket = &settings.socket;
    agent_socket::check(socket).with_context(|| socket.display().to_string())?;
    let address = current(settings).context("the address of the dashboard is unknown")?;
    // Without the password, "401" is the expected answer: it proves that the program runs its tasks.
    let request = direct_client([])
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
    url(settings).await
}

/// In the format that most assistants read. The access opens at once, without a restart.
pub async fn assistant_settings(settings: &Settings) -> Result<String> {
    ready(settings).await?;
    let url = format!("http://{}{}", local(settings).await?, assistants::PATH);
    let key = credentials::admit_assistants(settings.assistant_key.as_ref())?;
    let authorization = format!("Bearer {}", key.expose_secret());
    let veille = json!({"type": "http", "url": url, "headers": {"Authorization": authorization}});
    Ok(serde_json::to_string_pretty(
        &json!({"mcpServers": {"veille": veille}}),
    )?)
}

/// The address for a program of this machine. That of all its networks is not one to connect to. In IPv6, it may leave
/// the port of IPv4 to another program.
async fn local(settings: &Settings) -> io::Result<SocketAddr> {
    let mut address = resolve(&current(settings)?).await?;
    if address.ip().is_unspecified() {
        let ipv6 = IpAddr::V6(Ipv6Addr::LOCALHOST);
        address.set_ip(if address.is_ipv6() { ipv6 } else { HOST });
    }
    Ok(address)
}

/// One click opens the dashboard: the address holds the password.
async fn url(settings: &Settings) -> Result<String> {
    let address = local(settings).await?;
    let password = credentials::password(settings.password.as_ref())?;
    let password = utf8_percent_encode(password.expose_secret(), NON_ALPHANUMERIC);
    Ok(format!("http://{ACCOUNT}:{password}@{address}/"))
}

/// The password only goes to a terminal, never to a log.
pub async fn announce(settings: &Settings) -> Result<()> {
    if io::stderr().is_terminal() {
        info!("Veille is ready: {}", url(settings).await?);
    } else {
        info!(
            "Veille is ready. For its address and its password: \"veille url\", in its container if it has one, or \
             \"php artisan veille:url\" or \"php bin/console veille:url\" if the application started it"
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
    async fn a_program_of_this_machine_gets_the_address_where_veille_listens() {
        for (listen, reached) in [
            ("127.0.0.1:8345", "127.0.0.1:8345"),
            ("0.0.0.0:8345", "127.0.0.1:8345"),
            ("[::]:8345", "[::1]:8345"),
            ("[::1]:8345", "[::1]:8345"),
            ("127.0.0.2:8345", "127.0.0.2:8345"),
        ] {
            let settings = Settings::from_args(&["--listen", listen]);
            assert_eq!(
                local(&settings).await.unwrap().to_string(),
                reached,
                "{listen}"
            );
        }
    }

    #[tokio::test]
    async fn a_name_leads_to_the_address_where_veille_listens() {
        let listener = bind("localhost:0").await.unwrap();
        let listen = format!("localhost:{}", listener.local_addr().unwrap().port());
        let settings = Settings::from_args(&["--listen", &listen]);
        assert_eq!(
            local(&settings).await.unwrap(),
            listener.local_addr().unwrap()
        );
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
