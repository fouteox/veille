//! What a block may hold: a Bloom filter, which is never wrong when it says no.
//!
//! The letters are known three by three, so that a part of a word is found. A number is known as a whole: three by three,
//! its digits are in every block. It is searched as a whole too, and `290` does not find `290255`.
use std::iter;

/// One block out of a hundred is read for nothing.
const BITS_PER_TOKEN: usize = 10;
const PROBES: usize = 6;

/// Each kind of token starts from its own number, never to be mistaken for another one.
#[derive(Clone, Copy)]
enum Token {
    Letters = 1,
    Number = 2,
    Trace = 3,
}

/// The finalizer of `SplitMix64`. The filters are kept in files: it must never change.
fn mix(value: u64) -> u64 {
    let value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

fn hash(token: Token, bytes: &[u8]) -> u64 {
    let add = |hash, byte: &u8| mix(hash ^ u64::from(*byte)).wrapping_add(0x9e37_79b9_7f4a_7c15);
    bytes.iter().fold(mix(token as u64), add)
}

pub fn trace_token(id: u64) -> u64 {
    hash(Token::Trace, &id.to_le_bytes())
}

/// The tokens of a text in lowercase.
pub fn tokens(text: &str) -> impl Iterator<Item = u64> {
    let words = text.as_bytes().split(u8::is_ascii_whitespace);
    let runs =
        words.flat_map(|word| word.chunk_by(|a, b| a.is_ascii_digit() == b.is_ascii_digit()));
    runs.flat_map(|run| {
        let is_number = run.first().is_some_and(u8::is_ascii_digit);
        let number = is_number.then(|| hash(Token::Number, run));
        let letters = if is_number { &[] } else { run };
        let letters = letters.windows(3).map(|three| hash(Token::Letters, three));
        number.into_iter().chain(letters)
    })
}

/// The bits of a token, in a filter of this many.
fn places(token: u64, bits: u64) -> impl Iterator<Item = (usize, u8)> {
    let step = mix(token) | 1;
    let places = iter::successors(Some(token), move |place| Some(place.wrapping_add(step)));
    places.take(PROBES).filter_map(move |place| {
        let place = place.checked_rem(bits)?;
        Some((usize::try_from(place / 8).ok()?, 1 << (place % 8)))
    })
}

pub fn write(mut tokens: Vec<u64>) -> Vec<u8> {
    tokens.sort_unstable();
    tokens.dedup();
    let mut filter = vec![0; (tokens.len() * BITS_PER_TOKEN).div_ceil(8)];
    let bits = filter.len() as u64 * 8;
    for token in tokens {
        for (place, bit) in places(token, bits) {
            if let Some(byte) = filter.get_mut(place) {
                *byte |= bit;
            }
        }
    }
    filter
}

/// False when the block certainly lacks one of these tokens.
pub fn may_hold(filter: &[u8], tokens: &[u64]) -> bool {
    let bits = filter.len() as u64 * 8;
    let holds = |(place, bit): (usize, u8)| filter.get(place).is_some_and(|byte| byte & bit != 0);
    tokens.iter().all(|token| places(*token, bits).all(holds))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holds(filter: &[u8], word: &str) -> bool {
        may_hold(filter, &tokens(word).collect::<Vec<_>>())
    }

    #[test]
    fn a_filter_knows_the_parts_of_words_and_the_whole_numbers() {
        let filter = write(tokens("order ord-290255 paid été\nshipped").collect());
        for word in [
            "order",
            "rde",
            "ord-290255",
            "290255",
            "été",
            "hipp",
            "",
            "e",
            "de",
        ] {
            assert!(holds(&filter, word), "{word}");
        }
        for word in ["29025", "90255", "refused", "orders", "255"] {
            assert!(!holds(&filter, word), "{word}");
        }
        // Damaged, a filter hides nothing.
        assert!(may_hold(&[], &[1]));
    }

    #[test]
    fn a_filter_is_rarely_wrong() {
        let filter = write((0..20_000).map(trace_token).collect());
        assert_eq!(filter.len(), 25_000);
        assert!((0..20_000).all(|id| may_hold(&filter, &[trace_token(id)])));
        let wrong = (20_000..120_000).filter(|id| may_hold(&filter, &[trace_token(*id)]));
        let wrong = wrong.count();
        assert!((500..1200).contains(&wrong), "{wrong}");
    }

    /// Another way to compute them would hide every line already stored.
    #[test]
    fn the_filters_of_the_stored_files_stay_readable() {
        let filter = write(tokens("order 290255").chain([trace_token(9)]).collect());
        assert_eq!(filter, [60, 129, 2, 29, 106, 77, 171]);
    }
}
