//! Finds words in lines.
use super::{
    block::{Block, Line},
    filter,
};
use memchr::memmem::Finder;
use std::cmp::Reverse;

struct Word(Finder<'static>);

impl Word {
    fn new(text: &str) -> Self {
        Self(Finder::new(text).into_owned())
    }

    /// The first place of this word from there. A number is not found inside another one.
    fn find(&self, text: &[u8], mut from: usize) -> Option<usize> {
        let word = self.0.needle();
        let is_digit = |byte: Option<&u8>| byte.is_some_and(u8::is_ascii_digit);
        loop {
            let place = from + self.0.find(text.get(from..)?)?;
            let before = place.checked_sub(1).and_then(|before| text.get(before));
            let after = text.get(place + word.len());
            let ends = [(word.first(), before), (word.last(), after)];
            if !ends
                .iter()
                .any(|(end, next)| is_digit(*end) && is_digit(*next))
            {
                return Some(place);
            }
            from = place + 1;
        }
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
        let mut words = query.split_whitespace().collect::<Vec<_>>();
        // Nothing limits their number but the length of an address: search each one once.
        words.sort_unstable_by_key(|word| (Reverse(word.len()), *word));
        words.dedup();
        Self {
            tokens: words.iter().copied().flat_map(filter::tokens).collect(),
            words: words.into_iter().map(Word::new).collect(),
        }
    }

    pub fn may_be_in(&self, filter: &[u8]) -> bool {
        filter::may_hold(filter, &self.tokens)
    }

    /// The lines of this block that hold every word, each with its place.
    pub fn lines<'a>(&self, block: &'a Block) -> Vec<(usize, Line<'a>)> {
        let lines = block.lines().enumerate();
        let Some((first, others)) = self.words.split_first() else {
            return lines.collect();
        };
        let texts = filter::fold(block.texts());
        let texts = texts.as_bytes();
        let mut places = Vec::new();
        // From one line with the first word to the next: one by one, the lines would take three times longer.
        let (mut start, mut line) = (0, 0);
        while let Some(found) = first.find(texts, start) {
            let passed = texts.get(start..found).unwrap_or_default();
            line += memchr::memchr_iter(b'\n', passed).count();
            start += memchr::memrchr(b'\n', passed).map_or(0, |end| end + 1);
            let rest = texts.get(found..).unwrap_or_default();
            let end = memchr::memchr(b'\n', rest).map_or(texts.len(), |end| found + end);
            let text = texts.get(start..end).unwrap_or_default();
            if others.iter().all(|word| word.find(text, 0).is_some()) {
                places.push(line);
            }
            start = end + 1;
            line += 1;
        }
        let count = places.len();
        let mut places = places.into_iter().peekable();
        let held = lines.filter(|(line, _)| places.next_if_eq(line).is_some());
        // Nothing is read after the last one, which is often in no block at all.
        held.take(count).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{super::block::write, *};

    fn search(query: &str) -> Vec<usize> {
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
        assert_eq!(search("order missing"), [] as [usize; 0]);
        // However many words, none is left out.
        assert_eq!(search(&("paid ".repeat(15) + "4821 order")), [0]);
        let words = "o r d e or rd de er ord rde der orde rder order pa ai id";
        assert_eq!(search(&format!("{words} 4821")), [0]);
        assert_eq!(search(&format!("{words} 4822")), [] as [usize; 0]);
    }

    #[test]
    fn a_number_is_found_whole() {
        assert_eq!(search("290255"), [0, 1, 4]);
        assert_eq!(search("29025"), [3]);
        assert_eq!(search("user 4821"), [0]);
        assert_eq!(search("482"), [] as [usize; 0]);
        assert_eq!(search("30s"), [2]);
        assert_eq!(search("0s"), [] as [usize; 0]);
        assert_eq!(search("v12"), [2]);
        assert_eq!(search("v1"), [] as [usize; 0]);
    }
}
