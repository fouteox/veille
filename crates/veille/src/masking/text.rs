/// A text that may have been cut.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Text {
    pub value: String,
    pub is_cut: bool,
}

impl Text {
    /// A single line, without control characters.
    pub fn line(text: &str, max_bytes: usize) -> Self {
        let (start, is_cut) = start(text, max_bytes);
        Self {
            value: start.replace(char::is_control, " "),
            is_cut,
        }
    }
}

/// The start of a text, without half a character at its end, and whether something is missing.
pub(super) fn start(text: &str, max_bytes: usize) -> (&str, bool) {
    let (start, rest) = text.split_at(text.floor_char_boundary(max_bytes));
    (start, !rest.is_empty())
}
