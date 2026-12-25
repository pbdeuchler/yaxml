use std::ops::ControlFlow;

use memchr::{memchr, memchr_iter, memchr2, memchr3};

use crate::encoding::{SourceEncoding, TokenSpan};
use crate::{Error, ErrorKind, Limit};

/// Complete lexical units; semantic validation belongs to the shared parser.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TokenKind {
    Start,
    End,
    Text,
    Comment,
    Cdata,
    Instruction,
    Dtd,
    InvalidMarkup,
}

#[derive(Clone, Copy, Debug)]
enum Scan {
    Text,
    Prefix,
    Tag {
        quote: Option<u8>,
    },
    /// A comment, CDATA or PI body: it ends at the first `>` preceded by
    /// enough `marker` bytes; `run` counts those already trailing.
    Delimited {
        kind: TokenKind,
        marker: u8,
        run: u8,
    },
}

/// Keeps one bounded decoded token; the scan state carries across input
/// chunks of any size, down to one byte.
/// Replacement text is scanned as UTF-8 whose source offsets are its own.
pub(crate) struct Tokenizer {
    buffer: Vec<u8>,
    start: usize,
    position: usize,
    scan: Scan,
    source_start: usize,
    source_position: usize,
    encoding: SourceEncoding,
    limit: usize,
    decoded_limit: usize,
    /// The ready token's kind; its span is `span`. Kept apart, so marking
    /// a token stores plain fields instead of repacking one tuple.
    ready: Option<TokenKind>,
    span: TokenSpan,
    /// Closed quote pairs in this token, including across chunk splits.
    quoted_values: u8,
    /// No buffered byte can start a character outside `Char`: short runs
    /// are screened as they are appended, so their token skips the screen.
    screened: bool,
    lookahead: Option<(usize, usize)>,
}

impl Tokenizer {
    pub(crate) fn new(limit: usize, decoded_limit: usize) -> Self {
        Self {
            buffer: Vec::new(),
            start: 0,
            position: 0,
            scan: Scan::Text,
            source_start: 0,
            source_position: 0,
            encoding: SourceEncoding::Utf8,
            limit,
            decoded_limit,
            ready: None,
            quoted_values: 0,
            span: TokenSpan {
                decoded: 0..0,
                source: 0..0,
                encoding: SourceEncoding::Utf8,
            },
            screened: true,
            lookahead: None,
        }
    }

    /// A new tokenizer that keeps this one's emptied buffer.
    pub(crate) fn recycled(self, limit: usize, decoded_limit: usize) -> Self {
        let mut buffer = self.buffer;
        buffer.clear();
        Self {
            buffer,
            ..Self::new(limit, decoded_limit)
        }
    }

    pub(crate) fn source_position(&self) -> usize {
        self.source_position
    }

    pub(crate) fn configure(&mut self, encoding: SourceEncoding, bom: usize) {
        self.encoding = encoding;
        self.source_start = bom;
        self.source_position = bom;
        self.position = if encoding == SourceEncoding::Utf8 {
            bom
        } else {
            0
        };
        self.start = self.position;
    }

    /// Continues current coordinates in a declaration-selected encoding.
    pub(crate) fn switch(&mut self, encoding: SourceEncoding) {
        self.encoding = encoding;
    }

    pub(crate) fn current(&self) -> Option<(TokenKind, &[u8], &TokenSpan)> {
        Some((self.ready?, self.buffer.as_slice(), &self.span))
    }

    /// Whether the ready token's characters are known to be `Char`s once
    /// it is valid UTF-8.
    pub(crate) fn screened(&self) -> bool {
        self.screened
    }

    /// A saturating reservation hint. Invalid fields can have quote pairs.
    pub(crate) fn quoted_values(&self) -> u8 {
        self.quoted_values
    }

    fn raw_length(&self) -> usize {
        self.source_position - self.source_start
    }

    fn diagnostic_start(&self) -> usize {
        self.source_start
    }

    /// Whether a text token's terminating `<` was consumed as lookahead.
    pub(crate) fn has_lookahead(&self) -> bool {
        self.lookahead.is_some()
    }

