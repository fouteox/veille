use super::Origin;
use crate::masking::{self, Call, Text};
use laravel::http::client;
use veille_protocol::{MASKED_MESSAGE, MAX_EXCEPTION_CLASS};

/// An error that the application reported or logged.
pub(crate) enum Failure {
    /// With its text: only the application can write it, which may need its settings or its language.
    Error(laravel::Error, String),
    Log {
        message: String,
        file: String,
        line: u32,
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
            // An outgoing request that fails keeps the whole response.
            Self::Error(error, message) => {
                let response = error.downcast_ref().and_then(client::Error::response);
                STACK + message.len() + response.map_or(0, |response| response.bytes().len())
            }
            Self::Log { message, .. } => message.len(),
        }
    }

    pub(super) fn report(&self, origin: &Origin) -> Report {
        let (class, message, stack) = match self {
            Self::Error(error, message) => (error.type_name(), message, stack(error)),
            Self::Log {
                message,
                file,
                line,
            } => {
                let place = masking::place(file, *line);
                ("Log::error", message, masking::stack(place, &[]))
            }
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

/// Finding the names of the calls is slow, and done only here.
fn stack(error: &laravel::Error) -> Text {
    let calls = error.frames().into_iter().map(|frame| Call {
        place: frame
            .file
            .map(|file| place(&file, frame.line.unwrap_or(0), frame.in_app)),
        function: frame.function,
    });
    let calls = calls.collect::<Vec<_>>();
    // Kept with the error, it is the line of the application, even for an error of the framework.
    let origin = error.location().map(masking::caller);
    let origin = origin.or_else(|| calls.first()?.place.clone());
    masking::stack(origin.unwrap_or_default(), &calls)
}
