//! Recognize one complete, already character-checked token in a contiguous
//! window. Keep only the slices needed to build its event. No parser state
//! changes until the token is complete, so any miss (including a split
//! token, a limit or unusual spelling) can restart at the same byte.

use super::*;
use std::num::{NonZeroU8, NonZeroU16};

/// A contiguous window may end inside a token. Only a completed
/// streaming token has both an exact boundary and a reservation hint.
#[derive(Clone, Copy)]
enum Window {
    Slice,
    Dtd,
    Counted(NonZeroU8),
}

pub(crate) enum PlainToken<'a> {
    Text(&'a str, bool),
    End(&'a str),
    Bare(&'a str, Option<NonZeroU16>, bool),
    Start(Tag<'a>),
    Leaf(Leaf<'a>, usize),
}

/// Resolved names and content. Attributes are already in the caller's store.
pub(crate) enum Resolved<'a> {
    Element(Name<'a>, bool),
    End,
    Text(Cow<'a, str>),
    Leaf(Leaf<'a>),
}

/// Fully validated markup with no normalization, namespace or catalog work.
#[derive(Clone, Copy)]
pub(crate) enum Leaf<'a> {
    Comment(&'a str),
    Cdata(&'a str),
    Instruction(&'a str, &'a str),
}

impl<'a> Leaf<'a> {
    #[inline]
    fn kind(self) -> TokenKind {
        match self {
            Self::Comment(_) => TokenKind::Comment,
            Self::Cdata(_) => TokenKind::Cdata,
            Self::Instruction(..) => TokenKind::Instruction,
        }
    }

    #[inline]
    pub(crate) fn event(self) -> Event<'a> {
        match self {
            Self::Comment(s) => Event::Comment(Cow::Borrowed(s)),
            Self::Cdata(s) => Event::Cdata(Cow::Borrowed(s)),
            Self::Instruction(target, data) => Event::ProcessingInstruction {
                target: Cow::Borrowed(target),
                data: Cow::Borrowed(data),
            },
        }
    }
}

/// A consumer chooses the representation of the result at compile time.
/// Only event delivery needs the closing name and a separate list.
trait Destination<'a>: Sized {
    type Item;
    fn tag<'s: 'a>(
        self,
        state: &mut ParserState<'s>,
        tag: &Tag<'a>,
        start: usize,
        retain: impl Retain<'a, 's>,
    ) -> Result<Self::Item, Error>;
    fn text(value: Cow<'a, str>) -> Self::Item;
    fn leaf(value: Leaf<'a>) -> Self::Item;
    fn end<'s: 'a>(
        state: &mut ParserState<'s>,
        raw: &'a str,
        offset: usize,
    ) -> Result<Self::Item, Error>;
    fn bare(name: Name<'a>, empty: bool) -> Self::Item;
}

struct Tree<'store, 'a> {
    attributes: &'store mut Vec<Attribute<'a>>,
    hint: usize,
}

impl<'a> Destination<'a> for Tree<'_, 'a> {
    type Item = Resolved<'a>;
    #[inline(always)]
    fn tag<'s: 'a>(
        self,
        state: &mut ParserState<'s>,
        tag: &Tag<'a>,
        start: usize,
        retain: impl Retain<'a, 's>,
    ) -> Result<Self::Item, Error> {
        let Tree { attributes, hint } = self;
        if !matches!(tag.fields, Fields::Complete(0)) && attributes.capacity() == 0 && hint != 0 {
            let _ = attributes.try_reserve_exact(hint);
        }
        let name = state.read_tag(tag, start, attributes, retain)?;
        Ok(Resolved::Element(name, tag.empty))
    }
    fn text(value: Cow<'a, str>) -> Self::Item {
        Resolved::Text(value)
    }
    fn leaf(value: Leaf<'a>) -> Self::Item {
        Resolved::Leaf(value)
    }
    fn end<'s: 'a>(
        state: &mut ParserState<'s>,
        raw: &'a str,
        offset: usize,
    ) -> Result<Self::Item, Error> {
        if state.saw_owned_uri {
            state.close(Cow::Borrowed(raw), offset)?;
        } else {
            state.pop_frame();
        }
        Ok(Resolved::End)
    }
    fn bare(name: Name<'a>, empty: bool) -> Self::Item {
        Resolved::Element(name, empty)
    }
}

struct Events;

impl<'a> Destination<'a> for Events {
    type Item = Option<Event<'a>>;
    #[inline(never)]
    fn tag<'s: 'a>(
        self,
        state: &mut ParserState<'s>,
        tag: &Tag<'a>,
        start: usize,
        retain: impl Retain<'a, 's>,
    ) -> Result<Self::Item, Error> {
        let mut attributes = state.take_attributes();
        let name = state.read_tag(tag, start, &mut attributes, retain)?;
        Ok(Some(element_event(name, attributes, tag.empty)))
    }
    fn text(value: Cow<'a, str>) -> Self::Item {
        Some(Event::Text(value))
    }
    fn leaf(value: Leaf<'a>) -> Self::Item {
        Some(value.event())
    }
    #[inline(always)]
    fn end<'s: 'a>(
        state: &mut ParserState<'s>,
        raw: &'a str,
        offset: usize,
    ) -> Result<Self::Item, Error> {
        Ok(Some(Event::End(state.close(Cow::Borrowed(raw), offset)?)))
    }
    fn bare(name: Name<'a>, empty: bool) -> Self::Item {
        Some(element_event(name, Vec::new(), empty))
    }
}

const INLINE_FIELDS: usize = 10;

/// Only a complete list has an exact count. A full table can be followed
/// by a malformed suffix with no quote pairs. Its count is only a hint.
#[derive(Clone, Copy)]
enum Fields {
    Complete(u8),
    Continue { reserve: u8 },
}

/// The two masks record which attributes need namespace processing and
/// which values contain a reference or whitespace to normalize.
/// The bound also limits the work lost on a late miss.
pub(crate) struct Tag<'a> {
    raw: &'a str,
    name_end: u16,
    prefix: Option<NonZeroU16>,
    qualified: u16,
    // Offsets of each attribute name, equals sign and closing quote.
    attributes: [(u16, u16, u16); INLINE_FIELDS],
    normalize: u16,
    fields: Fields,
    empty: bool,
}

impl PlainToken<'_> {
    #[inline]
    pub(crate) fn normalizes_attributes(&self) -> bool {
        // The suffix may have normalized values in the owned tree's scratch.
        matches!(self, Self::Start(tag) if tag.normalize != 0 || matches!(tag.fields, Fields::Continue { .. }))
    }

    #[inline(always)]
    pub(crate) fn extent(&self) -> (TokenKind, usize) {
        match self {
            Self::Text(text, _) => (TokenKind::Text, text.len()),
            Self::End(name) => (TokenKind::End, name.len() + 3),
            Self::Bare(name, _, empty) => (TokenKind::Start, name.len() + 2 + usize::from(*empty)),
            Self::Start(tag) => (TokenKind::Start, tag.raw.len()),
            Self::Leaf(leaf, len) => (leaf.kind(), *len),
        }
    }
}

// The ASCII NCName subset shared by both editions. The following
// delimiter must still be checked by the caller.
#[inline(always)]
pub(super) fn name_end(bytes: &[u8], at: usize) -> Option<usize> {
    if NAME_BYTES[usize::from(*bytes.get(at)?)] != (START | CONTINUE) {
        return None;
    }
    let mut end = at + 1;
    while let Some(&b) = bytes.get(end) {
        if NAME_BYTES[usize::from(b)] & (CONTINUE | COLON) != CONTINUE {
            break;
        }
        end += 1;
    }
    Some(end)
}

impl<'a> Tag<'a> {
    fn scan(
        text: &'a str,
        bytes: &[u8],
        element_end: usize,
        prefix: Option<NonZeroU16>,
        scan_name: impl Fn(usize) -> Option<usize>,
        window: Window,
        limit: usize,
    ) -> Option<PlainToken<'a>> {
        let mut qualified = 0u16;
        let mut at = element_end;
        const {
            assert!(INLINE_FIELDS <= u16::BITS as usize);
            assert!(
                INLINE_FIELDS <= EXPECTED_ATTRIBUTES && EXPECTED_ATTRIBUTES <= u8::MAX as usize
            );
        }
        let mut attributes = [(0, 0, 0); INLINE_FIELDS];
        let mut count = 0;
        let mut normalize = 0u16;
        let (end, empty, fields) = loop {
            let before = at;
            while space(*bytes.get(at)?) {
                at += 1;
            }
            match bytes[at] {
                b'>' => break (at + 1, false, Fields::Complete(count as u8)),
                b'/' if bytes.get(at + 1) == Some(&b'>') => {
                    break (at + 2, true, Fields::Complete(count as u8));
                }
                _ if at == before => return None,
                _ if count == INLINE_FIELDS => {
                    let (end, reserve) = match window {
                        Window::Dtd => return None,
                        Window::Counted(reserve) => {
                            if bytes.len() != text.len() {
                                return None;
                            }
                            (bytes.len(), reserve.get())
                        }
                        Window::Slice => {
                            let (len, values) = crate::tokenizer::tag_close_counting(&bytes[at..])?;
                            (at + len, (count + values).min(EXPECTED_ATTRIBUTES) as u8)
                        }
                    };
                    break (end, bytes[end - 2] == b'/', Fields::Continue { reserve });
                }
                _ => {}
            }
            let mut key_end = scan_name(at)?;
            if bytes.get(key_end) == Some(&b':') {
                key_end = scan_name(key_end + 1)?;
                // xml:id diagnostics are deferred until after namespace
                // checks and any DTD defaults have been applied.
                if &bytes[at..key_end] == b"xml:id" {
                    return None;
                }
                qualified |= 1 << count;
            } else if &bytes[at..key_end] == b"xmlns" {
                qualified |= 1 << count;
            }
            let [b'=', quote @ (b'\'' | b'"'), ..] = &bytes[key_end..] else {
                return None;
            };
            let end = match value_end(bytes, key_end + 2, *quote)? {
                ValueEnd::Literal(end) => end,
                ValueEnd::Normalize(end) => {
                    normalize |= 1 << count;
                    end
                }
                ValueEnd::Less(_) => return None,
            };
            attributes[count] = (at as u16, key_end as u16, end as u16);
            count += 1;
            at = end + 1;
        };
        if count > limit || (matches!(window, Window::Dtd) && normalize != 0) {
            return None;
        }
        Some(PlainToken::Start(Self {
            name_end: element_end as u16,
            prefix,
            qualified,
            attributes,
            normalize,
            fields,
            empty,
            raw: &text[..end],
        }))
    }
}

const TEXT_PREFIX: usize = 32;

/// Continue past the scalar prefix using block searches. A DTD
/// reference may end the token well before the next markup boundary.
#[inline(never)]
fn long_text<'a>(text: &'a str, bytes: &[u8], changed: bool, dtd: bool) -> Option<PlainToken<'a>> {
    let tail = bytes.get(TEXT_PREFIX..)?;
    let end = if dtd {
        memchr::memchr3(b'<', b'&', b'\r', tail)?
    } else {
        memchr(b'<', tail)?
    };
    if tail[end] != b'<' {
        return None;
    }
    let changed = changed | text_changes(&tail[..end]).ok()?;
    Some(PlainToken::Text(&text[..TEXT_PREFIX + end], changed))
}

impl<'source> ParserState<'source> {
    /// A bare start tag needs just its name. Only construct the field
    /// table for attributes or trailing whitespace.
    #[inline(always)]
    fn scan_start<'a>(
        &self,
        text: &'a str,
        bytes: &[u8],
        window: Window,
    ) -> Option<PlainToken<'a>> {
        let bytes = &bytes[..bytes.len().min(u16::MAX as usize)];
        let scan_name = |at| {
            name_end(bytes, at).or_else(|| {
                if self.budget.old10() || bytes.get(at)?.is_ascii() {
                    return None;
                }
                let raw = text.get(at..text.floor_char_boundary(bytes.len()))?;
                let len = crate::name::name_prefix_len(raw, false);
                (len != 0).then_some(at + len)
            })
        };
        let mut end = scan_name(1)?;
        let mut prefix = None;
        if bytes.get(end) == Some(&b':') {
            prefix = NonZeroU16::new((end - 1) as u16);
            end = scan_name(end + 1)?;
        }

        match &bytes[end..] {
            [b'>', ..] => return Some(PlainToken::Bare(&text[1..end], prefix, false)),
            [b'/', b'>', ..] => return Some(PlainToken::Bare(&text[1..end], prefix, true)),
            _ => {}
        }
        Tag::scan(
            text,
            bytes,
            end,
            prefix,
            scan_name,
            window,
            self.budget.limits.max_attributes,
        )
    }

    /// For a validated, complete token. Keep the general parser for
    /// recovery and for spellings outside the contiguous grammar.
    #[inline]
    pub(crate) fn process_complete<'event>(
        &mut self,
        kind: TokenKind,
        raw: &'event str,
        range: std::ops::Range<usize>,
        retain: impl Retain<'event, 'source>,
    ) -> Result<Option<Event<'event>>, Error>
    where
        'source: 'event,
    {
        // Complete text and end tags already have exact bounds. They
        // need no delimiter search. Recover fields only for start tags.
        if kind == TokenKind::Start
            && !self.recovers()
            && raw.starts_with('<')
            && let Some(ref token) = self.scan_start(
                raw,
                raw.as_bytes(),
                NonZeroU8::new(self.expected_attributes).map_or(Window::Slice, Window::Counted),
            )
            && token.extent().1 == raw.len()
        {
            self.expected_attributes = 0;
            return self.read_plain(token, range.start, retain);
        }
        self.process_token(kind, raw, range, retain)
    }

    /// Declarations, reserved names and catalog instructions have side
    /// effects or warnings even when their data is unremarkable.
    #[inline]
    fn plain_target(&self, target: &str) -> bool {
        !target
            .as_bytes()
            .get(..3)
            .is_some_and(|s| s.eq_ignore_ascii_case(b"xml"))
            && target != "oasis-xml-catalog"
            && !self.encoding.requires_declaration()
    }

    /// Stop before a CR, an ambiguous terminator or anything that
    /// needs a diagnostic. Only the general parser processes declarations.
    #[inline(always)]
    fn scan_leaf<'a>(&self, text: &'a str, bytes: &[u8]) -> Option<PlainToken<'a>> {
        let bytes = &bytes[..bytes.len().min(256)];
        // The first possible terminator must be unambiguous and no
        // newline conversion may be necessary.
        #[inline(always)]
        fn body_end(bytes: &[u8], at: usize, close: &[u8]) -> Option<usize> {
            let end = at
                + bytes[at..]
                    .iter()
                    .position(|&b| (b == close[0]) | (b == b'\r'))?;
            bytes[end..].starts_with(close).then_some(end)
        }
        use crate::tokenizer::{CDATA, COMMENT};
        let (leaf, end) = if bytes.starts_with(COMMENT) {
            let end = body_end(bytes, COMMENT.len(), b"-->")?;
            (Leaf::Comment(&text[COMMENT.len()..end]), end + 3)
        } else if bytes.starts_with(CDATA) {
            let end = body_end(bytes, CDATA.len(), b"]]>")?;
            (Leaf::Cdata(&text[CDATA.len()..end]), end + 3)
        } else if bytes.starts_with(b"<?") {
            let name = name_end(bytes, 2)?;
            let target = &text[2..name];
            if !self.plain_target(target) {
                return None;
            }
            let mut at = name;
            while space(*bytes.get(at)?) {
                at += 1;
            }
            let end = body_end(bytes, at, b"?>")?;
            if at == name && at != end {
                return None;
            }
            (Leaf::Instruction(target, &text[at..end]), end + 2)
        } else {
            return None;
        };
        Some(PlainToken::Leaf(leaf, end))
    }

    /// Only for strict UTF-8 windows. The byte limit can split a scalar,
    /// so slice text only at proven delimiters.
    #[inline(always)]
    pub(crate) fn scan_plain<'a>(
        &self,
        text: &'a str,
        limit: usize,
        dtd: bool,
    ) -> Option<PlainToken<'a>> {
        let bytes = &text.as_bytes()[..text.len().min(limit)];
        match bytes {
            [b'<', b'/', rest @ ..] => {
                let open = self.open_name()?;
                if rest.get(open.len()) == Some(&b'>') && rest.starts_with(open.as_bytes()) {
                    Some(PlainToken::End(&text[2..2 + open.len()]))
                } else {
                    None
                }
            }
            [b'<', b'!' | b'?', ..] if !dtd && self.in_content() => self.scan_leaf(text, bytes),
            [b'<', ..] => {
                self.scan_start(text, bytes, if dtd { Window::Dtd } else { Window::Slice })
            }
            [b'\n' | b' ' | b'\t', b'<', ..] if self.in_content() => {
                Some(PlainToken::Text(&text[..1], false))
            }
            [] => None,
            _ if self.in_content() => {
                // One pass finds the markup boundary and flags normalization.
                // The controller has to see references before text is committed.
                let mut changed = false;
                for (at, &byte) in bytes.iter().take(TEXT_PREFIX).enumerate() {
                    match byte {
                        b'<' => return Some(PlainToken::Text(&text[..at], changed)),
                        b']' if bytes[at..].starts_with(b"]]>") => return None,
                        // A complete general reference ends the preceding text.
                        // Leave the reference itself to the DTD controller.
                        b'&' if dtd && at > 0 => {
                            let end = name_end(bytes, at + 1)?;
                            return (bytes.get(end) == Some(&b';')
                                && crate::escape::predefined(&text[at + 1..end]).is_none())
                            .then_some(PlainToken::Text(&text[..at], false));
                        }
                        b'&' | b'\r' if dtd => return None,
                        b'&' | b'\r' => changed = true,
                        _ => {}
                    }
                }
                long_text(text, bytes, changed, dtd)
            }
            _ => None,
        }
    }

    #[inline(always)]
    pub(crate) fn read_plain<'event>(
        &mut self,
        token: &PlainToken<'event>,
        start: usize,
        retain: impl Retain<'event, 'source>,
    ) -> Result<Option<Event<'event>>, Error>
    where
        'source: 'event,
    {
        self.resolve_plain(token, start, retain, Events)
    }

    /// Emit the largest run of complete slice tokens the caller accepts.
    /// The DTD controller also restricts references and meters scan work.
    /// Keep one loop per destination, shared before and after a DOCTYPE.
    #[inline(never)]
    pub(crate) fn drain_tree(
        &mut self,
        input: &'source str,
        at: usize,
        limit: usize,
        work: Option<&mut crate::tokenizer::text::Work>,
        mut append: impl FnMut(
            &mut Self,
            &PlainToken<'source>,
            usize,
            crate::SourceOrigin,
        ) -> Result<(), Error>,
    ) -> Result<usize, Error> {
        // Scanning and processing each cost one unit per byte. No other
        // operation in this loop spends DTD work. Stop before the first
        // unaffordable token so the controller diagnoses it normally.
        let ceiling = work
            .as_ref()
            .map_or(input.len(), |w| at + w.remaining() / 2);
        let mut start = at;
        let mut result = Ok(());
        while let Some(ref token) = self.scan_plain(&input[start..], limit, work.is_some()) {
            let end = start + token.extent().1;
            if end > ceiling {
                break;
            }
            result = append(self, token, start, crate::SourceOrigin::input(start..end));
            start = end;
            if result.is_err() {
                break;
            }
        }
        if let Some(work) = work {
            work.spend((start - at) * 2);
        }
        result.map(|()| start)
    }

    /// Slice builders can write directly to the final attribute store.
    #[inline(always)]
    pub(crate) fn read_tree(
        &mut self,
        token: &PlainToken<'source>,
        start: usize,
        attributes: &mut Vec<Attribute<'source>>,
        hint: usize,
    ) -> Result<Resolved<'source>, Error> {
        self.resolve_plain(token, start, BorrowInput, Tree { attributes, hint })
    }

    /// The single semantic transition for a complete token, regardless
    /// of who owns the attribute list or how names are retained.
    #[inline(always)]
    fn resolve_plain<'event, D: Destination<'event>>(
        &mut self,
        token: &PlainToken<'event>,
        start: usize,
        retain: impl Retain<'event, 'source>,
        store: D,
    ) -> Result<D::Item, Error>
    where
        'source: 'event,
    {
        self.settle();
        self.check_event_limit(start)?;
        let result = match *token {
            // A leading CRLF can normalize to one borrowed suffix. Keep the
            // full charge and extent. DTD runs stop at CR, and NOCDATA
            // joins may reuse the capacity of an owned first chunk.
            PlainToken::Text(raw, true)
                if raw.starts_with("\r\n")
                    && !self.flags.cdata_as_text()
                    && !ValueKind::Text.changes(&raw[2..]) =>
            {
                self.budget.charge_owned(raw.len(), start)?;
                D::text(Cow::Borrowed(&raw[1..]))
            }
            PlainToken::Text(text, changed) => {
                D::text(self.character_data(text, start, changed, false)?)
            }
            PlainToken::Leaf(Leaf::Cdata(value), _) if self.flags.cdata_as_text() => {
                D::text(Cow::Borrowed(value))
            }
            PlainToken::Leaf(value, _) => D::leaf(value),
            PlainToken::Bare(raw, prefix, empty) => {
                let prefix = prefix.map(NonZeroUsize::from);
                self.check_token_start(TokenKind::Start, start)?;
                let name = self.resolve_name(Cow::Borrowed(raw), prefix, start + 1)?;
                if prefix.is_some() && name.namespace().is_none() {
                    self.budget
                        .recover(Error::new(ErrorKind::Namespace, start + 1))?;
                }
                self.enter(raw, prefix, empty, self.bindings.len(), start, retain)?;
                D::bare(name, empty)
            }
            PlainToken::End(name) => D::end(self, name, start + 2)?,
            PlainToken::Start(ref fields) => store.tag(self, fields, start, retain)?,
        };
        self.events += 1;
        Ok(result)
    }

    #[inline(always)]
    fn read_tag<'event>(
        &mut self,
        tag: &Tag<'event>,
        start: usize,
        attributes: &mut Vec<Attribute<'event>>,
        retain: impl Retain<'event, 'source>,
    ) -> Result<Name<'event>, Error>
    where
        'source: 'event,
    {
        self.check_token_start(TokenKind::Start, start)?;
        let first = attributes.len();
        let hint = usize::from(match tag.fields {
            Fields::Complete(n) | Fields::Continue { reserve: n } => n,
        });
        if attributes.capacity() - first < hint {
            if first == 0 {
                attributes.try_reserve_exact(hint)
            } else {
                attributes.try_reserve(hint)
            }
            .at(start)?;
        }
        let qualified = &tag.raw[1..usize::from(tag.name_end)];
        let scope = self.bindings.len();
        let prefix = tag.prefix.map(NonZeroUsize::from);
        if tag.qualified != 0 {
            return self.read_fields::<true>(tag, start, attributes, retain);
        }
        let count = match tag.fields {
            Fields::Complete(n) if tag.normalize == 0 => usize::from(n),
            _ => return self.read_fields::<false>(tag, start, attributes, retain),
        };

        let name = self.resolve_name(Cow::Borrowed(qualified), prefix, start + 1)?;
        let mut seen = 0u64;
        for &(at, key_end, end) in &tag.attributes[..count] {
            let key = &tag.raw[usize::from(at)..usize::from(key_end)];
            let value = &tag.raw[usize::from(key_end) + 2..usize::from(end)];
            if count > 1 {
                let bit = name_bit(key);
                if seen & bit != 0
                    && attributes[first..]
                        .iter()
                        .any(|a| a.name.qualified() == key)
                {
                    return Err(Error::new(ErrorKind::DuplicateAttribute, start));
                }
                seen |= bit;
            }
            attributes.push(Attribute {
                name: Name::from_validated_parts(Cow::Borrowed(key), None, None),
                value: Cow::Borrowed(value),
            });
        }
        if prefix.is_some() && name.namespace().is_none() {
            self.budget
                .recover(Error::new(ErrorKind::Namespace, start + 1))?;
        }
        self.enter(qualified, prefix, tag.empty, scope, start, retain)?;
        Ok(name)
    }

    // QUALIFIED describes the attributes, independent of the element prefix.
    // An unqualified normalized value needs no namespace or declaration work.
    fn read_fields<'event, const QUALIFIED: bool>(
        &mut self,
        tag: &Tag<'event>,
        start: usize,
        attributes: &mut Vec<Attribute<'event>>,
        retain: impl Retain<'event, 'source>,
    ) -> Result<Name<'event>, Error>
    where
        'source: 'event,
    {
        let scope = self.bindings.len();
        let first = attributes.len();
        let qualified = &tag.raw[1..usize::from(tag.name_end)];
        let prefix = tag.prefix.map(NonZeroUsize::from);
        let count = match tag.fields {
            Fields::Complete(n) => usize::from(n),
            Fields::Continue { .. } => INLINE_FIELDS,
        };
        for (i, &(at, key_end, value_end)) in tag.attributes[..count].iter().enumerate() {
            let key = &tag.raw[usize::from(at)..usize::from(key_end)];
            let (prefix, declaration) = if QUALIFIED && tag.qualified & (1 << i) != 0 {
                let split = key
                    .as_bytes()
                    .iter()
                    .position(|&b| b == b':')
                    .and_then(NonZeroUsize::new);
                let declaration = if key == "xmlns" {
                    Some("")
                } else {
                    key.strip_prefix("xmlns:")
                };
                (split, declaration)
            } else {
                (None, None)
            };
            let value = &tag.raw[usize::from(key_end) + 2..usize::from(value_end)];
            let value = if tag.normalize & (1 << i) != 0 {
                self.normalize(
                    value,
                    start + usize::from(key_end) + 2,
                    ValueKind::Attribute,
                    false,
                    self.lends_namespaces && declaration.is_none(),
                )?
            } else {
                Cow::Borrowed(value)
            };
            let offset = start + usize::from(at);
            if QUALIFIED && key.starts_with("xml:") {
                self.check_xml_value(key, &value, offset)?;
            }
            if let Some(prefix) = declaration
                && !self.declare(prefix, &value, scope, offset, retain)?
            {
                continue;
            }
            attributes.push(Attribute {
                name: Name::from_validated_parts(Cow::Borrowed(key), prefix, None),
                value,
            });
        }
        let element = StartTag {
            qualified,
            prefix,
            start,
            empty: tag.empty,
            first,
            bindings_start: scope,
        };
        let (name, _) = if matches!(tag.fields, Fields::Continue { .. }) {
            // Start before the separator. The general scanner owns the
            // whitespace check and all suffix diagnostics.
            let scan = TagScanner {
                raw: &tag.raw[..tag.raw.len() - 1 - usize::from(tag.empty)],
                cursor: usize::from(tag.attributes[INLINE_FIELDS - 1].2) + 1,
                offset: start,
                old10: self.budget.old10,
            };
            self.finish_tag::<false, false>(element, attributes, retain, None, scan)?
        } else {
            self.resolve_tag(element, attributes, None, retain)?
        };
        Ok(name)
    }
}