    /// Recovery: releases the ready token as read only up to decoded offset
    /// `at` (source offset `source`), where scanning resumes; the caller
    /// replays the rest, and a text token's `<`.
    pub(crate) fn rewind(&mut self, at: usize, source: usize) {
        (self.position, self.source_position, self.lookahead) = (at, source, None);
        self.release();
    }

    /// Recovery: a start tag cut off by the end of input becomes a token,
    /// which libxml2 reads as an empty element.
    pub(crate) fn finish_cut_start(&mut self) -> bool {
        let start = self.cut_kind() == Some(TokenKind::Start);
        if start {
            self.mark(TokenKind::Start, self.position);
        }
        start
    }

    pub(crate) fn release(&mut self) {
        if self.ready.take().is_some() {
            self.buffer.clear();
            self.quoted_values = 0;
            self.screened = true;
            self.scan = Scan::Text;
        }
    }

    /// Consume only through the next complete token. A text delimiter already
    /// counted in the positions is replayed from constant lookahead storage.
    #[inline(always)]
    pub(crate) fn advance(&mut self, input: &[u8]) -> Result<usize, Error> {
        // A fragmented text run can arrive one byte at a time. The
        // delimiter and a pending '<' still require the full state machine.
        if let [byte] = input
            && *byte != b'<'
            && matches!(self.scan, Scan::Text)
            && self.lookahead.is_none()
        {
            self.extend(input)?;
            return Ok(1);
        }
        // Short inputs rarely hold a whole token; scanning them once is cheaper.
        if input.len() >= ADOPT_WINDOW
            && let Some(consumed) = self.adopt::<false>(input)?
        {
            return Ok(consumed);
        }
        self.advance_inner::<false>(input)
            .map(|(consumed, _)| consumed)
    }

    /// Copies a token that is complete in `input` in one step, with the
    /// same span, counters and lookahead the byte-wise scan would produce.
    #[inline(never)]
    fn adopt<const REFERENCES: bool>(&mut self, input: &[u8]) -> Result<Option<usize>, Error> {
        let Some((next, replay)) = self.idle_utf8() else {
            return Ok(None);
        };
        let Some((kind, used, values)) = complete_token::<REFERENCES>(input, replay) else {
            return Ok(None);
        };
        let length = used + usize::from(replay);
        if length > self.borrow_limit() {
            return Ok(None);
        }
        let start = next - usize::from(replay);
        if replay {
            // A released text token left capacity for its replayed `<`.
            self.buffer.push(b'<');
        }
        // Short tokens (most) are copied and screened in one pass, so
        // `validate` skips its scan; the ceilings hold below `borrow_limit`.
        let token = &input[..used];
        match token.len() <= 16 && token.len() <= self.buffer.capacity() - self.buffer.len() {
            true => self.screened = self.screened_push(token),
            false => self.append_slice(token)?,
        }
        self.skip_borrowed(kind, start + length);
        self.start = start;
        self.source_start = start;
        self.quoted_values = values;
        self.mark_at(kind, start + length, start + length);
        Ok(Some(used + usize::from(kind == TokenKind::Text)))
    }

    fn advance_inner<const REFERENCES: bool>(
        &mut self,
        input: &[u8],
    ) -> Result<(usize, bool), Error> {
        // Callers advance only without a ready token.
        if let Some((offset, source_offset)) = self.lookahead.take() {
            // The `<` that ended a text token starts the next token, within
            // the capacity and ceilings that nonempty token already met.
            self.start = offset;
            self.source_start = source_offset;
            self.buffer.push(b'<');
            self.scan = Scan::Prefix;
        }
        // The token so far is the buffer then `input[..cursor]`, which is
        // appended once, when the token completes or the input runs out.
        let (mut cursor, mut kind) = (0, None);
        while cursor < input.len() && kind.is_none() {
            if REFERENCES && matches!(self.scan, Scan::Text) && input[cursor] == b'&' {
                self.extend(&input[..cursor])?;
                return Ok((cursor, true));
            }
            (cursor, kind) = self.step::<REFERENCES>(input, cursor);
        }
        self.extend(&input[..cursor])?;
        match kind {
            None => {}
            // Text ends before its `<`, which is consumed as lookahead.
            Some(TokenKind::Text) => {
                let (offset, source_offset) = (self.position, self.source_position);
                self.position += 1;
                self.source_position += self.encoding.source_length(b"<");
                self.mark_at(TokenKind::Text, offset, source_offset);
                self.lookahead = Some((offset, source_offset));
                cursor += 1;
            }
            Some(TokenKind::Start) if self.buffer.starts_with(b"</") => {
                self.mark(TokenKind::End, self.position);
            }
            Some(kind) => self.mark(kind, self.position),
        }
        Ok((cursor, false))
    }

