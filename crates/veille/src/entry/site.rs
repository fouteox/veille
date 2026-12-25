//! Where the application logs an error, and the calls that led there.
use crate::masking::{self, Call, Text};
use std::{cell::RefCell, collections::HashMap, ptr};

/// Far more than the 8 KB of a stack show, except in a recursion.
const MAX_CALLS: usize = 256;
/// Each takes 10 KB at most.
const MAX_KNOWN_STACKS: usize = 256;

thread_local! {
    static KNOWN_STACKS: RefCell<HashMap<Site, Text>> = RefCell::default();
}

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
            calls.len() < MAX_CALLS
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
        KNOWN_STACKS.with_borrow_mut(|known| {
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
        let calls = since_log(calls.collect(), &place, &self.module);
        masking::stack(place, &calls)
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
fn since_log(mut calls: Vec<Call>, place: &str, module: &str) -> Vec<Call> {
    let module = format!("{module}::");
    // The place given by the macro starts at the workspace, and may be longer.
    let is_here = |call: &Call| {
        let known = call.place.as_deref();
        known.is_some_and(|known| place.ends_with(known))
    };
    let is_in_module = |call: &Call| {
        let function = call.function.as_deref().unwrap_or_default();
        function.trim_start_matches('<').starts_with(&module)
    };
    let first = calls.iter().position(is_here);
    let Some(first) = first.or_else(|| calls.iter().position(is_in_module)) else {
        return Vec::new();
    };
    calls.drain(..first);
    // Veille tells apart the errors of a function without a name by their line, which moves at each deployment.
    if let Some(function) = calls.first_mut().and_then(|call| call.function.as_mut()) {
        *function = masking::named_function(function).to_owned();
        if function.starts_with('{') {
            return Vec::new();
        }
    }
    calls
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_logged_by_the_same_calls_keeps_its_stack() {
        #[inline(never)]
        fn site(line: u32) -> Site {
            Site::new("src/a.rs".to_owned(), line, module_path!().to_owned())
        }
        #[inline(never)]
        fn order() -> Site {
            site(1)
        }
        #[inline(never)]
        fn refund() -> Site {
            site(1)
        }
        let known = || KNOWN_STACKS.with_borrow(HashMap::len);
        let stack = order().stack();
        assert!(stack.value.starts_with("src/a.rs:1\n"), "{stack:?}");
        assert!(stack.value.contains("::order\n"), "{stack:?}");
        // The same line, in a function that several others call to log.
        let other = refund().stack();
        assert!(other.value.contains("::refund\n"), "{other:?}");
        assert_eq!(known(), 2);
        let first = site(2);
        for _ in 0..2 {
            assert!(first.stack().value.starts_with("src/a.rs:2\n"));
            assert_eq!(known(), 3);
        }
        for line in 3..600 {
            site(line).stack();
            assert!(known() <= MAX_KNOWN_STACKS);
        }
    }

    #[test]
    fn a_recursion_keeps_a_part_of_its_calls() {
        fn site(depth: usize) -> Site {
            match depth {
                0 => Site::new(String::new(), 1, String::new()),
                _ => std::hint::black_box(site(depth - 1)),
            }
        }
        assert_eq!(site(1_000).calls.len(), MAX_CALLS);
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
            let calls = since_log(calls.collect(), "crates/shop/src/orders.rs:7", module);
            calls.first().and_then(|call| call.function.clone())
        };
        // The lines are known, but not always the modules.
        let here = |function| [LOGGER, MACRO, ("src/orders.rs:7", function)];
        assert_eq!(
            found("shop::orders", &here("store")).as_deref(),
            Some("store")
        );
        // A closure has no name that lasts: its function does.
        for closure in ["store::{closure#2}", "store::{closure#0}::{closure#1}"] {
            let found = found("shop::orders", &here(closure));
            assert_eq!(found.as_deref(), Some("store"));
        }
        for nameless in ["{async_fn#0}", "{async_fn#0}::{closure#1}"] {
            assert_eq!(found("shop::orders", &here(nameless)), None);
        }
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
