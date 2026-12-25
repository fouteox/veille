//! The calls that led to an error, in the form that every agent gives them, see `docs/protocol.md`.
use super::Text;
use std::panic::Location;
use veille_protocol::MAX_STACK;

const MAX_LINE: usize = 1024;
/// Room taken by the line that announces omitted calls.
const OMISSION: usize = 32;
const INTERNAL: &str = "[internal]";

/// A call: the function in progress, and where it is.
pub(crate) struct Call {
    pub function: Option<String>,
    /// Where it is, as given by [`place`].
    pub place: Option<String>,
}

/// A line of code. The folder where the application was compiled is left out, as well as that of Cargo.
pub(crate) fn place(file: &str, line: u32) -> String {
    let after = |folder: &str| file.split_once(folder).map(|(_, path)| path);
    let dependency = after("/registry/src/")
        .and_then(|path| path.split_once('/'))
        .map(|(_, path)| path)
        .or_else(|| after("/git/checkouts/"))
        // The folder of "cargo vendor" holds crates, unlike a module with this name.
        .or_else(|| after("/vendor/").filter(|path| path.contains("/src/")));
    if let Some(path) = dependency {
        return format!("vendor/{path}:{line}");
    }
    if file.starts_with("/rustc/") || file.contains("/rustlib/src/") {
        return INTERNAL.to_owned();
    }
    match file.rsplit_once("/src/") {
        Some((_, path)) if file.starts_with('/') => format!("src/{path}:{line}"),
        None if file.starts_with('/') => {
            format!(
                "[external]/{}:{line}",
                file.rsplit('/').next().unwrap_or(file)
            )
        }
        _ => format!("{file}:{line}"),
    }
}

pub(crate) fn caller(location: &Location) -> String {
    place(location.file(), location.line())
}

/// Whether a line is in the code of the application, not in its dependencies.
pub(crate) fn is_application(line: &str) -> bool {
    !line.starts_with('[') && !line.starts_with("vendor/")
}

pub(crate) fn is_laravel(line: &str) -> bool {
    line.starts_with("vendor/laravel-rust")
}

/// The compiler often puts the body of a route in the function of Laravel that calls it.
fn route(name: &str) -> &str {
    let route = name.split_once(" as laravel::routing::handler::Handler<");
    let route = route.and_then(|(route, _)| route.strip_prefix('<'));
    route.unwrap_or(name)
}

/// The function that the application named, around a closure. A name without its module starts with `{`.
pub(crate) fn named_function(name: &str) -> &str {
    let mut named = route(name);
    while let Some((parent, _)) = named
        .strip_suffix('}')
        .and_then(|name| name.rsplit_once("::{"))
    {
        named = parent;
    }
    named
}

/// A function that the application did not name ends with `{closure}`.
fn function(name: &str) -> String {
    let mut named = route(name);
    // The body of an async function is its first closure, which only the compiler knows.
    while let Some(parent) = named.strip_suffix("::{closure#0}") {
        named = parent;
    }
    let parent = if named.starts_with('{') {
        Some("")
    } else {
        named
            .strip_suffix('}')
            .and_then(|name| name.rsplit_once('{'))
            .map(|(parent, _)| parent)
    };
    parent.map_or_else(|| named.to_owned(), |parent| format!("{parent}{{closure}}"))
}

/// Where the error comes from, then each call with the function that was called there.
pub(crate) fn stack(origin: String, calls: &[Call]) -> Text {
    let called = calls
        .iter()
        .map(|call| call.function.as_deref().map(function));
    let places = calls.iter().skip(1).map(|call| call.place.as_deref());
    let calls = called.zip(places).map(|(function, place)| {
        let place = place.unwrap_or(INTERNAL);
        format!("{place} {}", function.unwrap_or_default())
    });
    let lines = std::iter::once(origin).chain(calls);
    join(
        &lines
            .map(|line| Text::line(&line, MAX_LINE).value)
            .collect::<Vec<_>>(),
    )
}