    /// One lexical step over `input` from `at`: where the bytes that extend
    /// the current token end, and the kind of token they complete (`Start`
    /// for any tag). Delimiters are found with `memchr` from the carried
    /// state, so no accumulated token prefix is rescanned. Text ends before
    /// its `<`; with `REFERENCES` it also stops before `&`.
    fn step<const REFERENCES: bool>(
        &mut self,
        input: &[u8],
        at: usize,
    ) -> (usize, Option<TokenKind>) {
        let rest = &input[at..];
        match self.scan {
            Scan::Text => {
                let found = if REFERENCES {
                    memchr2(b'<', b'&', rest)
                } else {
                    memchr(b'<', rest)
                };
                match found {
                    None => (input.len(), None),
                    Some(index) if rest[index] == b'&' => (at + index, None),
                    Some(index) if at + index > 0 || !self.buffer.is_empty() => {
                        (at + index, Some(TokenKind::Text))
                    }
                    Some(_) => {
                        self.scan = Scan::Prefix;
                        self.prefix(input, 1)
                    }
                }
            }
            Scan::Prefix => self.prefix(input, at),
            Scan::Tag { quote: Some(quote) } => match memchr(quote, rest) {
                Some(index) => {
                    self.quoted_values = self.quoted_values.saturating_add(1);
                    self.scan = Scan::Tag { quote: None };
                    (at + index + 1, None)
                }
                None => (input.len(), None),
            },
            Scan::Tag { quote: None } => match memchr3(b'\'', b'"', b'>', rest) {
                Some(index) if rest[index] == b'>' => (at + index + 1, Some(TokenKind::Start)),
                Some(index) => {
                    self.scan = Scan::Tag {
                        quote: Some(rest[index]),
                    };
                    (at + index + 1, None)
                }
                None => (input.len(), None),
            },
            Scan::Delimited { kind, marker, run } => match delimited_end(rest, marker, run) {
                Ok(end) => (at + end, Some(kind)),
                Err(run) => {
                    self.scan = Scan::Delimited { kind, marker, run };
                    (input.len(), None)
                }
            },
        }
    }

    /// Classifies markup through as many leading bytes as `input` holds
    /// from `at`; the token's earlier bytes are the buffer, then `input[..at]`.
    fn prefix(&mut self, input: &[u8], mut at: usize) -> (usize, Option<TokenKind>) {
        while at < input.len() {
            match self.classify(input, at) {
                ControlFlow::Continue(Scan::Prefix) => at += 1,
                ControlFlow::Continue(scan) => {
                    self.scan = scan;
                    return (at + 1, None);
                }
                ControlFlow::Break(kind) => return (at + 1, Some(kind)),
            }
        }
        (at, None)
    }

