//! Finds words in lines.
use super::{
    block::{Block, Line},
    filter,
};
use memchr::memmem::Finder;

/// Beyond, the next words are left out.
const MAX_WORDS: usize = 16;

struct Word(Finder<'static>);

impl Word {
    fn new(text: &str) -> Self {
        Self(Finder::new(text).into_owned())
    }

    /// Whether this text holds this word. A number is not found inside another one.
    fn is_in(&self, text: &str) -> bool {
        let (text, word) = (text.as_bytes(), self.0.needle());
        let is_digit = |byte: Option<&u8>| byte.is_some_and(u8::is_ascii_digit);
        let mut from = 0;
        while let Some(place) = text.get(from..).and_then(|rest| self.0.find(rest)) {
            let place = from + place;
            let before = place.checked_sub(1).and_then(|before| text.get(before));
            let after = text.get(place + word.len());
            let ends = [(word.first(), before), (word.last(), after)];
            if !ends
                .iter()
                .any(|(end, next)| is_digit(*end) && is_digit(*next))
            {
                return true;
            }
            from = place + 1;
        }
        false
    }
}

/// Words that a line must all hold, in any order and whatever their case.
pub struct Words {
    /// The longest first: it is often the rarest.
    words: Vec<Word>,
    tokens: Vec<u64>,
}

impl Words {
    pub fn new(query: &str) -> Self {
        let query = filter::fold(query);
        let mut words = query.split_whitespace().take(MAX_WORDS).collect::<Vec<_>>();
        words.sort_by_key(|word| std::cmp::Reverse(word.len()));
        Self {
            tokens: words.iter().copied().flat_map(filter::tokens).collect(),
            words: words.into_iter().map(Word::new).collect(),
        }
    }

    pub fn may_be_in(&self, filter: &[u8]) -> bool {
        filter::may_hold(filter, &self.tokens)
    }

    fn are_in(&self, text: &str) -> bool {
        self.words.iter().all(|word| word.is_in(text))
    }

    /// The lines of this block that hold every word, each with its place.
    pub fn lines<'a>(&self, block: &'a Block) -> Vec<(i64, Line<'a>)> {
        let texts = filter::fold(block.texts());
        // A block read for nothing is known at once: line by line, it would take four times longer.
        if !self.are_in(&texts) {
            return Vec::new();
        }
        let lines = (0..).zip(block.lines()).zip(texts.lines());
        let held = lines.filter(|(_, text)| self.are_in(text));
        held.map(|(line, _)| line).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{super::block::write, *};

    fn search(query: &str) -> Vec<i64> {
        let texts = [
            "Order 290255 paid by user 4821",
            "ÉTÉ: order 1290255 REFUSED, 290255x",
            "Timeout after 30s for v12b",
            "Order 29025 paid",
            "İstanbul 290255",
            "ΤΥΠΟΣ:Α",
        ];
        let lines = texts.map(|text| Line {
            text,
            ..Line::default()
        });
        let block = Block::read(&write(&lines, false).unwrap()).unwrap();
        let words = Words::new(query);
        let found = words.lines(&block).into_iter().map(|(place, _)| place);
        let found = found.collect::<Vec<_>>();
        let filter = filter::write(filter::tokens(&filter::fold(&texts.join("\n"))).collect());
        assert!(found.is_empty() || words.may_be_in(&filter), "{query}");
        found
    }

    #[test]
    fn a_line_holds_every_word_in_any_order_and_case() {
        assert_eq!(search(""), [0, 1, 2, 3, 4, 5]);
        assert_eq!(search(" \t"), [0, 1, 2, 3, 4, 5]);
        assert_eq!(search("ORDER"), [0, 1, 3]);
        assert_eq!(search("paid order"), [0, 3]);
        assert_eq!(search("order refused"), [1]);
        assert_eq!(search("été"), [1]);
        assert_eq!(search("imeou"), [2]);
        assert_eq!(search("İstanbul"), [4]);
        assert_eq!(search("τυπος"), [5]);
        assert_eq!(search("order missing"), [] as [i64; 0]);
        // Too many words: the last ones are left out.
        assert_eq!(search(&("paid ".repeat(15) + "4821 missing")), [0]);
    }

    #[test]
    fn a_number_is_found_whole() {
        assert_eq!(search("290255"), [0, 1, 4]);
        assert_eq!(search("29025"), [3]);
        assert_eq!(search("user 4821"), [0]);
        assert_eq!(search("482"), [] as [i64; 0]);
        assert_eq!(search("30s"), [2]);
        assert_eq!(search("0s"), [] as [i64; 0]);
        assert_eq!(search("v12"), [2]);
        assert_eq!(search("v1"), [] as [i64; 0]);
    }
}
