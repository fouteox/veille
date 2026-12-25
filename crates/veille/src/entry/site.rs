//! Where the application logs an error, and the calls that led there.
use crate::masking::{self, Call, Text};
use std::{cell::RefCell, collections::HashMap, ptr};

/// Stacks kept with their names, of 8 KB at most.
const MAX_KNOWN_STACKS: usize = 256;

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct Site {
    file: String,
    line: u32,
    /// Its path in Rust, such as `app::http::orders`.
    module: String,
    /// The addresses of the calls in progress, the most recent first. Their names are found on another thread.
    calls: Vec<usize>,
}

impl Site {
    /// Called where the error is logged.
    pub fn new(file: String, line: u32, module: String) -> Self {
        let mut calls = Vec::new();
        backtrace::trace(|call| {
            calls.push(call.ip().addr());
            true
        });
        Self {
            file,
            line,
            module,
            calls,
        }
    }

    pub fn weight(&self) -> usize {
        self.calls.capacity() * size_of::<usize>()
    }

    /// Finding the names takes longer than all the rest, and an application always logs the same errors.
    pub fn stack(&self) -> Text {
        thread_local! {
            static KNOWN: RefCell<HashMap<Site, Text>> = RefCell::default();
        }
        KNOWN.with_borrow_mut(|known| {
            if let Some(stack) = known.get(self) {
                return stack.clone();
            }
            if known.len() >= MAX_KNOWN_STACKS {
                known.clear();
            }
            let stack = self.named();
            known.insert(self.clone(), stack.clone());
            stack
        })
    }

    fn named(&self) -> Text {
        let place = masking::place(&self.file, self.line);
        let calls = self.calls.iter().flat_map(|address| names(*address));
        let calls = calls.collect::<Vec<_>>();
        let calls = since_log(&calls, &place, &self.module);
        masking::stack(place, calls)
    }
}

/// Several calls when the compiler put functions in the one that calls them.
fn names(address: usize) -> Vec<Call> {
    let mut calls = Vec::new();
    backtrace::resolve(ptr::without_provenance_mut(address), |call| {
        let file = call.filename().map(|file| file.to_string_lossy());
        calls.push(Call {
            place: file.map(|file| masking::place(&file, call.lineno().unwrap_or(0))),
            // Without the hash that the compiler adds.
            function: call.name().map(|name| format!("{name:#}")),
        });
    });
    calls
}

/// The first calls are those of the logger. The line finds the function that logs, or its module does in a program
/// compiled without its lines.
fn since_log<'a>(calls: &'a [Call], place: &str, module: &str) -> &'a [Call] {
    let module = format!("{module}::");
    // The place given by the macro starts at the workspace, and may be longer.
    let is_here = |call: &Call| {
        let known = call.place.as_deref();
        known.is_some_and(|known| place.ends_with(known))
    };
    let is_in_module = |call: &Call| function(call).trim_start_matches('<').starts_with(&module);
    let first = calls.iter().position(is_here);
    let first = first.or_else(|| calls.iter().position(is_in_module));
    let calls = first
        .and_then(|first| calls.get(first..))
        .unwrap_or_default();
    // Veille would tell apart the errors of an async function without a name by their line, which moves.
    let is_nameless = calls
        .first()
        .is_some_and(|call| function(call).starts_with('{'));
    if is_nameless { &[] } else { calls }
}

fn function(call: &Call) -> &str {
    call.function.as_deref().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_logged_by_the_same_calls_keeps_its_stack() {
        let mut line = 0;
        let mut site = || {
            line += 1;
            Site::new("src/a.rs".to_owned(), line, module_path!().to_owned())
        };
        let first = site();
        let stack = first.stack();
        let name = "an_error_logged_by_the_same_calls_keeps_its_stack";
        assert!(stack.value.starts_with("src/a.rs:1\n"), "{stack:?}");
        assert!(stack.value.contains(name), "{stack:?}");
        assert_eq!(first.stack(), stack);
        // Forgotten, it is found again.
        for _ in 0..MAX_KNOWN_STACKS {
            assert_ne!(site().stack(), stack);
        }
        assert_eq!(first.stack(), stack);
    }

    #[test]
    fn the_calls_of_the_logger_do_not_hide_the_function_that_logs() {
        const LOGGER: (&str, &str) = ("", "<tracing_core::event::Event>::dispatch");
        const MACRO: (&str, &str) = (
            "vendor/tracing/src/macros.rs:9",
            "shop::orders::store::{closure#1}",
        );
        let found = |module, calls: &[(&str, &str)]| {
            let calls = calls.iter().map(|(place, function)| Call {
                place: Some((*place).to_owned()).filter(|place| !place.is_empty()),
                function: Some((*function).to_owned()),
            });
            let calls = calls.collect::<Vec<_>>();
            let calls = since_log(&calls, "crates/shop/src/orders.rs:7", module);
            calls.first().and_then(|call| call.function.clone())
        };
        // The lines are known, but not always the modules.
        let here = |function| [LOGGER, MACRO, ("src/orders.rs:7", function)];
        assert_eq!(
            found("shop::orders", &here("store")).as_deref(),
            Some("store")
        );
        assert_eq!(found("shop::orders", &here("{async_fn#0}")), None);
        // Only the names are.
        let send = "<shop::orders::Refund as shop::Payment>::send";
        let names = [
            LOGGER,
            ("", "<shop::orders_log::Layer>::write"),
            ("", send),
            ("", "shop::orders::store"),
        ];
        assert_eq!(found("shop::orders", &names).as_deref(), Some(send));
        for unknown in ["shop::users", ""] {
            assert_eq!(found(unknown, &names), None);
        }
    }
}