    /// Classifies markup by its leading bytes through `input[at]`. Earlier
    /// bytes matched the family that byte 2 selects, so only the newest
    /// byte is compared.
    fn classify(&self, input: &[u8], at: usize) -> ControlFlow<TokenKind, Scan> {
        let byte = input[at];
        let length = self.buffer.len() + at + 1;
        if length == 2 {
            return ControlFlow::Continue(match byte {
                b'!' => Scan::Prefix,
                b'?' => Scan::Delimited {
                    kind: TokenKind::Instruction,
                    marker: b'?',
                    run: 0,
                },
                b'>' => return ControlFlow::Break(TokenKind::Start),
                b'\'' | b'"' => Scan::Tag { quote: Some(byte) },
                _ => Scan::Tag { quote: None },
            });
        }
        let third = self
            .buffer
            .get(2)
            .unwrap_or_else(|| &input[2 - self.buffer.len()]);
        let (family, kind, marker) = declaration(*third);
        if family.get(length - 1) != Some(&byte) {
            ControlFlow::Break(TokenKind::InvalidMarkup)
        } else if length < family.len() {
            ControlFlow::Continue(Scan::Prefix)
        } else if kind == TokenKind::Dtd {
            ControlFlow::Break(kind)
        } else {
            ControlFlow::Continue(Scan::Delimited {
                kind,
                marker,
                run: 0,
            })
        }
    }

    /// Appends `bytes` within spare capacity; whether none is `suspect`.
    #[inline(always)]
    fn screened_push(&mut self, bytes: &[u8]) -> bool {
        let mut suspect = false;
        self.buffer.extend(bytes.iter().map(|&byte| {
            suspect |= crate::escape::suspect(byte);
            byte
        }));
        !suspect
    }

    /// Appends token bytes, enforcing the source and decoded ceilings.
    #[inline(always)]
    fn extend(&mut self, run: &[u8]) -> Result<(), Error> {
        if run.is_empty() {
            return Ok(());
        }
        if self.buffer.is_empty() {
            self.start = self.position;
            self.source_start = self.source_position;
        }
        let raw = self.width(run);
        if raw > self.limit - self.raw_length()
            || run.len() > self.decoded_limit - self.buffer.len()
        {
            return Err(self.overflow(run));
        }
        // Within spare capacity the ceilings already hold, so only growth
        // takes the checked path. Short runs (small chunks) are appended and
        // screened byte by byte, which is cheaper than a copy call and a
        // screen of the whole token; longer ones leave the token unscreened.
        let spare = self.buffer.capacity() - self.buffer.len();
        match run {
            _ if run.len() <= 8 && run.len() <= spare => self.screened &= self.screened_push(run),
            _ if run.len() <= spare => {
                self.buffer.extend_from_slice(run);
                self.screened = false;
            }
            _ => self.append_slice(run)?,
        }
        self.position += run.len();
        self.source_position += raw;
        Ok(())
    }

    /// Raw length of decoded token bytes in source bytes.
    fn width(&self, bytes: &[u8]) -> usize {
        match self.encoding {
            SourceEncoding::Utf8 => bytes.len(),
            encoding => decoded_width(encoding, bytes),
        }
    }

    /// A run that would exceed a ceiling is consumed through its first
    /// offending byte, as a byte-wise scan would, without being allocated.
    #[cold]
    #[inline(never)]
    fn overflow(&mut self, run: &[u8]) -> Error {
        let available_raw = self.limit - self.raw_length();
        let available_decoded = self.decoded_limit - self.buffer.len();
        let mut used = 0;
        let (through, limit) = run
            .iter()
            .enumerate()
            .find_map(|(index, byte)| {
                used += self.width(std::slice::from_ref(byte));
                if used > available_raw {
                    Some((index + 1, Limit::TokenBytes))
                } else {
                    (index >= available_decoded).then_some((index + 1, Limit::DecodedTokenBytes))
                }
            })
            .expect("an offending byte");
        self.position += through;
        self.source_position += self.width(&run[..through]);
        Error::new(ErrorKind::LimitExceeded(limit), self.diagnostic_start())
    }

    /// While no token is buffered in plain UTF-8 mode, the absolute offset of
    /// the next byte and whether a text-terminating `<` awaits replay.
    pub(crate) fn idle_utf8(&self) -> Option<(usize, bool)> {
        (self.ready.is_none()
            && self.buffer.is_empty()
            && matches!(self.scan, Scan::Text)
            && self.encoding == SourceEncoding::Utf8
            && self.position == self.source_position)
            .then_some((self.position, self.lookahead.is_some()))
    }

