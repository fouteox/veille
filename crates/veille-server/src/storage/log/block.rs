//! Lines of the log compressed together.
use super::super::sketch::{push_int, read_int};
use anyhow::Result;
use zstd::bulk;

/// Size of a finished block. Larger, it would hardly be shorter, and each search would read more for one line.
pub const FULL: usize = 256 << 10;
/// What a line adds to the size of a block, whatever its text.
const HEAD: usize = 16;
/// Beyond, a block is damaged: a line takes twice its size at most.
const MAX_PLAIN: usize = 4 * FULL;
/// A finished block is written once and kept for days: 14 % shorter than with the level of an open one.
const FINISHED_LEVEL: i32 = 9;
const OPEN_LEVEL: i32 = 1;

const CUT: u8 = 1;
/// Same trace and same entry as the previous line.
const SAME: u8 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Line<'a> {
    pub start_us: u64,
    pub level: u16,
    /// The package cut its text.
    pub cut: bool,
    pub trace_id: u64,
    pub entry_id: u64,
    /// Never empty, and without any line break.
    pub text: &'a str,
}

impl Line<'_> {
    pub fn size(&self) -> usize {
        self.text.len() + HEAD
    }
}

/// The numbers of the lines, then their texts. Apart, they compress better, and a search only reads the texts.
pub fn write(lines: &[Line], finished: bool) -> Result<Vec<u8>> {
    let mut heads = Vec::new();
    let mut last = Line::default();
    for line in lines {
        let same = (line.trace_id, line.entry_id) == (last.trace_id, last.entry_id);
        heads.push(u8::from(line.cut) * CUT + u8::from(same) * SAME);
        if !same {
            heads.extend(line.trace_id.to_le_bytes());
            heads.extend(line.entry_id.to_le_bytes());
        }
        let gap = line.start_us.wrapping_sub(last.start_us).cast_signed();
        push_int(&mut heads, gap);
        push_int(&mut heads, line.level);
        last = *line;
    }
    let mut plain = Vec::with_capacity(heads.len() + lines.iter().map(Line::size).sum::<usize>());
    push_int(&mut plain, heads.len());
    plain.extend(heads);
    for line in lines {
        plain.extend(line.text.as_bytes());
        plain.push(b'\n');
    }
    let level = if finished { FINISHED_LEVEL } else { OPEN_LEVEL };
    Ok(bulk::compress(&plain, level)?)
}

/// A block read back.
pub struct Block {
    heads: Vec<u8>,
    texts: String,
}

impl Block {
    /// Nothing for a damaged block.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let plain = bulk::decompress(bytes, MAX_PLAIN).ok()?;
        let mut rest = plain.as_slice();
        let size = read_int(&mut rest)?;
        let (heads, texts) = rest.split_at_checked(size)?;
        Some(Self {
            heads: heads.to_vec(),
            texts: str::from_utf8(texts).ok()?.to_owned(),
        })
    }

    /// Each text ends with a line break.
    pub fn texts(&self) -> &str {
        &self.texts
    }

    pub fn lines(&self) -> impl Iterator<Item = Line<'_>> {
        let mut heads = self.heads.as_slice();
        let mut texts = self.texts.lines();
        let mut last = Line::default();
        std::iter::from_fn(move || {
            last.text = texts.next()?;
            let (&[flags], rest) = heads.split_first_chunk()?;
            heads = rest;
            last.cut = flags & CUT != 0;
            if flags & SAME == 0 {
                let mut id = || {
                    let (id, rest) = heads.split_first_chunk()?;
                    heads = rest;
                    Some(u64::from_le_bytes(*id))
                };
                (last.trace_id, last.entry_id) = (id()?, id()?);
            }
            last.start_us = last.start_us.wrapping_add_signed(read_int(&mut heads)?);
            last.level = read_int(&mut heads)?;
            Some(last)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_gives_back_its_lines() {
        let line = |start_us, trace_id, text| Line {
            start_us,
            level: 200,
            cut: trace_id == 9,
            trace_id,
            // The first two of the same one, the last two of the same trace only.
            entry_id: start_us % 4,
            text,
        };
        let lines = [
            line(9, u64::MAX, "a"),
            line(5, u64::MAX, "é漢"),
            line(u64::MAX, 9, "c"),
            line(4, 9, "d"),
        ];
        for finished in [true, false] {
            let bytes = write(&lines, finished).unwrap();
            let block = Block::read(&bytes).unwrap();
            assert!(block.lines().eq(lines));
            assert_eq!(block.texts(), "a\né漢\nc\nd\n");
            assert!(Block::read(&bytes[..bytes.len() - 1]).is_none());
        }
        // Too long to come from here.
        let huge = bulk::compress(&vec![0; MAX_PLAIN + 1], 1).unwrap();
        assert!(Block::read(&huge).is_none());
        for damaged in [&[][..], &[9], &[0, 0xff]] {
            assert!(Block::read(&bulk::compress(damaged, 1).unwrap()).is_none());
        }
        let missing = Block::read(&bulk::compress(b"\0text\n", 1).unwrap()).unwrap();
        assert_eq!(missing.lines().count(), 0);
    }

    #[test]
    fn the_shortest_lines_never_make_a_block_too_long_to_be_read() {
        let line = |n: u64| Line {
            start_us: n.wrapping_mul(u64::MAX / 3),
            level: 599,
            trace_id: n,
            entry_id: n,
            text: "x",
            ..Line::default()
        };
        let lines = (0..).map(line).take(FULL / line(0).size() + 1);
        let lines = lines.collect::<Vec<_>>();
        let block = Block::read(&write(&lines, true).unwrap()).unwrap();
        assert!(block.lines().eq(lines));
    }
}
