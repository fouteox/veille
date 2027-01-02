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

use anyhow::{Result, ensure};
use cli::{Cli, Command, Settings};
use std::io::Write;

/// A single thread serves the connections. SQLite has its own.
fn block_on(work: impl Future<Output = Result<()>>) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let done = runtime.block_on(work);
    // Dropped, it would wait without any limit for what SQLite is doing. An unfinished write is undone.
    runtime.shutdown_background();
    done
}

fn main() -> Result<()> {
    logging::start();
    let Cli { command, settings } = cli::read();
    let Some(command) = command else {
        return block_on(serve(settings));
    };
    // The address of another Veille makes this program its relay, without any dashboard, alert or data.
    if settings.server.is_some() {
        ensure!(
            command == Command::Health,
            "this program is a relay: ask the Veille of VEILLE_SERVER"
        );
        return Ok(agent_socket::check(&settings.socket)?);
    }
    // The channels are in the settings: their test needs no installation.
    if command != Command::TestAlerts {
        privileges::enter_data_folder(&settings.data)?;
    }
    match command {
        Command::Health => block_on(http::address::check(&settings)),
        Command::Url => block_on(async { print(&http::address::ready_url(&settings).await?) }),
        Command::RelayEnv { host } => print(&credentials::relay_env(&settings, &host)?),
        Command::Mcp { revoke: true } => print(
            if credentials::revoke_assistants(settings.assistant_key.as_ref())? {
                "The assistants no longer have access."
            } else {
                "No assistant had access here. If the settings of Veille have VEILLE_ASSISTANT_KEY, remove or change it, \
                 then restart Veille."
            },
        ),
        Command::Mcp { revoke: false } => {
            block_on(async { print(&http::address::assistant_settings(&settings).await?) })
        }
        Command::TestAlerts => {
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
        // It has no data: its folder does not matter.
        relay::run(settings, socket, stop).await
    } else {
        privileges::reach_data_folder()?;
        storage::keep_temporary_files_here()?;
        server::run(settings, socket, stop).await
    }
}

fn print(text: &str) -> Result<()> {
    Ok(writeln!(std::io::stdout(), "{}", text.trim_end())?)
}