/// With no bindings, distinct unprefixed attributes are already resolved.
/// Any other case needs the full namespace and diagnostic machinery.
fn simple_element(element: &Element<'_>) -> bool {
    let simple = |name: &Name<'_>| name.namespace().is_none() && is_ncname(name.qualified());
    let attributes = &element.attributes;
    attributes.len() <= SMALL_ATTRIBUTES
        && simple(&element.name)
        && attributes.iter().enumerate().all(|(i, attribute)| {
            let key = attribute.name.qualified();
            key != "xmlns"
                && simple(&attribute.name)
                && !attributes[..i]
                    .iter()
                    .any(|prior| prior.name.qualified() == key)
        })
}

impl ParserState<'static> {
    /// Writer has already checked characters, delimiters, output size and
    /// attribute count. Escaping is reversible and every replacement grows.
    /// Keep the same owned-byte charges as parsing the encoded spelling.
    /// On a miss the full parser starts with the preceding event released.
    pub(crate) fn accept_encoded(
        &mut self,
        event: &Event<'_>,
        start: usize,
        encoded_len: usize,
        normalized_attributes: usize,
    ) -> Result<bool, Error> {
        debug_assert!(self.checks_output);
        self.settle();
        match event {
            Event::Text(value) if self.in_content() && !value.is_empty() => {
                self.check_event_limit(start)?;
                if encoded_len != value.len() {
                    self.budget.charge_owned(encoded_len, start)?;
                }
            }
            // The encoder already rejected ambiguous delimiters. A CR
            // still needs the exact normalization charge and error offset.
            Event::Comment(value) | Event::Cdata(value) if !ValueKind::Literal.changes(value) => {
                self.check_event_limit(start)?;
                if matches!(event, Event::Cdata(_)) {
                    self.check_token_start(TokenKind::Cdata, start)?;
                }
            }
            Event::ProcessingInstruction { target, data }
                if self.plain_target(target)
                    && is_ncname(target)
                    && !ValueKind::Literal.changes(data) =>
            {
                self.check_event_limit(start)?;
            }
            Event::Start(element) | Event::Empty(element)
                if self.bindings.is_empty()
                    && normalized_attributes <= self.budget.remaining_owned()
                    && simple_element(element) =>
            {
                self.check_event_limit(start)?;
                self.check_token_start(TokenKind::Start, start)?;
                // If the sum would fail, reparse to identify the first
                // offending value and its precise offset.
                self.budget.charge_owned(normalized_attributes, start)?;
                self.enter(
                    element.name.qualified(),
                    None,
                    matches!(event, Event::Empty(_)),
                    0,
                    start,
                    CopyInput,
                )?;
            }
            Event::End(name)
                if self.bindings.is_empty()
                    && name.namespace().is_none()
                    && self
                        .stack
                        .last()
                        .is_some_and(|frame| frame.prefix_length.is_none())
                    && self.open_name() == Some(name.qualified()) =>
            {
                self.check_event_limit(start)?;
                self.pop_frame();
            }
            _ => return Ok(false),
        }
        self.events += 1;
        Ok(true)
    }
}
