use crate::masking::Text;
use veille_protocol::{flag, key};

/// The name of an entry or of a detail, and the key that groups those with the same name.
#[derive(Clone)]
pub(crate) struct Label {
    pub text: String,
    pub key: u64,
    pub flags: u8,
}

impl Label {
    /// Of a text that is already masked. The key is that of the whole text, before it is cut.
    pub fn of(text: &Text, max_bytes: usize) -> Self {
        let line = Text::line(&text.value, max_bytes);
        Self {
            text: line.value,
            key: key(&text.value),
            flags: if text.is_cut || line.is_cut {
                flag::CUT_TEXT
            } else {
                0
            },
        }
    }
}
