//! Finds words in lines.
use super::{block::Block, filter};
use memchr::memmem::Finder;

/// Beyond, the next words are left out.
const MAX_WORDS: usize = 16;

struct Word(Finder<'static>);

impl Word {
    fn new(text: &str) -> Self {
        Self(Finder::new(text).into_owned())
    }

    /// The first place of this word from there. A number is not found inside another one.
    fn find(&self, texts: &[u8], from: usize) -> Option<usize> {
        let word = self.0.needle();
        let is_digit = |byte: Option<&u8>| byte.is_some_and(u8::is_ascii_digit);
        let mut from = from;
        loop {
            let place = from + self.0.find(texts.get(from..)?)?;
            let before = place.checked_sub(1).and_then(|before| texts.get(before));
            let after = texts.get(place + word.len());
            let goes_on = [(word.first(), before), (word.last(), after)];
            if !goes_on
                .into_iter()
                .any(|(end, next)| is_digit(end) && is_digit(next))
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
        let query = query.to_lowercase();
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

    /// The numbers of the lines of this block that hold every word, or `None` when all of them do.
    pub fn lines(&self, block: &Block) -> Option<Vec<usize>> {
        let (first, others) = self.words.split_first()?;
        let texts = block.texts().to_lowercase();
        let texts = texts.as_bytes();
        let mut found = Vec::new();
        // The start of the line, and its number.
        let (mut start, mut number) = (0, 0);
        while let Some(place) = first.find(texts, start) {
            let passed = texts.get(start..place).unwrap_or_default();
            number += memchr::memchr_iter(b'\n', passed).count();
            start += memchr::memrchr(b'\n', passed).map_or(0, |end| end + 1);
            let rest = texts.get(place..).unwrap_or_default();
            let end = memchr::memchr(b'\n', rest).map_or(texts.len(), |end| place + end);
            let line = texts.get(start..end).unwrap_or_default();
            if others.iter().all(|word| word.find(line, 0).is_some()) {
                found.push(number);
            }
            start = end + 1;
            number += 1;
        }
        Some(found)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::block::{Line, write},
        *,
    };

    fn search(query: &str) -> Vec<usize> {
        let texts = [
            "Order 290255 paid by user 4821",
            "ÉTÉ: order 1290255 REFUSED, 290255x",
            "Timeout after 30s for v12b",
            "Order 29025 paid",
            "İstanbul 290255",
        ];
        let lines = texts.map(|text| Line {
            text,
            ..Line::default()
        });
        let block = Block::read(&write(&lines, false).unwrap()).unwrap();
        let words = Words::new(query);
        let found = words.lines(&block);
        let found = found.unwrap_or_else(|| (0..texts.len()).collect());
        let filter = filter::write(filter::tokens(&texts.join("\n").to_lowercase()).collect());
        assert!(found.is_empty() || words.may_be_in(&filter), "{query}");
        found
    }

    #[test]
    fn a_line_holds_every_word_in_any_order_and_case() {
        assert_eq!(search(""), [0, 1, 2, 3, 4]);
        assert_eq!(search(" \t"), [0, 1, 2, 3, 4]);
        assert_eq!(search("ORDER"), [0, 1, 3]);
        assert_eq!(search("paid order"), [0, 3]);
        assert_eq!(search("order refused"), [1]);
        assert_eq!(search("été"), [1]);
        assert_eq!(search("imeou"), [2]);
        assert_eq!(search("İstanbul"), [4]);
        assert_eq!(search("order missing"), [] as [usize; 0]);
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
