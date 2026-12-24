//! One program: Veille itself, or the relay that runs next to an application on another machine.
mod agent_socket;
mod alerts;
mod certificate;
mod cli;
mod clock;
mod credentials;
mod http;
mod ingest;
mod kubernetes;
mod logging;
mod losses;
mod network;
mod open_files;
mod privileges;
mod protocol;
mod relay;
mod secret_file;
mod server;
mod shutdown;
mod storage;

use anyhow::{Result, bail};
use cli::{Cli, Command, Settings};
use std::io::Write;

/// A single thread serves the connections. SQLite has its own.
fn block_on(work: impl Future<Output = Result<()>>) -> Result<()> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(work)
}

fn main() -> Result<()> {
    logging::start();
    let Cli { command, settings } = cli::read();
    // The address of another Veille makes this program its relay, without any dashboard, alert or data.
    let relay = settings.server.is_some();
    match command {
        None => block_on(serve(settings)),
        Some(Command::Health) if relay => Ok(agent_socket::check(&settings.socket)?),
        Some(_) if relay => bail!("this program is a relay: ask the Veille of VEILLE_SERVER"),
        Some(Command::Health) => {
            privileges::enter_data_folder(&settings.data)?;
            block_on(server::check(&settings))
        }
        Some(Command::Url) => {
            privileges::enter_data_folder(&settings.data)?;
            block_on(async { print(&http::address::ready_url(&settings).await?) })
        }
        Some(Command::RelayEnv { host }) => {
            privileges::enter_data_folder(&settings.data)?;
            print(&credentials::relay_env(&settings, &host)?)
        }
        Some(Command::Mcp { revoke: true }) => {
            privileges::enter_data_folder(&settings.data)?;
            print(
                if credentials::revoke_assistants(settings.assistant_key.as_ref())? {
                    "The assistants no longer have access."
                } else {
                    "No assistant had access."
                },
            )
        }
        Some(Command::Mcp { revoke: false }) => {
            privileges::enter_data_folder(&settings.data)?;
            block_on(async { print(&http::address::assistant_settings(&settings).await?) })
        }
        Some(Command::TestAlerts) => {
            let channels = alerts::channels(&settings)?;
            let dashboard = alerts::dashboard(&settings)?;
            block_on(async { print(&alerts::test(&channels, dashboard).await?) })
        }
    }
}

/// The account changes before any other thread starts: each thread has its own.
async fn serve(settings: Settings) -> Result<()> {
    open_files::allow_many();
    let stop = shutdown::Requests::listen()?;
    let relay = settings.server.is_some();
    if !relay {
        privileges::own_data_folder(&settings.data)?;
    }
    let socket = privileges::open_socket(&settings.socket)?;
    if relay {
        relay::run(settings, socket, stop).await
    } else {
        server::run(settings, socket, stop).await
    }
}

fn print(text: &str) -> Result<()> {
    Ok(writeln!(std::io::stdout(), "{}", text.trim_end())?)
}