    /// Longest token both byte ceilings accept without diagnosing it.
    pub(crate) fn borrow_limit(&self) -> usize {
        self.limit.min(self.decoded_limit)
    }

    /// Accounts for an adopted token ending at absolute `end`.
    /// Text also consumes its terminating `<` as replayed lookahead, exactly
    /// as the incremental scanner does.
    pub(crate) fn skip_borrowed(&mut self, kind: TokenKind, end: usize) {
        self.lookahead = (kind == TokenKind::Text).then_some((end, end));
        self.position = end + usize::from(kind == TokenKind::Text);
        self.source_position = self.position;
    }

    pub(crate) fn finish_step(&mut self) -> Result<(), Error> {
        // No input readies no token.
        self.advance(&[])?;
        match self.scan {
            Scan::Text if self.buffer.is_empty() => Ok(()),
            Scan::Text => {
                self.mark(TokenKind::Text, self.position);
                Ok(())
            }
            Scan::Prefix if self.buffer.starts_with(b"<!") => {
                self.mark(TokenKind::InvalidMarkup, self.position);
                Ok(())
            }
            _ => Err(Error::new(
                ErrorKind::UnexpectedEof,
                self.diagnostic_start(),
            )),
        }
    }

    /// The kind of a start tag or CDATA section cut off at EOF, whose start
    /// alone can fail a structural check.
    pub(crate) fn cut_kind(&self) -> Option<TokenKind> {
        match self.scan {
            Scan::Delimited {
                kind: TokenKind::Cdata,
                ..
            } => Some(TokenKind::Cdata),
            Scan::Prefix | Scan::Tag { .. } if self.buffer.get(1) != Some(&b'/') => {
                Some(TokenKind::Start)
            }
            _ => None,
        }
    }

    fn append_slice(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let Some(needed) = self
            .buffer
            .len()
            .checked_add(bytes.len())
            .filter(|n| *n <= self.decoded_limit)
        else {
            return Err(Error::new(
                ErrorKind::LimitExceeded(Limit::DecodedTokenBytes),
                self.diagnostic_start(),
            ));
        };
        // Explicit geometric growth caps requested scratch capacity at the
        // token ceiling; reserving one byte exactly would be quadratic.
        if needed > self.buffer.capacity() {
            let target = self
                .buffer
                .capacity()
                .saturating_mul(2)
                .max(64)
                .max(needed)
                .min(match self.encoding {
                    SourceEncoding::Utf8 | SourceEncoding::Custom => self.limit,
                    // A UTF-16 code unit produces at most three UTF-8 bytes;
                    // surrogate pairs produce fewer bytes per source byte.
                    SourceEncoding::Utf16 { .. } => (self.limit / 2).saturating_mul(3),
                    // A byte-charset byte produces at most three UTF-8 bytes.
                    SourceEncoding::Byte(_) | SourceEncoding::Ebcdic(_) => {
                        self.limit.saturating_mul(3)
                    }
                    // A UCS-4 unit produces at most four UTF-8 bytes.
                    SourceEncoding::Ucs4 { .. } => self.limit,
                })
                .min(self.decoded_limit);
            self.buffer
                .try_reserve_exact(target - self.buffer.len())
                .map_err(|_| Error::new(ErrorKind::Allocation, self.diagnostic_start()))?;
        }
        self.buffer.extend_from_slice(bytes);
        self.screened = false;
        Ok(())
    }

    fn mark(&mut self, kind: TokenKind, end: usize) {
        self.mark_at(kind, end, self.source_position)
    }

    fn mark_at(&mut self, kind: TokenKind, end: usize, source_end: usize) {
        self.span = TokenSpan {
            decoded: self.start..end,
            source: self.source_start..source_end,
            encoding: self.encoding,
        };
        self.ready = Some(kind);
    }

