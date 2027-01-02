use super::{Origin, Site};
use crate::masking::{self, Call, Text};
use laravel::http::client;
use veille_protocol::{LOGGED_ERROR, MASKED_MESSAGE, MAX_EXCEPTION_CLASS};

/// An error that the application reported or logged.
pub(crate) enum Failure {
    /// With its text: only the application can write it, which may need its settings or its language.
    Error(laravel::Error, String),
    Log {
        message: String,
        site: Site,
    },
}

/// An error, as it is sent: masked, without the folder of the application.
#[derive(Default)]
pub(super) struct Report {
    pub class: String,
    pub message: String,
    pub stack: String,
    pub is_cut: bool,
}

impl Failure {
    /// About what it holds in memory. The addresses of a stack are not known, but their number is.
    pub(super) fn weight(&self) -> usize {
        const STACK: usize = 8 << 10;
        match self {
            // An outgoing request that fails keeps the whole response, which the application may wrap in its own error.
            Self::Error(error, message) => {
                let causes = error.chain().filter_map(|cause| cause.downcast_ref());
                let responses = causes.filter_map(client::Error::response);
                let responses = responses.map(|response| response.bytes().len());
                STACK + message.len() + responses.sum::<usize>()
            }
            Self::Log { message, site } => message.len() + site.weight(),
        }
    }

    /// Whether an error comes again. Several lines of the application may call that of a dependency: then, only the same
    /// message tells it.
    pub(super) fn is_repeated_by(&self, other: &laravel::Error, message: &str) -> bool {
        let Self::Error(error, known) = self else {
            return false;
        };
        let is_ours = |line| masking::is_application(&masking::caller(line));
        error.location() == other.location()
            && error.type_name() == other.type_name()
            && (known == message || other.location().is_some_and(is_ours))
    }

    /// `workflow` names the one that the entry advances.
    pub(super) fn report(&self, origin: &Origin, workflow: Option<&str>) -> Report {
        let (class, message, stack) = match self {
            Self::Error(error, message) => (error.type_name(), message, stack(error, workflow)),
            Self::Log { message, site } => (LOGGED_ERROR, message, site.stack()),
        };
        let class = Text::line(class, MAX_EXCEPTION_CLASS);
        let message = if origin.masks_messages {
            Text::line(MASKED_MESSAGE, usize::MAX)
        } else {
            masking::message(message, &origin.root)
        };
        Report {
            is_cut: class.is_cut || message.is_cut || stack.is_cut,
            class: class.value,
            message: message.value,
            stack: stack.value,
        }
    }
}

/// Laravel already leaves out the folder of Cargo.
pub(super) fn place(file: &str, line: u32, is_in_app: bool) -> String {
    let is_dependency = !is_in_app && !file.starts_with('/');
    let folder = if is_dependency { "vendor/" } else { "" };
    folder.to_owned() + &masking::place(file, line)
}

/// Finding the names of the calls is slow, and never done on a thread of the application.
fn stack(error: &laravel::Error, workflow: Option<&str>) -> Text {
    let calls = error.frames().into_iter().map(|frame| Call {
        place: frame
            .file
            .map(|file| place(&file, frame.line.unwrap_or(0), frame.in_app)),
        function: frame.function,
    });
    let mut calls = calls.collect::<Vec<_>>();
    // Kept with the error, it is the line of the application, even for an error of the framework.
    let origin = error.location().map(masking::caller);
    let origin = origin.or_else(|| calls.first()?.place.clone());
    let origin = origin.unwrap_or_default();
    // The failed steps of all the workflows come from the same line of Laravel.
    if let Some(workflow) = workflow.filter(|_| !masking::is_application(&origin)) {
        let call = Call {
            function: Some(workflow.to_owned()),
            place: None,
        };
        calls.insert(0, call);
    }
    masking::stack(origin, &calls)
}
