use crate::fallible::At;
use crate::{Error, ErrorKind};
use memchr::{memchr, memchr2};

pub(crate) fn xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}

/// Bytes that can start a character outside `xml_char` in valid UTF-8: C0
/// controls other than tab, newline and carriage return, and `EF`.
const SUSPECT: [bool; 256] = {
    let mut table = [false; 256];
    let mut byte = 0;
    while byte < table.len() {
        table[byte] = suspect_byte(byte as u8);
        byte += 1;
    }
    table
};

/// Whether `byte` can start a character outside `xml_char` in valid UTF-8.
pub(crate) fn suspect(byte: u8) -> bool {
    SUSPECT[usize::from(byte)]
}

/// Offset of the first byte from `from` on that `marked` accepts. Runs under
/// 16 bytes are searched byte by byte; longer ones are screened in blocks of
/// 16 by `screen`, a branch-free test of a superset of `marked` (the fold
/// vectorizes), and only a block that passes the screen is searched.
#[inline(always)]
pub(crate) fn find_byte(
    bytes: &[u8],
    from: usize,
    marked: impl Fn(u8) -> bool,
    screen: impl Fn(u8) -> bool,
) -> Option<usize> {
    let rest = &bytes[from..];
    let search = |run: &[u8], at: usize| {
        run.iter()
            .position(|&b| marked(b))
            .map(|offset| at + offset)
    };
    if rest.first().is_some_and(|&b| marked(b)) {
        return Some(from);
    }
    if rest.len() < 16 {
        return search(rest, from);
    }
    let (blocks, tail) = rest.as_chunks::<16>();
    let mut skip = 0;
    while let Some(n) = blocks[skip..]
        .iter()
        .position(|block| block.iter().fold(false, |any, &b| any | screen(b)))
    {
        let n = skip + n;
        if let Some(found) = search(&blocks[n], from + n * 16) {
            return Some(found);
        }
        skip = n + 1;
    }
    search(tail, from + blocks.len() * 16)
}

/// One node for each opening delimiter except end tags, and one for
/// each gap between tags. Quoted delimiters can skew the estimate.
/// Count adjacent pairs in overlapping windows. Each lane can add
/// two nodes per step, so reduce before the 128th step.
pub(crate) fn tree_capacity(bytes: &[u8]) -> (usize, usize) {
    let Some((_, rest)) = bytes.split_first() else {
        return (0, 0);
    };
    let lanes = |v: &[u8; 32]| v.iter().map(|&n| usize::from(n)).sum::<usize>();
    let (prior, _) = bytes.as_chunks::<32>();
    let (blocks, tail) = rest.as_chunks::<32>();
    let mut sums = (0, usize::from(bytes[0] == b'='));
    let mut pos = 0;
    for (run, preceding) in blocks.chunks(127).zip(prior.chunks(127)) {
        // Text and long attribute values often occupy whole runs. Check
        // both ends of the overlapping pairs before skipping a run.
        let end = pos + run.len() * 32;
        if run.len() >= 8 && memchr2(b'<', b'=', &bytes[pos..=end]).is_none() {
            pos = end;
            continue;
        }
        let (mut x, mut y) = ([0u8; 32], [0u8; 32]);
        for (block, prior) in run.iter().zip(preceding) {
            for i in 0..32 {
                x[i] += u8::from((prior[i] == b'<') & (block[i] != b'/'))
                    + u8::from((prior[i] != b'>') & (block[i] == b'<'));
                y[i] += u8::from(block[i] == b'=');
            }
        }
        pos = end;
        sums.0 += lanes(&x);
        sums.1 += lanes(&y);
    }
    for (&prev, &b) in bytes[pos..].iter().zip(tail) {
        sums.0 += usize::from(prev == b'<' && b != b'/') + usize::from(prev != b'>' && b == b'<');
        sums.1 += usize::from(b == b'=');
    }
    (sums.0.min(bytes.len() / 2), sums.1)
}

