use crate::{Error, ErrorKind};
use memchr::{memchr, memchr2, memchr3};

pub(crate) fn xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}

/// Bytes that can start a character outside `xml_char` in valid UTF-8: C0
/// controls other than tab, newline and carriage return, and `EF`.
const SUSPECT: [bool; 256] = {
    let mut table = [false; 256];
    let mut byte = 0;
    while byte < 0x20 {
        table[byte] = !matches!(byte, 0x09 | 0x0a | 0x0d);
        byte += 1;
    }
    table[0xef] = true;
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
/// table; longer text is screened in blocks of 128, then 64 bytes by a
/// branch-free byte test that vectorizes, a hit is re-checked exactly, also
/// branch-free (`EF` alone is common: U+F000..U+FFFF), and only a confirmed
/// block is searched. The tail under 64 bytes is screened as one run.
pub(crate) fn invalid_char(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.len() < 16 {
        return search(bytes, 0);
    }
    let rest = match blocks::<128>(bytes, 0).and_then(|at| blocks::<64>(bytes, at)) {
        Ok(rest) => rest,
        Err(at) => return Some(at),
    };
    bytes[rest..]
        .iter()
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
fn suspect_byte(b: u8) -> bool {
    (b < 0x20) & (b != b'\t') & (b != b'\n') & (b != b'\r') | (b == 0xef)
}

/// Screens the `N`-byte blocks of `bytes[from..]`: `Err` = the first
/// character outside `xml_char`, `Ok` = where the blocks end.
#[inline(always)]
fn blocks<const N: usize>(bytes: &[u8], from: usize) -> Result<usize, usize> {
    let (blocks, _) = bytes[from..].as_chunks::<N>();
    for (n, block) in blocks.iter().enumerate() {
        let at = from + n * N;
        let end = (at + N + 2).min(bytes.len());
        if block.iter().fold(false, |any, &b| any | suspect_byte(b))
            && (end < at + N + 2 || exact::<N>(&bytes[at..end]))
            && let Some(found) = search(&bytes[..end], at)
        {
            return Err(found);
        }
    }
    Ok(from + blocks.len() * N)
}

/// Whether the first `N` of the `N + 2` bytes start a character outside
/// `xml_char`.
#[inline(always)]
fn exact<const N: usize>(window: &[u8]) -> bool {
    let (Ok(first), Ok(second), Ok(third)) = (
        <&[u8; N]>::try_from(&window[..N]),
        <&[u8; N]>::try_from(&window[1..N + 1]),
        <&[u8; N]>::try_from(&window[2..N + 2]),
    ) else {
        unreachable!("an N + 2 byte window")
    };
    (0..N).fold(false, |any, i| {
        let b = first[i];
        let control = (b < 0x20) & (b != b'\t') & (b != b'\n') & (b != b'\r');
        any | control | ((b == 0xef) & (second[i] == 0xbf) & (third[i] & 0xfe == 0xbe))
    })
}

pub(crate) fn needs_normalization(raw: &str, attribute: bool, references: bool) -> bool {
    let bytes = raw.as_bytes();
    match (attribute, references) {
        (false, false) => memchr(b'\r', bytes).is_some(),
        (false, true) => memchr2(b'\r', b'&', bytes).is_some(),
        // Attribute values always expand references.
        (true, _) => memchr3(b'\r', b'\n', b'&', bytes).is_some() || memchr(b'\t', bytes).is_some(),
    }
}

/// Recovery from characters outside `Char` in `raw`, as libxml2 does:
/// dropped from text, U+FFFD in an `attribute` value.
pub(crate) fn repair_characters(
    raw: &str,
    offset: usize,
    attribute: bool,
    recover: &mut impl FnMut(Error) -> Result<(), Error>,
) -> Result<String, Error> {
    let mut out = String::new();
    out.try_reserve(raw.len())
        .map_err(|_| Error::new(ErrorKind::Allocation, offset))?;
    let mut rest = raw;
    while let Some(at) = invalid_char(rest) {
        recover(Error::new(
            ErrorKind::InvalidCharacter,
            offset + raw.len() - rest.len() + at,
        ))?;
        out.push_str(&rest[..at]);
        out.extend(attribute.then_some('\u{fffd}'));
        let length = rest[at..].chars().next().map_or(1, char::len_utf8);
        rest = &rest[at + length..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Offsets into `repair_characters(raw, offset, attribute, ..)` mapped back
/// to the input; `original` takes offsets in increasing order, so mapping
/// every error of a token reads it once.
pub(crate) struct Unrepair<'a> {
    rest: &'a str,
    /// Where `rest` starts in the input and in the repaired text.
    raw: usize,
    repaired: usize,
    next: Option<usize>,
    attribute: bool,
}

impl<'a> Unrepair<'a> {
    pub(crate) fn new(raw: &'a str, offset: usize, attribute: bool) -> Self {
        let next = invalid_char(raw);
        let (rest, repaired) = (raw, offset);
        Self {
            rest,
            raw: offset,
            repaired,
            next,
            attribute,
        }
    }

    /// The input offset of repaired offset `at`: past every character
    /// dropped before it, at the character a U+FFFD covering it replaced.
    pub(crate) fn original(&mut self, at: usize) -> usize {
        let width = if self.attribute {
            '\u{fffd}'.len_utf8()
        } else {
            0
        };
        while let Some(i) = self.next.filter(|&i| at >= self.repaired + i + width) {
            let length = self.rest[i..].chars().next().map_or(1, char::len_utf8);
            self.rest = &self.rest[i + length..];
            (self.raw, self.repaired) = (self.raw + i + length, self.repaired + i + width);
            self.next = invalid_char(self.rest);
        }
        let limit = self.next.unwrap_or(self.rest.len());
        self.raw + at.saturating_sub(self.repaired).min(limit)
    }
}

/// XML end-of-line (`physical_eol`: physical input, not replacement text,
/// whose line ends were normalized when it was declared) and CDATA attribute
/// normalization, appended to `out`. References are expanded after literal
/// whitespace normalization: &#xA; must remain a newline. A malformed
/// reference is `recover`ed from by dropping it as far as libxml2 reads it,
/// except that an attribute value fails at a character reference libxml2
/// reads as zero (an `InvalidReference` error at the offset where libxml2
/// reads on).
pub(crate) fn normalize_text(
    raw: &str,
    offset: usize,
    (attribute, references, physical_eol): (bool, bool, bool),
    output: &mut String,
    mut recover: impl FnMut(Error) -> Result<(), Error>,
) -> Result<(), Error> {
    output
        .try_reserve(raw.len())
        .map_err(|_| Error::new(ErrorKind::Allocation, offset))?;
    // A local buffer stays in registers across the loop's appends.
    let mut out = std::mem::take(output);
    let result = normalize_runs(
        raw,
        offset,
        (attribute, references, physical_eol),
        &mut out,
        &mut recover,
    );
    *output = out;
    result
}

#[inline(always)]
fn normalize_runs(
    raw: &str,
    offset: usize,
    (attribute, references, physical_eol): (bool, bool, bool),
    out: &mut String,
    recover: &mut impl FnMut(Error) -> Result<(), Error>,
) -> Result<(), Error> {
    let bytes = raw.as_bytes();
    // Unchanged runs between special bytes are copied whole; every special
    // byte is ASCII, so run boundaries are character boundaries.
    let (mut run, mut i) = (0, 0);
    // Recovery can leave another ampersand before the same semicolon.
    // Keep its offset (or the end of the input) to bound total search work.
    let mut terminator = 0;
    while let Some(&byte) = bytes.get(i) {
        let special = match byte {
            b'&' => references,
            b'\r' => physical_eol || attribute,
            b'\n' | b'\t' => attribute,
            _ => false,
        };
        if !special {
            i += 1;
            continue;
        }
        if run != i {
            out.push_str(&raw[run..i]);
        }
        match byte {
            b'&' => {
                let start = i + 1;
                match reference(raw, start, &mut terminator) {
                    Ok((value, end)) => {
                        out.push(value);
                        i = end;
                    }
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
            }
            b'\r' if physical_eol => {
                i += 1 + usize::from(bytes.get(i + 1) == Some(&b'\n'));
                out.push(if attribute { ' ' } else { '\n' });
            }
            // A tab, newline or (replacement text's) carriage return in an
            // attribute value.
            _ => {
                i += 1;
                out.push(' ');
            }
        }
        run = i;
    }
    out.push_str(&raw[run..]);
    Ok(())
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
fn reference(raw: &str, start: usize, terminator: &mut usize) -> Result<(char, usize), ErrorKind> {
    let bytes = &raw.as_bytes()[start..];
    if let Some((value, [b';', tail @ ..])) = predefined_prefix(bytes) {
        return Ok((value, raw.len() - tail.len()));
    }
    if start > *terminator {
        *terminator = memchr(b';', bytes).map_or(raw.len(), |n| start + n);
    }
    if *terminator == raw.len() {
        return Err(ErrorKind::InvalidReference);
    }
    let number = raw[start..*terminator]
        .strip_prefix('#')
        .ok_or(ErrorKind::UnknownEntity)?;
    let value = numeric_reference(number).ok_or(ErrorKind::InvalidReference)?;
    Ok((value, *terminator + 1))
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
pub(crate) fn numeric_reference(number: &str) -> Option<char> {
    let (digits, radix) = match number.strip_prefix('x') {
        Some(digits) => (digits, 16),
        None => (number, 10),
    };
    if digits.is_empty() || !digits.chars().all(|digit| digit.is_digit(radix)) {
        return None;
    }
    u32::from_str_radix(digits, radix)
        .ok()
        .and_then(char::from_u32)
        .filter(|c| xml_char(*c))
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
                assert_eq!(super::reference(&raw, 1, &mut 0), expected);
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
            normalize_text(raw, 8, (false, true, true), &mut out, |error| {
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
        normalize_text(&input, 0, (false, true, true), &mut out, |error| {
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
            normalize_text(text, 0, (false, true, true), &mut recovered, recover).unwrap();
            assert_eq!(recovered, format!("kept:{value}"), "{text}");
            assert_eq!(found, *errors, "{text}");
            let strict = normalize_text(text, 0, (false, true, true), &mut String::new(), Err);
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
        let filler = "a".repeat(62);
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
        // A U+FFFE sequence straddling the 64-byte screening block boundary.
        for pad in 60..66 {
            let text = format!("{}\u{fffe}", &format!("{filler}aaaa")[..pad]);
            assert_eq!(invalid_char(&text), Some(pad));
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