/// A stack that is too long loses the calls of the dependencies first, starting with the furthest. It is cut when
/// a line of the application is missing.
fn join(lines: &[String]) -> Text {
    let mut size = lines.iter().map(|line| line.len() + 1).sum::<usize>();
    let mut calls = lines.iter().map(|line| (line, false)).collect::<Vec<_>>();
    let mut is_next_omitted = false;
    // The first line is always kept.
    for (line, is_omitted) in calls.iter_mut().skip(1).rev() {
        *is_omitted = size > MAX_STACK && !is_application(line);
        if *is_omitted {
            size -= line.len() + 1;
            size += if is_next_omitted { 0 } else { OMISSION };
        }
        is_next_omitted = *is_omitted;
    }
    let mut stack = String::new();
    for run in calls.chunk_by(|(_, first), (_, next)| *first && *next) {
        let line = match run {
            [(line, false)] => line.as_str(),
            [_] => "[1 frame omitted]",
            _ => &format!("[{} frames omitted]", run.len()),
        };
        if stack.len() + line.len() + 1 > MAX_STACK {
            return Text {
                value: stack,
                is_cut: true,
            };
        }
        if !stack.is_empty() {
            stack.push('\n');
        }
        stack.push_str(line);
    }
    Text {
        value: stack,
        is_cut: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(file: &str, function: &str) -> Call {
        Call {
            function: Some(function.to_owned()),
            place: Some(place(file, 7)),
        }
    }

    #[test]
    fn a_place_shows_no_folder_of_the_machine_that_compiled_it() {
        for (file, expected) in [
            ("src/http/orders.rs", "src/http/orders.rs:7"),
            ("/home/dana/shop/src/http/orders.rs", "src/http/orders.rs:7"),
            ("/usr/src/app/src/main.rs", "src/main.rs:7"),
            ("crates/billing/src/lib.rs", "crates/billing/src/lib.rs:7"),
            (
                "/root/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/tokio-1.50.0/src/lib.rs",
                "vendor/tokio-1.50.0/src/lib.rs:7",
            ),
            (
                "/root/.cargo/git/checkouts/shop-1a2b/3c4d/src/lib.rs",
                "vendor/shop-1a2b/3c4d/src/lib.rs:7",
            ),
            // After "cargo vendor", which is not a folder of the application with this name.
            (
                "/usr/src/app/vendor/laravel-rust-cache/src/cache.rs",
                "vendor/laravel-rust-cache/src/cache.rs:7",
            ),
            ("/usr/src/app/src/vendor/mod.rs", "src/vendor/mod.rs:7"),
            ("/rustc/20ddd0171/library/core/src/option.rs", "[internal]"),
            ("/home/dana/shop/build.rs", "[external]/build.rs:7"),
        ] {
            assert_eq!(place(file, 7), expected);
        }
    }

    #[test]
    fn each_line_names_the_function_called_there() {
        let calls = [
            call("src/orders.rs", "shop::orders::refuse"),
            call("src/orders.rs", "shop::orders::store::{closure#0}"),
            Call {
                function: Some("std::rt::lang_start".to_owned()),
                place: None,
            },
        ];
        assert_eq!(
            stack("src/orders.rs:3".to_owned(), &calls).value,
            "src/orders.rs:3\nsrc/orders.rs:7 shop::orders::refuse\n[internal] shop::orders::store"
        );
        assert_eq!(stack("src/a.rs:1".to_owned(), &[]).value, "src/a.rs:1");
    }

    #[test]
    fn a_function_without_a_name_says_so() {
        for (name, expected) in [
            ("shop::main", "shop::main"),
            // The body of an async function.
            ("<shop::Job>::handle::{closure#0}", "<shop::Job>::handle"),
            ("shop::routes::{closure#4}", "shop::routes::{closure}"),
            (
                "shop::routes::{closure#4}::{closure#0}",
                "shop::routes::{closure}",
            ),
            (
                "<shop::orders::store as laravel::routing::handler::Handler<()>>::into_method_router::{closure#0}",
                "shop::orders::store",
            ),
            (
                "<shop::routes::{closure#4} as laravel::routing::handler::Handler<()>>::into_method_router::{closure#0}",
                "shop::routes::{closure}",
            ),
            // With `debug = "line-tables-only"`, a function does not have its path.
            ("{async_fn#0}", "{closure}"),
            ("{async_block#1}<shop::Order>", "{closure}"),
            (
                "run::<shop::routes::{closure#4}>",
                "run::<shop::routes::{closure#4}>",
            ),
        ] {
            assert_eq!(function(name), expected);
        }
    }

    #[test]
    fn omitted_calls_are_counted_between_two_lines_of_the_application() {
        let dependency = |name: &str| call(&format!("/registry/src/x/{name}"), "poll::<Request>");
        let mut calls = vec![call("src/a.rs", "f")];
        calls.extend((0..500).map(|_| dependency("a.rs")));
        calls.push(call("src/b.rs", "f"));
        calls.extend((0..300).map(|_| dependency("b.rs")));
        calls.push(call("src/c.rs", "f"));
        let stack = stack("src/a.rs:7".to_owned(), &calls);
        assert!(!stack.is_cut && stack.value.len() <= MAX_STACK);
        let (kept, outline): (Vec<_>, Vec<_>) = stack
            .value
            .lines()
            .partition(|line| line.starts_with("vendor/a.rs"));
        let omitted = format!("[{} frames omitted]", 500 - kept.len());
        let expected = [
            "src/a.rs:7",
            &omitted,
            "src/b.rs:7 poll::<Request>",
            "[300 frames omitted]",
            "src/c.rs:7 poll::<Request>",
        ];
        assert_eq!(outline, expected);
    }

    #[test]
    fn a_stack_keeps_all_that_fits() {
        let first = |size| "a".repeat(size);
        // With its end, each of these lines takes 100 bytes, among 8,192.
        let dependency = format!("vendor/{}", "d".repeat(92));
        let application = "b".repeat(99);
        for (size, dependencies, kept, omitted) in [
            (91, 80, 80, ""),
            (92, 80, 79, "[1 frame omitted]\n"),
            (91, 81, 79, "[2 frames omitted]\n"),
        ] {
            let mut lines = vec![dependency.clone(); dependencies];
            lines.insert(0, first(size));
            lines.push(application.clone());
            let kept = format!("{dependency}\n").repeat(kept);
            let expected = format!("{}\n{kept}{omitted}{application}", first(size));
            let stack = join(&lines);
            assert_eq!((stack.value, stack.is_cut), (expected, false));
        }
        for (size, is_cut) in [(92, false), (93, true)] {
            let mut lines = vec![application.clone(); 81];
            lines.insert(0, first(size));
            let stack = join(&lines);
            assert_eq!(
                (stack.value.len(), stack.is_cut),
                (8192 - usize::from(is_cut) * 99, is_cut)
            );
        }
    }

    #[test]
    fn a_stack_of_the_application_is_cut_between_two_lines() {
        let calls = (0..1000).map(|_| call("src/a.rs", "deep"));
        let stack = stack("src/a.rs:7".to_owned(), &calls.collect::<Vec<_>>());
        assert!(stack.is_cut && stack.value.len() <= MAX_STACK);
        assert!(stack.value.ends_with("\nsrc/a.rs:7 deep"));
    }
}
