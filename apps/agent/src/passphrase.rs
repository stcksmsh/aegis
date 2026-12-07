//! Suggested passphrases for a new backup: four words from the EFF large wordlist (CC BY 3.0,
//! see docs/licences/eff-large-wordlist.md), picked with the operating system's random source.
//! A suggestion is only ever returned to the app: never logged, never written anywhere.

use rand::rngs::OsRng;
use rand::{CryptoRng, Rng};
use std::sync::OnceLock;

/// The list as EFF publishes it: "11111\tabacus", one word per line, numbered for dice.
const EFF_LARGE_WORDLIST: &str = include_str!("../assets/eff_large_wordlist.txt");

const WORDS_PER_SUGGESTION: usize = 4;

fn words() -> &'static [&'static str] {
    static WORDS: OnceLock<Vec<&'static str>> = OnceLock::new();
    WORDS.get_or_init(|| {
        EFF_LARGE_WORDLIST
            .lines()
            .filter_map(|line| line.split_once('\t').map(|(_, word)| word))
            .collect()
    })
}

/// Indexes into the list. `gen_range` samples uniformly (rejection, no modulo bias); the
/// `CryptoRng` bound keeps fast predictable generators out.
fn pick<R: Rng + CryptoRng>(rng: &mut R) -> [usize; WORDS_PER_SUGGESTION] {
    let n = words().len();
    std::array::from_fn(|_| rng.gen_range(0..n))
}

/// "maple orbit tundra violin": about 51 bits, easy to type, hard to guess.
pub fn suggest() -> String {
    pick(&mut OsRng).map(|i| words()[i]).join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn the_list_is_the_eff_large_wordlist() {
        let list = words();
        assert_eq!(list.len(), 7776);
        assert_eq!(list.iter().collect::<HashSet<_>>().len(), 7776);
        assert_eq!(list[0], "abacus");
        assert_eq!(list[7775], "zoom");
        assert!(list
            .iter()
            .all(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_lowercase() || c == '-')));
    }

    #[test]
    fn suggestion_is_four_words_from_the_list() {
        let index: HashMap<&str, usize> =
            words().iter().enumerate().map(|(i, w)| (*w, i)).collect();
        for _ in 0..100 {
            let s = suggest();
            let parts: Vec<&str> = s.split(' ').collect();
            assert_eq!(parts.len(), 4, "{s}");
            assert!(parts.iter().all(|w| index.contains_key(w)), "{s}");
        }
    }

    // 200,000 draws in 16 equal ranges of the list: each gets 12,500 ± about 110, so a range
    // that is never reached or a strong lean shows; ±10% can't fail by chance.
    #[test]
    fn every_part_of_the_list_is_drawn_evenly() {
        const RANGES: usize = 16;
        let n = words().len();
        let mut hits = [0usize; RANGES];
        let (mut first, mut last) = (false, false);
        for _ in 0..50_000 {
            for i in pick(&mut OsRng) {
                hits[i * RANGES / n] += 1;
                first |= i == 0;
                last |= i == n - 1;
            }
        }
        let want = 200_000 / RANGES;
        for (r, &h) in hits.iter().enumerate() {
            assert!(
                h.abs_diff(want) < want / 10,
                "range {r}: {h} draws, want ~{want}"
            );
        }
        // Each end is missed by chance about once in 10^11 runs.
        assert!(first && last, "first word drawn: {first}, last: {last}");
    }
}