/// Byte offset of the first character outside `xml_char`. In valid UTF-8
/// only C0 controls and U+FFFE/U+FFFF (`EF BF BE`/`EF BF BF`) can fail.
/// Text shorter than 16 bytes (most tokens) is searched through a lookup
/// table. Screen longer runs in parallel. Only EF BF BE/BF needs to see
/// two extra bytes beyond the block, including across a block boundary.
pub(crate) fn invalid_char(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.len() < 16 {
        return search(bytes, 0);
    }
    let (blocks, tail) = bytes.as_chunks::<128>();
    for (n, block) in blocks.iter().enumerate() {
        if block.iter().fold(false, |any, &b| any | suspect_byte(b)) {
            let at = n * 128;
            let Some(window) = bytes[at..].first_chunk::<130>() else {
                return search(bytes, at);
            };
            // EF is common in valid UTF-8. Confirm a match before falling
            // back to the scalar search for the exact error offset.
            if window.array_windows().fold(false, |any, &[b, x, y]| {
                any | control(b) | ((b == 0xef) & (x == 0xbf) & (y & 0xfe == 0xbe))
            }) {
                return search(bytes, at);
            }
        }
    }
    let rest = bytes.len() - tail.len();
    tail.iter()
        .fold(false, |any, &b| any | suspect_byte(b))
        .then(|| search(bytes, rest))
        .flatten()
}