    #[cfg(test)]
    fn feed(
        &mut self,
        mut input: &[u8],
        mut emit: impl FnMut(TokenKind, &[u8], TokenSpan) -> Result<(), Error>,
    ) -> Result<(), Error> {
        while !input.is_empty() {
            let consumed = self.advance(input)?;
            input = &input[consumed..];
            if let Some((kind, bytes, span)) = self.current() {
                emit(kind, bytes, span.clone())?;
                self.release();
            }
        }
        Ok(())
    }

    #[cfg(test)]
    fn finish(
        &mut self,
        mut emit: impl FnMut(TokenKind, &[u8], TokenSpan) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.finish_step()?;
        if let Some((kind, bytes, span)) = self.current() {
            emit(kind, bytes, span.clone())?;
            self.release();
        }
        Ok(())
    }
}

/// [`SourceEncoding::source_length`] out of line, so the UTF-8 token loop
/// keeps no vector state for it.
#[inline(never)]
fn decoded_width(encoding: SourceEncoding, bytes: &[u8]) -> usize {
    encoding.source_length(bytes)
}

/// Kind, bytes consumed from this window and quote-pair hint. A replayed
/// opening `<` belongs to the preceding window. Incomplete tokens, DOCTYPE
/// and invalid declarations stay with the incremental scanner.
#[inline(always)]
pub(crate) fn complete_token<const REFERENCES: bool>(
    input: &[u8],
    replay: bool,
) -> Option<(TokenKind, usize, u8)> {
    let markup = if replay {
        Some(input)
    } else {
        input.strip_prefix(b"<")
    };
    if let Some(rest) = markup {
        let skip = input.len() - rest.len();
        let (kind, _) = markup_kind(rest);
        let (length, n) = markup_end(kind, rest)?;
        return Some((kind, length + skip, n.min(u8::MAX as usize) as u8));
    }
    // In DTD content, hand a reference before the next '<' to the coordinator.
    let end = if REFERENCES {
        memchr2(b'<', b'&', input).filter(|&i| input[i] == b'<')?
    } else {
        memchr(b'<', input)?
    };
    Some((TokenKind::Text, end, 0))
}

/// A token ceiling: its bytes and the limit reported beyond them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TokenLimit {
    pub(crate) bytes: usize,
    kind: Limit,
}

impl TokenLimit {
    /// The tighter of the source and decoded ceilings of UTF-8 text.
    pub(crate) fn new(source: usize, decoded: usize) -> Self {
        match decoded < source {
            true => Self {
                bytes: decoded,
                kind: Limit::DecodedTokenBytes,
            },
            false => Self {
                bytes: source,
                kind: Limit::TokenBytes,
            },
        }
    }
    pub(crate) fn error(self, offset: usize) -> Error {
        Error::new(ErrorKind::LimitExceeded(self.kind), offset)
    }

    /// Only hand the delimiter search bytes inside both token ceilings.
    pub(crate) fn markup(
        self,
        kind: TokenKind,
        tail: &[u8],
        at: usize,
    ) -> Result<(usize, usize), Error> {
        let window = &tail[..tail.len().min(self.bytes)];
        if let Some((length, values)) = window.get(1..).and_then(|rest| markup_end(kind, rest)) {
            return Ok((at + 1 + length, values));
        }
        Err(if tail.len() > self.bytes {
            self.error(at)
        } else {
            Error::new(ErrorKind::UnexpectedEof, at)
        })
    }
}

pub(crate) const COMMENT: &[u8] = b"<!--";
pub(crate) const CDATA: &[u8] = b"<![CDATA[";
const DOCTYPE: &[u8] = b"<!DOCTYPE";

/// The only markup families beginning with `<!`.
fn declaration(third: u8) -> (&'static [u8], TokenKind, u8) {
    match third {
        b'-' => (COMMENT, TokenKind::Comment, b'-'),
        b'[' => (CDATA, TokenKind::Cdata, b']'),
        b'D' => (DOCTYPE, TokenKind::Dtd, 0),
        _ => (b"", TokenKind::InvalidMarkup, 0),
    }
}

