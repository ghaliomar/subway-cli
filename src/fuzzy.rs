//! Typo-tolerant word similarity for station search.
//!
//! Station search forgives typos such as "bedfrod av" by scoring how similar two words
//! are, from 0 (nothing in common) to 100 (identical). The score is [`ratio`], the
//! *Indel* similarity: it counts the characters you would have to delete or insert to
//! turn one word into the other. Unlike Levenshtein distance, there's no substitution:
//! replacing a character costs a deletion plus an insertion. So "kitten" and "sitting"
//! score 61.5 here, where a Levenshtein-based ratio would give 57.1.
//!
//! The Python version of this tool used `rapidfuzz.fuzz.ratio`, and [`ratio`] reproduces
//! it exactly, down to the floating-point result. Search ranks stations by these scores
//! and treats results within one point of the best as ties, so even a small difference
//! could change which station a query finds.

/// The Indel similarity of `a` and `b`, from 0 to 100 (STN-6).
///
/// It is `100 × (1 − distance / (len(a) + len(b)))`, where `distance` is the number of
/// single-character deletions and insertions that turn `a` into `b`, and lengths count
/// Unicode scalar values. Two empty strings are identical (100). This is the formula of
/// rapidfuzz's `fuzz.ratio`, computed the same way, so results match it bit for bit.
///
/// ```
/// use subway::fuzzy::ratio;
///
/// assert_eq!(ratio("bedford", "bedford"), 100.0);
/// // One swapped pair is a deletion plus an insertion: 2 edits over 14 characters.
/// assert_eq!(ratio("bedfrod", "bedford"), 85.71428571428572);
/// assert_eq!(ratio("lex", "lexington"), 50.0);
/// assert_eq!(ratio("abc", "xyz"), 0.0);
/// ```
#[must_use]
pub fn ratio(a: &str, b: &str) -> f64 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let total = a.len() + b.len();
    if total == 0 {
        return 100.0;
    }
    // Every character outside a longest common subsequence is deleted from one side or
    // inserted from the other.
    let distance = total - 2 * longest_common_subsequence(&a, &b);
    #[expect(
        clippy::cast_precision_loss,
        reason = "words are far shorter than 2^52 characters"
    )]
    let (distance, total) = (distance as f64, total as f64);
    // The same operations, in the same order, as rapidfuzz: normalized distance, then
    // similarity, then the percentage.
    (1.0 - distance / total) * 100.0
}

/// The length of the longest common subsequence of `a` and `b`.
///
/// The classic dynamic program, keeping one row. Station words are short, so its
/// `len(a) × len(b)` steps don't need the bit-parallel tricks rapidfuzz uses.
fn longest_common_subsequence(a: &[char], b: &[char]) -> usize {
    // row[j] is the LCS length of the prefix of `a` seen so far and b[..j].
    let mut row = vec![0; b.len() + 1];
    for &ca in a {
        let mut diagonal = 0; // previous row's value at j - 1
        for (j, &cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = if ca == cb {
                diagonal + 1
            } else {
                above.max(row[j])
            };
            diagonal = above;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// STN-6: `ratio` matches rapidfuzz's `fuzz.ratio` exactly. Expected values were
    /// printed by Python (`repr` of `fuzz.ratio(a, b)`, rapidfuzz 3.14).
    #[test]
    fn matches_rapidfuzz() {
        let cases = [
            ("bedfrod", "bedford", 85.714_285_714_285_72_f64),
            ("lex", "lexington", 50.0),
            ("abc", "xyz", 0.0),
            ("", "", 100.0),
            ("a", "", 0.0),
            ("kitten", "sitting", 61.538_461_538_461_54),
            ("lewenstein", "levenshtein", 85.714_285_714_285_72),
            ("this is a test", "this is a test!", 96.551_724_137_931_03),
            ("fulton", "fulston", 92.307_692_307_692_3),
            ("tims", "times", 88.888_888_888_888_89),
            ("sq", "sq", 100.0),
            ("ab", "ba", 50.0),
            ("broadway", "braodway", 87.5),
            ("é", "e", 0.0),
            ("court", "cortlandt", 57.142_857_142_857_14),
        ];
        for (a, b, expected) in cases {
            assert_eq!(ratio(a, b).to_bits(), expected.to_bits(), "{a:?} vs {b:?}");
            assert_eq!(ratio(b, a).to_bits(), expected.to_bits(), "{b:?} vs {a:?}");
        }
    }

    /// The LCS helper on small known cases.
    #[test]
    fn lcs() {
        let chars = |s: &str| s.chars().collect::<Vec<_>>();
        assert_eq!(
            longest_common_subsequence(&chars("kitten"), &chars("sitting")),
            4
        );
        assert_eq!(longest_common_subsequence(&chars("abc"), &chars("")), 0);
        assert_eq!(
            longest_common_subsequence(&chars("abcbdab"), &chars("bdcaba")),
            4
        );
    }
}