/// The table search for a character outside `xml_char` from `from`.
fn search(bytes: &[u8], from: usize) -> Option<usize> {
    let mut from = from;
    while let Some(index) = bytes[from..].iter().position(|&b| SUSPECT[usize::from(b)]) {
        let at = from + index;
        if bytes[at] != 0xef
            || bytes
                .get(at + 1..at + 3)
                .is_some_and(|tail| matches!(tail, [0xbf, 0xbe | 0xbf]))
        {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

/// `suspect` as arithmetic, which vectorizes.
#[inline(always)]
const fn suspect_byte(b: u8) -> bool {
    control(b) | (b == 0xef)
}

const fn control(b: u8) -> bool {
    (b < 0x20) & (b != b'\t') & (b != b'\n') & (b != b'\r')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ValueKind {
    Literal,
    Text,
    Attribute,
}

impl ValueKind {
    #[inline]
    pub(crate) fn changes(self, raw: &str) -> bool {
        let bytes = raw.as_bytes();
        match self {
            Self::Literal => memchr(b'\r', bytes).is_some(),
            Self::Text => memchr2(b'\r', b'&', bytes).is_some(),
            Self::Attribute => raw.bytes().any(|b| self.special(b, true)),
        }
    }

    #[inline(always)]
    fn special(self, byte: u8, physical: bool) -> bool {
        match byte {
            b'&' => self != Self::Literal,
            b'\r' => physical || self == Self::Attribute,
            b'\t' | b'\n' => self == Self::Attribute,
            _ => false,
        }
    }
}

/// A cheap cursor over the disjoint source ranges removed by recovery.
/// Cloning a cursor keeps its position without collecting an offset table.
pub(crate) fn invalid_spans(raw: &str) -> impl Iterator<Item = std::ops::Range<usize>> + Clone {
    let mut end = 0;
    std::iter::from_fn(move || {
        let start = end + invalid_char(&raw[end..])?;
        end = raw.ceil_char_boundary(start + 1);
        Some(start..end)
    })
}

/// XML end-of-line (`physical_eol`: physical input, not replacement text,
/// whose line ends were normalized when it was declared) and CDATA attribute
/// normalization, appended to `out`. References are expanded after literal
/// whitespace normalization: &#xA; must remain a newline. A malformed
/// reference is `recover`ed from by dropping it as far as libxml2 reads it,
/// except that an attribute value fails at a character reference libxml2
/// reads as zero (an `InvalidReference` error at the offset where libxml2
/// reads on).
#[inline(always)]
pub(crate) fn normalize_text(
    raw: &str,
    offset: usize,
    (kind, physical_eol): (ValueKind, bool),
    out: &mut String,
    mut recover: impl FnMut(Error) -> Result<(), Error>,
) -> Result<(), Error> {
    out.try_reserve(raw.len()).at(offset)?;
    let bytes = raw.as_bytes();
    // Unchanged runs between special bytes are copied whole; every special
    // byte is ASCII, so run boundaries are character boundaries.
    let (mut run, mut i) = (0, 0);
    // Recovery can leave another ampersand before the same semicolon.
    // Keep its offset (or the end of the input) to bound total search work.
    let mut terminator = 0;
    let attribute = kind == ValueKind::Attribute;
    let special = |b| kind.special(b, physical_eol);
    while let Some(&byte) = bytes.get(i) {
        if !special(byte) {
            i += 1;
            // A single literal between references needs no block search.
            if i - run == 2 && bytes.len() - i >= 16 {
                i = find_byte(bytes, i, special, |b| (b < b' ') | (b == b'&'))
                    .unwrap_or(bytes.len());
            }
            continue;
        }
        if run != i {
            push_run(out, &raw[run..i]);
        }
        match byte {
            b'&' => loop {
                let start = i + 1;
                match reference(raw, start, &mut terminator, out) {
                    Ok(end) => i = end,
                    Err(kind) => {
                        recover(Error::new(kind, offset + i))?;
                        let (value, end) = malformed_reference(&raw[start..]);
                        if attribute && value.is_none() && bytes.get(start) == Some(&b'#') {
                            let at = offset + start + end;
                            return Err(Error::new(ErrorKind::InvalidReference, at));
                        }
                        out.extend(value);
                        i = start + end;
                    }
                }
                if bytes.get(i) != Some(&b'&') {
                    break;
                }
            },
            byte => {
                let crlf = physical_eol && byte == b'\r' && bytes.get(i + 1) == Some(&b'\n');
                i += 1 + usize::from(crlf);
                out.push(if attribute { ' ' } else { '\n' });
            }
        }
        run = i;
    }
    push_run(out, &raw[run..]);
    Ok(())
}

#[inline(always)]
fn push_run(out: &mut String, run: &str) {
    match run.as_bytes() {
        [] => {}
        [b] => out.push(char::from(*b)),
        _ => out.push_str(run),
    }
}

/// How libxml2 reads a malformed reference whose body (after `&`) starts
/// `rest`: past `#`, an `x` and the digits of a character reference, or the
/// name of an entity reference, and a `;` that follows them. A complete
/// character reference to a non-character becomes U+FFFD, unless it is zero.
fn malformed_reference(rest: &str) -> (Option<char>, usize) {
    let bytes = rest.as_bytes();
    let (body, radix) = match bytes {
        [b'#', b'x', ..] => (2, 16),
        [b'#', ..] => (1, 10),
        // A name starts with a letter, `_`, `:` or a non-ASCII character.
        [b'0'..=b'9' | b'-' | b'.', ..] => return (None, 0),
        _ => (0, 0),
    };
    let part = |b: &u8| match radix {
        0 => !b.is_ascii() || b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':'),
        _ => char::from(*b).is_digit(radix),
    };
    let end = body + bytes[body..].iter().take_while(|b| part(b)).count();
    let closed = bytes.get(end) == Some(&b';');
    let zero = rest[body..end].bytes().all(|digit| digit == b'0');
    let value = (radix != 0 && closed && !zero).then_some('\u{fffd}');
    (value, end + usize::from(closed))
}

/// Resolve the reference immediately after an ampersand, returning the
/// offset after its semicolon. A missing delimiter takes precedence over
/// an unknown name, even when recovery consumes only part of that name.
#[inline(always)]
fn reference(
    raw: &str,
    start: usize,
    terminator: &mut usize,
    out: &mut String,
) -> Result<usize, ErrorKind> {
    let bytes = &raw.as_bytes()[start..];
    if let Some((value, [b';', tail @ ..])) = predefined_prefix(bytes) {
        out.push(value);
        return Ok(raw.len() - tail.len());
    }
    if start > *terminator {
        *terminator = bytes
            .iter()
            .position(|&b| b == b';')
            .map_or(raw.len(), |n| start + n);
    }
    if *terminator == raw.len() {
        return Err(ErrorKind::InvalidReference);
    }
    let number = raw[start..*terminator]
        .strip_prefix('#')
        .ok_or(ErrorKind::UnknownEntity)?;
    let value = numeric_reference(number).ok_or(ErrorKind::InvalidReference)?;
    out.push(value);
    Ok(*terminator + 1)
}

/// Match the five fixed names once. Raw XML requires a semicolon next;
/// callers with an isolated entity name require the end of the slice.
#[inline(always)]
fn predefined_prefix(bytes: &[u8]) -> Option<(char, &[u8])> {
    Some(match bytes {
        [b'l', b't', rest @ ..] => ('<', rest),
        [b'g', b't', rest @ ..] => ('>', rest),
        [b'a', b'm', b'p', rest @ ..] => ('&', rest),
        [b'a', b'p', b'o', b's', rest @ ..] => ('\'', rest),
        [b'q', b'u', b'o', b't', rest @ ..] => ('"', rest),
        _ => return None,
    })
}

pub(crate) fn predefined(name: &str) -> Option<char> {
    let (value, tail) = predefined_prefix(name.as_bytes())?;
    tail.is_empty().then_some(value)
}

/// The character named by the digits of a character reference after `&#`,
/// with a leading `x` for hexadecimal.
#[inline(always)]
pub(crate) fn numeric_reference(number: &str) -> Option<char> {
    // XML disallows the leading plus accepted by unsigned integer parsing.
    let value = match number.as_bytes() {
        [b'+', ..] | [b'x', b'+', ..] => return None,
        [b'x', ..] => u32::from_str_radix(&number[1..], 16),
        _ => number.parse::<u32>(),
    };
    value.ok().and_then(char::from_u32).filter(|c| xml_char(*c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predefined_names_require_the_exact_boundary() {
        for (name, value) in [
            ("amp", '&'),
            ("lt", '<'),
            ("gt", '>'),
            ("quot", '"'),
            ("apos", '\''),
        ] {
            assert_eq!(predefined(name), Some(value));
            assert_eq!(predefined(&format!("{name};")), None);
            for (suffix, expected) in [
                (";é", Ok((value, name.len() + 2))),
                ("", Err(ErrorKind::InvalidReference)),
                ("x;", Err(ErrorKind::UnknownEntity)),
                ("é;", Err(ErrorKind::UnknownEntity)),
            ] {
                let raw = format!("&{name}{suffix}");
                let mut out = String::new();
                let result = super::reference(&raw, 1, &mut 0, &mut out);
                assert_eq!(result.map(|end| (out.pop().unwrap(), end)), expected);
                assert!(out.is_empty());
            }
        }
    }

    #[test]
    fn overlapping_recovery_keeps_semicolon_and_error_precedence() {
        use ErrorKind::{InvalidReference as Invalid, UnknownEntity as Unknown};
        for (raw, expected, errors) in [
            (
                "&&amp;&x&#65;&lt;",
                "&A<",
                &[(Unknown, 0), (Unknown, 6)][..],
            ),
            ("&a&&z", "", &[(Invalid, 0), (Invalid, 2), (Invalid, 3)]),
            ("&#x&é;&amp;&#x41;", "&A", &[(Invalid, 0), (Unknown, 3)]),
        ] {
            let mut found = Vec::new();
            let mut out = String::new();
            normalize_text(raw, 8, (ValueKind::Text, true), &mut out, |error| {
                found.push((error.kind, error.offset - 8));
                Ok(())
            })
            .unwrap();
            assert_eq!(found, errors);
            assert_eq!(out, expected);
        }
        let input = "&".repeat(65536);
        let mut count = 0;
        let mut out = String::new();
        normalize_text(&input, 0, (ValueKind::Text, true), &mut out, |error| {
            assert_eq!(error, Error::new(Invalid, count));
            count += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(count, input.len());
        assert!(out.is_empty());
    }

    #[test]
    fn malformed_references_are_dropped_as_far_as_libxml2_reads_them() {
        use ErrorKind::{InvalidReference as Invalid, UnknownEntity as Unknown};
        // (text, recovered value, errors at offsets)
        type Case = (&'static str, &'static str, &'static [(ErrorKind, usize)]);
        let cases: &[Case] = &[
            ("a&amp;b", "a&b", &[]),
            ("a & b", "a  b", &[(Invalid, 2)]),
            ("a &x b", "a  b", &[(Invalid, 2)]),
            ("&.x;", ".x;", &[(Unknown, 0)]),
            ("&#x4G;", "G;", &[(Invalid, 0)]),
            ("&#12a", "a", &[(Invalid, 0)]),
            ("&#0;x", "x", &[(Invalid, 0)]),
            ("&#;x", "x", &[(Invalid, 0)]),
            (
                "&#1;&#xFFFE;&#x110000;",
                "\u{fffd}\u{fffd}\u{fffd}",
                &[(Invalid, 0), (Invalid, 4), (Invalid, 12)],
            ),
            ("&undeclared;!", "!", &[(Unknown, 0)]),
            ("&é;", "", &[(Unknown, 0)]),
        ];
        for (text, value, errors) in cases {
            let mut found = Vec::new();
            let recover = |error: Error| {
                found.push((error.kind, error.offset));
                Ok(())
            };
            let mut recovered = String::from("kept:");
            normalize_text(text, 0, (ValueKind::Text, true), &mut recovered, recover).unwrap();
            assert_eq!(recovered, format!("kept:{value}"), "{text}");
            assert_eq!(found, *errors, "{text}");
            let strict = normalize_text(text, 0, (ValueKind::Text, true), &mut String::new(), Err);
            let first = errors
                .first()
                .map(|&(kind, offset)| Error::new(kind, offset));
            assert_eq!(strict.err(), first, "{text}");
        }
    }

    fn reference(text: &str) -> Option<usize> {
        text.char_indices()
            .find(|(_, c)| !xml_char(*c))
            .map(|(i, _)| i)
    }

    /// Include pairs across vector and reduction boundaries. A run of
    /// opening delimiters increments the same lane twice per block.
    #[test]
    fn tree_capacity_matches_scalar_windows() {
        let mixed = |i: usize| b"<=a</>\0=\xff><"[(i * i + i / 3) % 11];
        for length in (0..100).chain([4064, 4065, 4066, 8129, 8192, 20_000]) {
            let sources: [Vec<u8>; 4] = [
                vec![b'<'; length],
                vec![b'='; length],
                vec![b'x'; length],
                (0..length).map(mixed).collect(),
            ];
            for bytes in sources {
                let starts = bytes
                    .windows(2)
                    .filter(|w| w[0] == b'<' && w[1] != b'/')
                    .count();
                let gaps = bytes
                    .windows(2)
                    .filter(|w| w[0] != b'>' && w[1] == b'<')
                    .count();
                let attributes = bytes.iter().filter(|&&byte| byte == b'=').count();
                let expected = ((starts + gaps).min(length / 2), attributes);
                assert_eq!(tree_capacity(&bytes), expected, "{length}");
            }
        }
    }

    #[test]
    fn tree_capacity_counts_text_between_elements_but_skips_end_tags() {
        assert_eq!(tree_capacity(b"<r><x a='b'/><y/></r>"), (3, 1));
        assert_eq!(tree_capacity(b"<r>\n<x a='b'/>\n<y>v</y>\n</r>"), (7, 1));
    }

    #[test]
    fn tree_capacity_preserves_pairs_at_both_edges_of_sparse_runs() {
        for boundary in [256, 4064, 8128, 12_192] {
            for at in boundary - 1..=boundary + 1 {
                let mut input = vec![b'x'; 16_257];
                input[at] = b'<';
                assert_eq!(tree_capacity(&input), (2, 0));
                input[at + 1] = b'/';
                assert_eq!(tree_capacity(&input), (1, 0));
                input[at] = b'=';
                assert_eq!(tree_capacity(&input), (0, 1));
            }
        }
    }

    #[test]
    fn invalid_char_matches_the_char_production() {
        let cases: &[(&str, Option<usize>)] = &[
            ("", None),
            ("plain\ttext\r\nok", None),
            ("\u{fffd}\u{e000}\u{10ffff}\u{ff21}", None),
            ("a\u{0}b", Some(1)),
            ("ab\u{1f}", Some(2)),
            ("\u{b}", Some(0)),
            ("x\u{fffe}", Some(1)),
            ("xy\u{ffff}z", Some(2)),
            ("\u{ffef}\u{fffe}", Some(3)),
            // `EF` that starts a Char, on the short-text path.
            ("\u{feff}\u{f8ff}\u{fffd}", None),
        ];
        for (text, expected) in cases {
            assert_eq!(invalid_char(text), *expected, "{text:?}");
            assert_eq!(invalid_char(text), reference(text), "{text:?}");
        }
        // Include both sides of the screen boundary and a valid EF neighbor.
        for pad in (60..66).chain(124..132).chain(252..260) {
            let text = format!("{}\u{fffe}\u{feff}\x01", "a".repeat(pad));
            assert_eq!(invalid_char(&text), Some(pad));
            assert_eq!(
                invalid_spans(&text).collect::<Vec<_>>(),
                [pad..pad + 3, pad + 6..pad + 7]
            );
        }
        let every: String = (0..=0x10ffff).filter_map(char::from_u32).collect();
        assert_eq!(invalid_char(&every), reference(&every));
        let valid: String = every.chars().filter(|c| xml_char(*c)).collect();
        assert_eq!(invalid_char(&valid), None);
        for c in every.chars().filter(|c| !xml_char(*c)) {
            let text = format!("{valid}{c}");
            assert_eq!(invalid_char(&text), Some(valid.len()), "{c:?}");
            assert_eq!(invalid_char(&format!("ab{c}cd")), Some(2), "{c:?}");
        }
    }
}