/// Classify markup following a consumed `<`. For invalid declarations,
/// return the extent through the mismatch, including the opening `<`.
#[inline(always)]
pub(crate) fn markup_kind(rest: &[u8]) -> (TokenKind, usize) {
    match rest {
        [b'!', third, ..] => {
            let (family, kind, _) = declaration(*third);
            if family.is_empty() {
                return (TokenKind::InvalidMarkup, 3);
            }
            if rest.starts_with(&family[1..]) {
                return (kind, family.len());
            }
            let matched = rest
                .iter()
                .zip(&family[1..])
                .take_while(|(a, b)| a == b)
                .count();
            (TokenKind::InvalidMarkup, 1 + rest.len().min(matched + 1))
        }
        [b'!'] => (TokenKind::InvalidMarkup, 2),
        [b'?', ..] => (TokenKind::Instruction, 2),
        [b'/', ..] => (TokenKind::End, 2),
        _ => (TokenKind::Start, 1),
    }
}

/// Length after `<` and number of quoted values, within the caller's
/// bounded window. Classification may have read a longer prefix.
#[inline]
fn markup_end(kind: TokenKind, rest: &[u8]) -> Option<(usize, usize)> {
    let (prefix, delimiter): (usize, &[u8]) = match kind {
        TokenKind::Comment => (3, b"-->"),
        TokenKind::Cdata => (8, b"]]>"),
        TokenKind::Instruction => (1, b"?>"),
        TokenKind::Start | TokenKind::End => return tag_close_counting(rest),
        _ => return None,
    };
    let at = find(rest.get(prefix..)?, delimiter)?;
    Some((prefix + at + delimiter.len(), 0))
}

/// Smallest input worth checking for a whole token to adopt in one copy.
const ADOPT_WINDOW: usize = 32;

/// First occurrence of a short delimiter such as `-->`. Its first byte is
/// located with `memchr`, avoiding a substring searcher's per-call setup,
/// which dominates on the small tokens of typical documents.
pub(crate) fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    memchr_iter(needle[0], haystack).find(|at| haystack[*at..].starts_with(needle))
}

/// Length through the first unquoted `>` and number of quoted values.
#[inline]
pub(crate) fn tag_close_counting(bytes: &[u8]) -> Option<(usize, usize)> {
    // A single quote style paired before the first '>' proves the bound.
    let end = memchr(b'>', bytes)?;
    let head = &bytes[..end];
    for (quote, other) in [(b'\'', b'"'), (b'"', b'\'')] {
        if memchr(other, head).is_none() {
            let count = memchr_iter(quote, head).count();
            if count.is_multiple_of(2) {
                return Some((end + 1, count / 2));
            }
            break;
        }
    }
    let (mut at, mut values) = (0, 0);
    loop {
        at += memchr3(b'\'', b'"', b'>', &bytes[at..])?;
        if bytes[at] == b'>' {
            return Some((at + 1, values));
        }
        let quote = bytes[at];
        at += 1;
        at += memchr(quote, &bytes[at..])? + 1;
        values += 1;
    }
}

/// End of a comment, CDATA or PI body: the length through the first `>`
/// preceded by enough `marker` bytes (two, or one `?`), counting `run`
/// markers that already trail before `input`. Otherwise the trailing run.
fn delimited_end(input: &[u8], marker: u8, run: u8) -> Result<usize, u8> {
    let needed = if marker == b'?' { 1 } else { 2 };
    let trailing = |bytes: &[u8]| {
        let count = bytes
            .iter()
            .rev()
            .take(needed)
            .take_while(|byte| **byte == marker)
            .count();
        let carried = if count == bytes.len() { run } else { 0 };
        (count as u8 + carried).min(needed as u8)
    };
    // Any earlier '>' already interrupts the marker run.
    for close in memchr_iter(b'>', input) {
        if usize::from(trailing(&input[..close])) == needed {
            return Ok(close + 1);
        }
    }
    Err(trailing(input))
}

#[cfg(test)]
#[path = "../tests/internal/tokenizer.rs"]
mod tests;

pub(crate) mod reference;

pub(crate) mod text;
