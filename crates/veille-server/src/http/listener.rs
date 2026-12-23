//! Serves the connections of an address. The servers of the ecosystem (`axum::serve`, `axum-server`) do not limit
//! their number.
use crate::{certificate::Authority, network, protocol::INGEST_HEADER_TIMEOUT};
use anyhow::Result;
use axum::{Router, serve::Listener};
use hyper::server::conn::http1;
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use rustls::ServerConfig;
use std::{sync::Arc, time::Duration};
use tokio::{
    net::TcpListener,
    sync::{Semaphore, watch},
    time::{sleep, timeout},
};
use tokio_rustls::TlsAcceptor;
use tracing::error;

/// Twice a day, without interrupting the open connections.
const RENEWAL: Duration = Duration::from_hours(12);
/// Time left to a relay to set up the encryption.
const HANDSHAKE: Duration = Duration::from_secs(3);
/// For each address. An active relay always uses one, and each replica of the application has its own relay.
const CONNECTIONS: usize = 256;

fn http() -> http1::Builder {
    let mut builder = http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .max_headers(40)
        .max_buf_size(16 << 10)
        .header_read_timeout(INGEST_HEADER_TIMEOUT);
    builder
}

fn acceptor(authority: &Authority) -> Result<TlsAcceptor> {
    let (certificate, key) = authority.issue()?;
    let config = ServerConfig::builder_with_provider(network::tls_provider())
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_single_cert(vec![certificate], key)?;
    Ok(Arc::new(config).into())
}

/// The current certificate, replaced long before its end.
pub fn certificates(authority: Authority) -> Result<watch::Receiver<TlsAcceptor>> {
    let (renewal, current) = watch::channel(acceptor(&authority)?);
    tokio::spawn(async move {
        loop {
            sleep(RENEWAL).await;
            match acceptor(&authority) {
                Ok(acceptor) => _ = renewal.send(acceptor),
                Err(error) => error!("the certificate was not renewed: {error:#}"),
            }
        }
    });
    Ok(current)
}

pub async fn accept(
    mut listener: TcpListener,
    router: Router,
    tls: Option<watch::Receiver<TlsAcceptor>>,
) -> Result<()> {
    let http = http();
    let limit = Arc::new(Semaphore::new(CONNECTIONS));
    loop {
        let permit = limit.clone().acquire_owned().await?;
        // Axum waits when there are no file descriptors left, without closing the server.
        let (socket, _) = Listener::accept(&mut listener).await;
        let acceptor = tls.as_ref().map(|current| current.borrow().clone());
        let http = http.clone();
        let service = TowerToHyperService::new(router.clone());
        tokio::spawn(async move {
            let _permit = permit;
            let _ = socket.set_nodelay(true);
            let Some(acceptor) = acceptor else {
                let _ = http.serve_connection(TokioIo::new(socket), service).await;
                return;
            };
            if let Ok(Ok(stream)) = timeout(HANDSHAKE, acceptor.accept(socket)).await {
                let _ = http.serve_connection(TokioIo::new(stream), service).await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{io::AsyncWriteExt, time::Instant};

    #[tokio::test(start_paused = true)]
    async fn a_new_reader_does_not_extend_another_header_deadline() {
        async fn stalled(start: Instant, delay: Duration) -> Duration {
            sleep(delay).await;
            let (mut client, end) = tokio::io::duplex(1024);
            client.write_all(b"GET / HTTP/1.1\r\n").await.unwrap();
            let service = TowerToHyperService::new(Router::new());
            let served = http().serve_connection(TokioIo::new(end), service);
            assert!(served.await.unwrap_err().is_timeout());
            start.elapsed()
        }
        let start = Instant::now();
        let gap = Duration::from_secs(4);
        let (first, second) = tokio::join!(stalled(start, Duration::ZERO), stalled(start, gap));
        let limit = INGEST_HEADER_TIMEOUT;
        for elapsed in [first, second.saturating_sub(gap)] {
            assert!(
                (limit..=limit + Duration::from_millis(2)).contains(&elapsed),
                "{elapsed:?}"
            );
        }
    }
}
