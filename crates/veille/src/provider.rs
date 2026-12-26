use crate::{
    config::Veille,
    entry::Origin,
    recorder::{self, Lines, schedule},
    transport::Transport,
    worker,
};
use laravel::{
    auth::Authenticatable,
    config::{Config, Env},
    container::{Container, Registrar},
    db,
    event::Dispatcher,
    foundation::ServiceProvider,
};
use std::{
    future::{self, Future},
    path::{Path, PathBuf},
};

/// Records the requests, jobs, commands and scheduled tasks of the application.
#[derive(Debug, Default)]
pub struct VeilleServiceProvider {
    /// Each listens to the users of one type.
    users: Vec<fn(&mut Dispatcher)>,
}

impl VeilleServiceProvider {
    /// Everything is read from the settings of the application: see [`Veille`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Counts how many users of this type meet an error. Veille only receives a fingerprint of their account.
    #[must_use]
    pub fn users<U: Authenticatable>(mut self) -> Self {
        self.users.push(|events| {
            events.listen_at_dispatch(recorder::authenticated::<U>);
        });
        self
    }
}

/// Where to send what the application does, if it wants to and if this system has the socket of Veille.
fn destination(config: &Config) -> Option<PathBuf> {
    if !cfg!(unix) {
        return None;
    }
    let settings = config.section::<Veille>();
    settings.destination(&config.app.env).map(Path::to_path_buf)
}

impl ServiceProvider for VeilleServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        let Some(socket) = destination(app.config()) else {
            return;
        };
        let settings = app.config().section::<Veille>().clone();
        let machine = || gethostname::gethostname().to_string_lossy().into_owned();
        let name = settings
            .app_name
            .unwrap_or_else(|| app.config().app.name.clone());
        let origin = Origin {
            server: settings.server_name.unwrap_or_else(machine),
            release: settings.release,
            root: app.config().app.base_path.to_string_lossy().into_owned(),
            masks_messages: settings.mask_messages,
        };
        let lines = match (settings.mask_messages, settings.logs) {
            // Entirely masked, a line would say nothing.
            (true, _) => Lines::None,
            (_, false) => Lines::BeforeAnError,
            (_, true) => Lines::All,
        };
        let queue = worker::start(Transport::new(socket.clone(), &name), origin);
        let logging = &app.config().logging;
        let layer = recorder::layer(queue.clone(), settings.sample_percent, lines, logging);
        // Dropped with the application.
        app.instance(queue.last_entries(socket));
        app.logging().layer(layer);
        app.errors()
            .capture_backtraces(true)
            .report_all(recorder::reporter(queue.clone(), lines));
        let events = app.events();
        events
            .listen_at_dispatch(recorder::job_processed)
            .listen_at_dispatch(schedule::starting)
            .listen_at_dispatch(schedule::finished)
            .listen_at_dispatch(schedule::failed);
        for listen in &self.users {
            listen(events);
        }
        app.schedule()
            .call(move || schedule::announce(queue.clone()))
            .every_minute()
            .name(schedule::ANNOUNCEMENT);
    }

    fn boot(&self, app: &Container) -> impl Future<Output = laravel::Result<()>> {
        if destination(app.config()).is_some() {
            db::listen(recorder::query);
        }
        future::ready(Ok(()))
    }
}
