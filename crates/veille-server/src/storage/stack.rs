//! Where an error comes from in the code of the application.

use crate::protocol::stack::{CAUSE, EXTERNAL, INTERNAL};

/// How a line that is not from the application starts.
const FOREIGN: [&str; 7] = [
    "vendor/",
    INTERNAL,
    EXTERNAL,
    "public/index.php:",
    "artisan:",
    "bin/console:",
    "src/main.rs:",
];

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// A line that the agent writes in place of the calls it removed from a long stack.
fn is_omission(line: &str) -> bool {
    let count = line.strip_prefix('[').and_then(|rest| {
        rest.strip_suffix(" frame omitted]")
            .or_else(|| rest.strip_suffix(" frames omitted]"))
    });
    count.is_some_and(is_number)
}

/// First line of the application in a stack, or else the one that threw the error.
/// The dashboard folds a stack with the same rule: `protocol/stacks.json` tests both.
pub fn own_line(stack: &str) -> &str {
    let calls = || {
        stack
            .split('\n')
            .filter(|line| !line.starts_with(CAUSE) && !is_omission(line))
    };
    calls()
        .find(|line| !FOREIGN.iter().any(|start| line.starts_with(start)))
        .or_else(|| calls().find(|line| line.starts_with(EXTERNAL)))
        .or_else(|| calls().next())
        .unwrap_or_default()
}

/// File and function of the first line of the application, to gather the occurrences of an error. The line
/// number changes at each deployment, and would make the error look new. An anonymous function has no other
/// name, so it keeps it.
pub fn location(stack: &str) -> String {
    let line = own_line(stack);
    // Each line names the function it calls: the one that contains it is on the next line.
    let mut after = stack.split('\n').skip_while(|other| *other != line).skip(1);
    let caller = after.find(|line| !line.starts_with(CAUSE));
    let function = caller.filter(|line| !is_omission(line)).map_or("", called);
    let file = match split_line_number(line) {
        Some((_, numbered)) if function.ends_with("{closure}") => numbered,
        Some((file, _)) => file,
        None => line,
    };
    format!("{file} {function}").trim_end().into()
}

/// The function that a line names, after its place. Its name can have spaces: `<app::Order as app::Payment>::send`.
fn called(line: &str) -> &str {
    let place = split_line_number(line).map_or("", |(_, numbered)| numbered);
    line.get(place.len()..)
        .and_then(|rest| rest.split_once(' '))
        .map_or("", |(_, name)| name)
}

/// `app/Order.php:12 save` gives `app/Order.php` and `app/Order.php:12`.
fn split_line_number(line: &str) -> Option<(&str, &str)> {
    line.match_indices(':').find_map(|(colon, _)| {
        let rest = line.get(colon + 1..)?;
        let number = rest.split(' ').next()?;
        is_number(number).then_some((line.get(..colon)?, line.get(..=colon + number.len())?))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Case {
        line: String,
        location: String,
        stack: Vec<String>,
    }

    #[test]
    fn a_stack_leads_to_the_code_of_the_application() {
        let cases = include_str!("../../../../protocol/stacks.json");
        let cases = serde_json::from_str::<Vec<Case>>(cases).unwrap();
        assert!(cases.len() > 5);
        for case in cases {
            let stack = case.stack.join("\n");
            assert_eq!(own_line(&stack), case.line);
            assert_eq!(location(&stack), case.location);
        }
    }
}
