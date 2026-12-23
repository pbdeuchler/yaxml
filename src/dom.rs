use std::borrow::Cow;
use std::collections::TryReserveError;
use std::ops::Range;

use crate::options::Flags;
use crate::parser::{Budget, Resolved};
use crate::reader::Slice;
use crate::xpath::tree::{self, NamespaceBinding};
use crate::{
    Attribute, Declaration, Doctype, Element, Error, ErrorKind, Event, Limits, Name, ParseOptions,
    Reader, SourceOrigin,
};

/// A node's index in its [`Document`]; meaningless in any other document.
///
/// Stored as index + 1 so `Option<NodeId>`, a node record's every link, is
/// one word.
#[derive(Clone, Copy, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct NodeId(std::num::NonZeroUsize);

impl NodeId {
    /// The ID of the node at `index`.
    pub(crate) const fn new(index: usize) -> Self {
        match std::num::NonZeroUsize::new(index.wrapping_add(1)) {
            Some(id) => Self(id),
            None => panic!("node index overflow"),
        }
    }

    /// The node's index.
    pub(crate) const fn index(self) -> usize {
        self.0.get() - 1
    }
}

impl std::fmt::Debug for NodeId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("NodeId")
            .field(&self.index())
            .finish()
    }
}

/// Bytes of the shortest attribute, ` a=''`.
const MIN_ATTRIBUTE: usize = 5;

/// The content of a [`Node`]. The XML declaration lives on the [`Document`].
#[derive(Debug)]
pub enum NodeKind<'input> {
    /// The synthetic document root.
    Document,
    /// The document type declaration, a child of the document root.
    Doctype(Doctype<'input>),
    /// An element, by its name; [`Node::attributes`] reads its attributes,
    /// which the document stores together.
    Element(Name<'input>),
    /// Character data.
    Text(Cow<'input, str>),
    /// A CDATA section.
    Cdata(Cow<'input, str>),
    /// A comment.
    Comment(Cow<'input, str>),
    /// A processing instruction.
    ProcessingInstruction {
        /// The target name.
        target: Cow<'input, str>,
        /// Everything after the target and its separating whitespace.
        data: Cow<'input, str>,
    },
    /// A kept general entity reference (libxml2's `XML_ENTITY_REF_NODE`),
    /// parsed without `NOENT`. Its children are the replacement text's nodes;
    /// an unloaded or undeclared entity has none.
    EntityRef(Cow<'input, str>),
}

/// A node. Records are in document order: a first child directly follows its
/// parent, so it is not stored.
#[derive(Debug)]
struct Record<'input> {
    kind: NodeKind<'input>,
    /// Its input span, or [`ELSEWHERE`]: an entry of `Document.origins`.
    span: (u32, u32),
    parent: Link,
    last_child: Link,
    next_sibling: Link,
    subtree_end: u32,
    /// An element's attributes: `Document.attributes[start..end]`.
    attributes: (u32, u32),
}

/// A [`NodeId`] in 32 bits, which [`stored`] checks every index fits.
type Link = Option<std::num::NonZeroU32>;

/// A link to the node at `index`.
#[inline]
fn link(index: u32) -> Link {
    std::num::NonZeroU32::new(index + 1)
}

#[inline]
fn linked(link: Link) -> Option<NodeId> {
    link.and_then(|id| std::num::NonZeroUsize::new(id.get() as usize))
        .map(NodeId)
}

/// No input span: they never end before they start.
const ELSEWHERE: (u32, u32) = (u32::MAX, 0);

/// An immutable XML tree that borrows unchanged strings from its input.
///
/// Parsing and dropping never recurse, so depth is bounded only by
/// [`Limits::max_depth`]. Use [`OwnedDocument`](crate::OwnedDocument) to
/// edit a tree or keep it past its input.
///
/// ```
/// use yaxml::Document;
///
/// let document = Document::parse("<r xmlns='urn:x'><item key='v'>a&amp;b</item></r>")?;
/// let item = document.root_element().first_child().unwrap();
/// assert_eq!(item.name().unwrap().namespace(), Some("urn:x"));
/// assert_eq!(item.attribute("key"), Some("v"));
/// assert_eq!(item.content().as_deref(), Some("a&b"));
/// # Ok::<(), yaxml::Error>(())
/// ```
#[derive(Debug)]
pub struct Document<'input> {
    nodes: Vec<Record<'input>>,
    /// Origins that are no input span of 32 bits, by node, in document order.
    origins: Vec<(u32, SourceOrigin)>,
    /// Every element's attributes in document order, each element's a
    /// contiguous run (`Record.attributes`): no list per element.
    attributes: Vec<Attribute<'input>>,
    root_element: NodeId,
    declaration: Option<Declaration<'input>>,
    /// `(element, attribute index)` of ID-typed attributes, in document order.
    ids: Vec<(NodeId, usize)>,
    /// `(element, attribute index, form)` of attribute values that keep
    /// general entity references (no `NOENT`), in document order; `save`
    /// writes the form, everything else reads the substituted value.
    kept: Vec<(NodeId, usize, String)>,
    dtd: Option<Box<crate::valid::Dtd>>,
    validity: Vec<crate::valid::Diagnostic<NodeId>>,
    errors: Vec<Error>,
    /// `ParseOptions::base`: libxml2's `doc->URL`.
    url: Option<String>,
    /// The flags it was parsed with: libxml2's `doc->parseFlags`.
    flags: u32,
}

impl<'input> Document<'input> {
    /// Parses UTF-8 XML with default options.
    pub fn parse(input: &'input str) -> Result<Self, Error> {
        Self::borrowing(Slice::Text(input), None, ParseOptions::default())
    }

    /// Parses XML bytes, rejecting invalid UTF-8 and unsupported encodings.
    pub fn parse_bytes(input: &'input [u8]) -> Result<Self, Error> {
        Self::with_limits(input, Limits::default())
    }

    /// Parses with custom limits and no flags.
    pub fn with_limits(input: &'input [u8], limits: Limits) -> Result<Self, Error> {
        Self::parse_with(input, ParseOptions::default().with_limits(limits))
    }

    /// Parses with libxml2 parser options; see [`crate::options`].
    /// `XINCLUDE` needs an owned tree and is `UnsupportedOption` here, as is
    /// a forced `encoding` (see [`Document::parse_transcoded`]).
    pub fn parse_with(input: &'input [u8], options: ParseOptions) -> Result<Self, Error> {
        Self::borrowing(Slice::Bytes(input), None, options)
    }

    /// Parses [`Transcoded`](crate::Transcoded) input with libxml2 parser
    /// options, as [`Reader::transcoded`] reads it.
    pub fn parse_transcoded(
        input: &'input crate::Transcoded<'_>,
        options: ParseOptions,
    ) -> Result<Self, Error> {
        Self::borrowing(
            Slice::Bytes(input.as_bytes()),
            input.decoded.as_ref(),
            options,
        )
    }

    fn borrowing(
        source: Slice<'input>,
        decoded: Option<&(crate::encoding::SourceEncoding, Option<Error>)>,
        options: ParseOptions,
    ) -> Result<Self, Error> {
        let flags = options.check(true, crate::options::XINCLUDE)?;
        let url = options.base.clone();
        let input = source.bytes();
        let limits = options.limits;
        let reader = Reader::borrowing(source, decoded, flags, options)?;
        // Predict both stores in one pass. These are fallible allocation
        // hints only, bounded by the same document limits as before.
        let (nodes, attributes) = crate::escape::tree_capacity(input);
        let hint = (
            nodes.min(limits.max_events),
            attributes
                .min(input.len() / MIN_ATTRIBUTE)
                .min(limits.max_total_attributes),
        );
        let document = Self::from_reader(reader, input.len(), hint, flags)?;
        Ok(Self {
            url,
            flags: flags.0,
            ..document
        })
    }

    /// The document URL (`ParseOptions::base`, libxml2's `doc->URL`), against
    /// which [`Node::base_uri`] resolves.
    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    fn from_reader(
        mut reader: Reader<'input>,
        length: usize,
        (hint, attribute_hint): (usize, usize),
        flags: Flags,
    ) -> Result<Self, Error> {
        let mut nodes = Vec::new();
        (nodes.try_reserve(hint + 1))
            .or_else(|_| nodes.try_reserve(1))
            .map_err(|_| Error::new(ErrorKind::Allocation, 0))?;
        let mut document = Self {
            nodes,
            origins: Vec::new(),
            attributes: Vec::new(),
            root_element: NodeId::new(0),
            declaration: None,
            ids: Vec::new(),
            kept: Vec::new(),
            dtd: None,
            validity: Vec::new(),
            errors: Vec::new(),
            url: None,
            flags: 0,
        };
        document.append(
            NodeId::new(0),
            NodeKind::Document,
            SourceOrigin::input(0..length),
        )?;
        let mut parent = NodeId::new(0);
        let end = loop {
            reader.drain_tree(
                #[inline(always)]
                |state, token, start, origin| {
                    let first = document.attributes.len();
                    let token =
                        state.read_tree(token, start, &mut document.attributes, attribute_hint)?;
                    match token {
                        Resolved::Element(name, empty) => {
                            let end = document.attributes.len();
                            state.owned_budget().charge_attributes(end - first, start)?;
                            let end = u32::try_from(end).map_err(|_| {
                                Error::new(
                                    ErrorKind::LimitExceeded(crate::Limit::TotalAttributes),
                                    start,
                                )
                            })?;
                            let id = document.append(parent, NodeKind::Element(name), origin)?;
                            document.nodes[id.index()].attributes = (first as u32, end);
                            if parent == NodeId::new(0) {
                                document.root_element = id;
                            }
                            if !empty {
                                parent = id;
                            }
                        }
                        Resolved::Leaf(value) => {
                            use crate::parser::Leaf;
                            let kind = match value {
                                Leaf::Comment(s) => NodeKind::Comment(Cow::Borrowed(s)),
                                Leaf::Cdata(s) => NodeKind::Cdata(Cow::Borrowed(s)),
                                Leaf::Instruction(target, data) => {
                                    NodeKind::ProcessingInstruction {
                                        target: Cow::Borrowed(target),
                                        data: Cow::Borrowed(data),
                                    }
                                }
                            };
                            document.append(parent, kind, origin)?;
                        }
                        Resolved::End => {
                            document.close(parent, origin);
                            parent = document.parent_of(parent);
                        }
                        Resolved::Text(value) => {
                            document.append_text(parent, value, origin, state.owned_budget())?;
                        }
                    }
                    Ok(())
                },
            )?;
            let event = match reader.read_general() {
                Ok(Some(event)) => event,
                Ok(None) => break Ok(()),
                Err(error) => break Err(error),
            };
            let origin = reader
                .event_origin()
                .ok_or_else(|| Error::new(ErrorKind::InvalidState, reader.position()))?;
            let opens = matches!(event, Event::Start(_));
            match event {
                Event::Declaration(declaration) => document.declaration = Some(declaration),
                Event::Doctype(doctype) => {
                    document.append(parent, NodeKind::Doctype(doctype), origin)?;
                }
                // The parser balances ends, so `parent` is what they close.
                Event::End(_) => {
                    document.close(parent, origin);
                    parent = document.parent_of(parent);
                }
                Event::EntityStart(name) => {
                    parent = document.append(parent, NodeKind::EntityRef(name), origin)?;
                }
                Event::EntityEnd => {
                    document.end_subtree(parent);
                    parent = document.parent_of(parent);
                }
                Event::Start(element) | Event::Empty(element) => {
                    let id = NodeId::new(document.nodes.len());
                    let kept = reader.owned_budget().kept();
                    if !kept.is_empty() {
                        let offset = origin.error_offset();
                        document
                            .kept
                            .try_reserve(kept.len())
                            .map_err(|_| Error::new(ErrorKind::Allocation, offset))?;
                        let kept = kept.drain(..).map(|(index, form)| (id, index, form));
                        document.kept.extend(kept);
                    }
                    reader
                        .owned_budget()
                        .charge_attributes(element.attributes.len(), origin.error_offset())?;
                    let list = document.append_element(parent, element, origin, attribute_hint)?;
                    reader.recycle_list(list);
                    if parent == NodeId::new(0) {
                        document.root_element = id;
                    }
                    if opens {
                        parent = id;
                    }
                }
                Event::Text(value) => {
                    document.append_text(parent, value, origin, reader.owned_budget())?;
                }
                Event::Cdata(value) => {
                    document.append(parent, NodeKind::Cdata(value), origin)?;
                }
                Event::Comment(value) => {
                    document.append(parent, NodeKind::Comment(value), origin)?;
                }
                Event::ProcessingInstruction { target, data } => {
                    document.append(
                        parent,
                        NodeKind::ProcessingInstruction { target, data },
                        origin,
                    )?;
                }
            }
        };
        // Recovery stops at an error no site repairs; the reader closed what
        // was open.
        document.errors = Budget::conclude(reader.budget(), end)?;
        // Recovery keeps a document without an element, as libxml2 does
        // unless the input is empty (otherwise the reader failed already).
        if document.root_element == NodeId::new(0) && length == 0 {
            let missing = Error::new(ErrorKind::MissingRoot, reader.position());
            return Err(document.errors.first().copied().unwrap_or(missing));
        }
        document.end_subtree(NodeId::new(0));
        let dtd = reader.take_dtd().map(Box::new);
        let mut document = Self { dtd, ..document };
        if flags.drops_blanks() {
            let refused = |_| Error::new(ErrorKind::Allocation, reader.position());
            let blanks = crate::xpath::tree::blanks(&document, false).map_err(refused)?;
            document.remove_leaves(&blanks).map_err(refused)?;
        }
        // Without DTD-declared ID attributes or removed nodes, the `xml:id`s
        // noted while building are exactly what a full traversal would find.
        let traverse = flags.drops_blanks() || crate::xpath::tree::declares_ids(document.dtd());
        document.ids = match (flags.records_ids(), traverse) {
            (false, _) => Vec::new(),
            (true, true) => crate::xpath::tree::find_ids(&document, document.dtd())
                .map_err(|_| Error::new(ErrorKind::Allocation, reader.position()))?,
            (true, false) => std::mem::take(&mut document.ids),
        };
        if flags.validates() {
            document.validity = document.validate();
        }
        Ok(document)
    }

    /// Removes leaves (sorted, never the root or an element with children),
    /// keeping preorder storage and relinking the survivors.
    fn remove_leaves(&mut self, leaves: &[NodeId]) -> Result<(), TryReserveError> {
        if leaves.is_empty() {
            return Ok(());
        }
        // `kept[i]`: survivors before slot `i`, which is slot `i`'s new index.
        let mut kept = Vec::new();
        kept.try_reserve_exact(self.nodes.len() + 1)?;
        let mut removed = leaves.iter().peekable();
        let mut count = 0;
        for index in 0..=self.nodes.len() {
            kept.push(count);
            match removed.peek() {
                Some(leaf) if leaf.index() == index => drop(removed.next()),
                _ => count += 1,
            }
        }
        let map = |id: NodeId| NodeId::new(kept[id.index()]);
        let mut slot = 0;
        self.nodes.retain_mut(|record| {
            let keep = kept[slot + 1] != kept[slot];
            slot += 1;
            record.parent = linked(record.parent).and_then(|id| link(kept[id.index()] as u32));
            record.subtree_end = kept[record.subtree_end as usize] as u32;
            (record.last_child, record.next_sibling) = (None, None);
            keep
        });
        for index in 1..self.nodes.len() {
            let parent = linked(self.nodes[index].parent).expect("non-root parent");
            self.link_last(parent, link(index as u32));
        }
        self.origins.retain_mut(|(node, _)| {
            let slot = *node as usize;
            *node = kept[slot] as u32;
            kept[slot + 1] != kept[slot]
        });
        self.root_element = map(self.root_element);
        for (element, _, _) in &mut self.kept {
            *element = map(*element);
        }
        Ok(())
    }

    /// The errors the parse kept, in the order found: namespace errors and
    /// warnings (libxml2's `xmlNsErr`, `ErrorKind::Warning`), which never stop
    /// a parse, and under `RECOVER` every well-formedness error recovered
    /// from. At most 100, as in libxml2; past that the first error clearing a
    /// [`properties`](crate::properties) bit is still kept.
    pub fn errors(&self) -> &[Error] {
        &self.errors
    }

    /// Validity diagnostics found by `DTDVALID`; empty without it.
    pub fn validity(&self) -> &[crate::valid::Diagnostic<NodeId>] {
        &self.validity
    }

    /// libxml2's `doc->properties` bits ([`crate::properties`]).
    pub fn properties(&self) -> u32 {
        let old10 = crate::properties::OLD10 * u32::from(Flags(self.flags).old10());
        crate::properties::parsed(&self.errors, &self.validity, self.dtd()) | old10
    }

    /// The flags the document was parsed with (`ParseOptions::flags`),
    /// libxml2's `doc->parseFlags`.
    pub fn parse_flags(&self) -> u32 {
        self.flags
    }

    /// The declarations of the internal and loaded external subsets.
    pub fn dtd(&self) -> Option<&crate::valid::Dtd> {
        self.dtd.as_deref()
    }

    /// Checks the document against its DTD, as libxml2's `XML_PARSE_DTDVALID`.
    /// Never fails: an empty result means valid; see [`crate::valid`].
    pub fn validate(&self) -> Vec<crate::valid::Diagnostic<NodeId>> {
        crate::valid::validate_document(self, self.dtd())
    }

    /// The element whose `xml:id` or DTD-declared `ID` attribute has this
    /// value; the first in document order wins, as in libxml2's `xmlGetID`.
    pub fn element_by_id(&self, value: &str) -> Option<Node<'_, 'input>> {
        crate::xpath::tree::element_by_id(self, &self.ids, value).and_then(|id| self.node(id))
    }

    /// libxml2's ID table (`doc->ids`, `xmlIDTable`): `(element, attribute
    /// position)` of every `xml:id` and DTD-declared `ID` attribute, sorted
    /// by element. libxml2 keeps only the first element per value; here a
    /// repeated value is listed again, and [`Self::element_by_id`] picks the
    /// first in document order.
    pub fn ids(&self) -> &[(NodeId, usize)] {
        &self.ids
    }

    /// The form of `element`'s attribute `index` with its general entity
    /// references kept, when it has any.
    fn kept(&self, element: NodeId, index: usize) -> Option<&str> {
        let key = (element, index);
        let found = self
            .kept
            .binary_search_by(|(id, at, _)| (*id, *at).cmp(&key));
        found.ok().map(|found| self.kept[found].2.as_str())
    }

    /// Appends an element, moving its attributes into the document's store
    /// (about `hint` in all) and noting its `xml:id`s in document order.
    /// Returns the emptied list for the reader to reuse.
    fn append_element(
        &mut self,
        parent: NodeId,
        element: Element<'input>,
        origin: SourceOrigin,
        hint: usize,
    ) -> Result<Vec<Attribute<'input>>, Error> {
        let offset = origin.error_offset();
        let refused = |_| Error::new(ErrorKind::Allocation, offset);
        let id = NodeId::new(self.nodes.len());
        let Element { name, attributes } = element;
        for (index, attribute) in attributes.iter().enumerate() {
            if attribute.name.qualified() == "xml:id" {
                self.ids.try_reserve(1).map_err(refused)?;
                self.ids.push((id, index));
            }
        }
        let start = self.attributes.len();
        let mut list = match attributes {
            crate::Attributes::Owned(list) => list,
            crate::Attributes::Borrowed(list) => crate::fallible::cloned(list).map_err(refused)?,
        };
        let limit = ErrorKind::LimitExceeded(crate::Limit::TotalAttributes);
        let end = u32::try_from(start + list.len()).map_err(|_| Error::new(limit, offset))?;
        if self.attributes.capacity() == 0 && list.len() >= hint {
            // The first list already holds all: it becomes the store.
            std::mem::swap(&mut self.attributes, &mut list);
        } else if !list.is_empty() {
            if self.attributes.capacity() == 0 {
                // A refused hint is no error: the store grows as it needs.
                let _ = self.attributes.try_reserve_exact(hint);
            }
            self.attributes.try_reserve(list.len()).map_err(refused)?;
            self.attributes.append(&mut list);
        }
        self.append(parent, NodeKind::Element(name), origin)?;
        self.nodes[id.index()].attributes = (start as u32, end);
        Ok(list)
    }

    #[inline(always)]
    fn append(
        &mut self,
        parent: NodeId,
        kind: NodeKind<'input>,
        origin: SourceOrigin,
    ) -> Result<NodeId, Error> {
        let refused = |_| Error::new(ErrorKind::Allocation, origin.error_offset());
        let index = stored(self.nodes.len(), origin)?;
        self.nodes.try_reserve(1).map_err(refused)?;
        let span = match self.span(origin) {
            ELSEWHERE => {
                self.origins.try_reserve(1).map_err(refused)?;
                self.origins.push((index, origin));
                ELSEWHERE
            }
            span => span,
        };
        self.nodes.push(Record {
            kind,
            span,
            // The root is appended first, to itself.
            parent: link(parent.index() as u32).filter(|_| index != 0),
            last_child: None,
            next_sibling: None,
            subtree_end: index + 1,
            attributes: (0, 0),
        });
        if index != 0 {
            self.link_last(parent, link(index));
        }
        Ok(NodeId::new(index as usize))
    }

    /// Makes `child` the last child of `parent`.
    #[inline]
    fn link_last(&mut self, parent: NodeId, child: Link) {
        let last = std::mem::replace(&mut self.nodes[parent.index()].last_child, child);
        if let Some(last) = linked(last) {
            self.nodes[last.index()].next_sibling = child;
        }
    }

    /// How a record stores `origin`. An input past 32 bits has every origin,
    /// the root's first, in `origins`.
    #[inline]
    fn span(&self, origin: SourceOrigin) -> (u32, u32) {
        let wide = self
            .nodes
            .first()
            .is_some_and(|root| root.span == ELSEWHERE);
        match origin.input_range() {
            Some(range) if !wide && range.end <= u32::MAX as usize => {
                (range.start as u32, range.end as u32)
            }
            _ => ELSEWHERE,
        }
    }

    fn origin(&self, node: NodeId) -> SourceOrigin {
        match self.nodes[node.index()].span {
            ELSEWHERE => self.origins[self.elsewhere(node)].1,
            (start, end) => SourceOrigin::input(start as usize..end as usize),
        }
    }

    /// The entry of `origins` for a node whose span is [`ELSEWHERE`].
    fn elsewhere(&self, node: NodeId) -> usize {
        let found = (self.origins).binary_search_by_key(&node.index(), |(node, _)| *node as usize);
        found.expect("an origin per node without a span")
    }

    /// The links already in the tree are the builder's open-element stack.
    #[inline]
    fn parent_of(&self, id: NodeId) -> NodeId {
        linked(self.nodes[id.index()].parent).expect("balanced element or entity")
    }

    fn end_subtree(&mut self, node: NodeId) {
        self.nodes[node.index()].subtree_end = self.nodes.len() as u32;
    }

    /// Ends the element `node` at its end tag's `origin`.
    #[inline]
    fn close(&mut self, node: NodeId, origin: SourceOrigin) {
        self.end_subtree(node);
        match (self.nodes[node.index()].span, self.span(origin)) {
            (ELSEWHERE, _) => {
                let entry = self.elsewhere(node);
                self.origins[entry].1 = self.origins[entry].1.close_element(origin);
            }
            // As `close_element`: the element keeps an unlike origin.
            (_, ELSEWHERE) => {}
            ((start, end), (_, closing)) => {
                self.nodes[node.index()].span = (start, end.max(closing));
            }
        }
    }

    #[inline]
    fn append_text(
        &mut self,
        parent: NodeId,
        value: Cow<'input, str>,
        origin: SourceOrigin,
        budget: &mut crate::parser::Budget,
    ) -> Result<Option<NodeId>, Error> {
        let last = linked(self.nodes[parent.index()].last_child)
            .filter(|last| matches!(self.nodes[last.index()].kind, NodeKind::Text(_)));
        if value.is_empty() {
            return Ok(last);
        }
        let Some(last) = last else {
            return self.append(parent, NodeKind::Text(value), origin).map(Some);
        };
        let offset = origin.error_offset();
        let joined = self.origin(last).join_text(origin);
        let span = self.span(joined);
        // Text is a leaf, so it is the last node, and its entry the last.
        let entry = matches!(self.nodes[last.index()].span, ELSEWHERE);
        if span == ELSEWHERE && !entry {
            self.origins
                .try_reserve(1)
                .map_err(|_| Error::new(ErrorKind::Allocation, offset))?;
        }
        if let NodeKind::Text(previous) = &mut self.nodes[last.index()].kind {
            append_text_value(previous, &value, offset, budget)?;
        }
        if span == ELSEWHERE {
            if entry {
                self.origins.pop();
            }
            self.origins.push((last.index() as u32, joined));
        }
        self.nodes[last.index()].span = span;
        Ok(Some(last))
    }

    /// The synthetic document root, parent of the document element and of
    /// the comments and PIs around it.
    pub fn root(&self) -> Node<'_, 'input> {
        Node {
            document: self,
            id: NodeId::new(0),
        }
    }

    /// The document element, or the synthetic root for a `RECOVER` parse
    /// that found none ([`Self::document_element`] tells them apart).
    pub fn root_element(&self) -> Node<'_, 'input> {
        Node {
            document: self,
            id: self.root_element,
        }
    }

    /// The document element, or `None` for a `RECOVER` parse that recovered
    /// none (libxml2's `xmlDocGetRootElement`, DOM's `documentElement`).
    pub fn document_element(&self) -> Option<Node<'_, 'input>> {
        (self.root_element != NodeId::new(0)).then(|| self.root_element())
    }

    /// The node `id` names, or `None` when out of range. An ID from another
    /// document may name an unrelated node.
    pub fn node(&self, id: NodeId) -> Option<Node<'_, 'input>> {
        self.nodes
            .get(id.index())
            .map(|_| Node { document: self, id })
    }

    /// Visits all nodes in document order, including the synthetic root.
    pub fn nodes(&self) -> impl ExactSizeIterator<Item = Node<'_, 'input>> + '_ {
        self.root().descendants()
    }

    /// The XML declaration.
    pub fn declaration(&self) -> Option<&Declaration<'input>> {
        self.declaration.as_ref()
    }

    /// The document type declaration.
    pub fn doctype(&self) -> Option<&Doctype<'input>> {
        self.root().children().find_map(|node| match node.kind() {
            NodeKind::Doctype(doctype) => Some(doctype),
            _ => None,
        })
    }
}

/// `index` as records store it.
fn stored(index: usize, origin: SourceOrigin) -> Result<u32, Error> {
    match u32::try_from(index) {
        Ok(index) if index < u32::MAX => Ok(index),
        _ => Err(Error::new(
            ErrorKind::LimitExceeded(crate::Limit::Events),
            origin.error_offset(),
        )),
    }
}

fn append_text_value<'input>(
    previous: &mut Cow<'input, str>,
    incoming: &str,
    offset: usize,
    budget: &mut crate::parser::Budget,
) -> Result<(), Error> {
    let needed = previous.len() + incoming.len();
    match previous {
        Cow::Borrowed(prefix) => {
            let mut joined = String::new();
            reserve_text(&mut joined, needed, offset, budget)?;
            joined.push_str(prefix);
            joined.push_str(incoming);
            *previous = Cow::Owned(joined);
        }
        Cow::Owned(value) => {
            reserve_text(value, needed, offset, budget)?;
            value.push_str(incoming);
        }
    }
    Ok(())
}

fn reserve_text(
    value: &mut String,
    needed: usize,
    offset: usize,
    budget: &mut crate::parser::Budget,
) -> Result<(), Error> {
    if needed <= value.capacity() {
        return Ok(());
    }
    let target = value
        .capacity()
        .saturating_mul(2)
        .max(needed)
        .min(budget.remaining_owned());
    if target < needed {
        return Err(Error::new(
            ErrorKind::LimitExceeded(crate::Limit::OwnedBytes),
            offset,
        ));
    }
    budget.charge_owned(target, offset)?;
    value
        .try_reserve_exact(target - value.len())
        .map_err(|_| Error::new(ErrorKind::Allocation, offset))
}

/// A read-only node view whose lifetime is bounded by its document.
#[derive(Clone, Copy, Debug)]
pub struct Node<'document, 'input> {
    document: &'document Document<'input>,
    id: NodeId,
}

impl<'document, 'input> Node<'document, 'input> {
    pub(crate) fn document(self) -> &'document Document<'input> {
        self.document
    }

    #[inline]
    fn record(self) -> &'document Record<'input> {
        &self.document.nodes[self.id.index()]
    }

    #[inline]
    fn at(self, id: NodeId) -> Self {
        Self {
            document: self.document,
            id,
        }
    }

    /// The node's ID in its document.
    #[inline]
    pub fn id(self) -> NodeId {
        self.id
    }

    /// The node's content.
    #[inline]
    pub fn kind(self) -> &'document NodeKind<'input> {
        &self.record().kind
    }

    /// An element's name; `None` for other kinds.
    #[inline]
    pub fn name(self) -> Option<&'document Name<'input>> {
        match self.kind() {
            NodeKind::Element(name) => Some(name),
            _ => None,
        }
    }

    /// A Text, CDATA, comment or PI payload; `None` for other kinds. See
    /// [`content`](Self::content) for an element's text.
    #[inline]
    pub fn text(self) -> Option<&'document str> {
        match self.kind() {
            NodeKind::Text(value) | NodeKind::Cdata(value) | NodeKind::Comment(value) => {
                Some(value)
            }
            NodeKind::ProcessingInstruction { data, .. } => Some(data),
            NodeKind::Document
            | NodeKind::Doctype(_)
            | NodeKind::Element(_)
            | NodeKind::EntityRef(_) => None,
        }
    }

    /// The entity an entity-reference node names, or `None` for other kinds.
    pub fn entity_name(self) -> Option<&'document str> {
        match self.kind() {
            NodeKind::EntityRef(name) => Some(name),
            _ => None,
        }
    }

    /// The node's string value as borrowed chunks, without allocating.
    ///
    /// Containers yield descendant Text/CDATA in document order; leaves yield
    /// their own payload once, even when empty.
    ///
    /// ```
    /// let document = yaxml::Document::parse("<r>a<c>b</c><!--skip--><![CDATA[c]]></r>")?;
    /// assert_eq!(document.root_element().text_chunks().collect::<String>(), "abc");
    /// # Ok::<(), yaxml::Error>(())
    /// ```
    pub fn text_chunks(self) -> impl Iterator<Item = &'document str> + 'document {
        let descendants = self
            .descendants()
            .skip(1)
            .filter_map(|node| match node.kind() {
                NodeKind::Text(value) | NodeKind::Cdata(value) => Some(value.as_ref()),
                _ => None,
            });
        self.text().into_iter().chain(descendants)
    }

    /// An element as a start-tag [`Element`] borrowing its name and
    /// attributes, as a [`Writer`](crate::Writer) event takes it; `None` for
    /// other kinds. Nothing is copied.
    ///
    /// ```
    /// use yaxml::{Document, Event};
    /// let document = Document::parse("<r a='1' b='2'/>")?;
    /// let root = document.root_element();
    /// let element = root.element().unwrap();
    /// assert_eq!(element.name.qualified(), "r");
    /// assert_eq!(element.attributes.len(), 2);
    /// let _event = Event::Empty(element);
    /// # Ok::<(), yaxml::Error>(())
    /// ```
    pub fn element(self) -> Option<Element<'document>> {
        let name = self.name()?.as_borrowed();
        let attributes = crate::Attributes::Borrowed(self.attributes());
        Some(Element { name, attributes })
    }

    /// An element's attributes in source order, namespace declarations included.
    #[inline]
    pub fn attributes(self) -> &'document [Attribute<'input>] {
        let (start, end) = self.record().attributes;
        &self.document.attributes[start as usize..end as usize]
    }

    /// The attribute at `position` with its general entity references kept
    /// (`&name;`, a literal `&` as `&#38;`), as libxml2 keeps it without
    /// `NOENT` and [`save`](crate::save) writes it; `None` when it has none.
    /// [`attributes`](Self::attributes) holds the substituted value.
    ///
    /// ```
    /// use yaxml::{Document, ParseOptions, options::NOENT};
    /// let xml = b"<!DOCTYPE r [<!ENTITY e 'x'>]><r a='1&e;&amp;' b='2'/>";
    /// let document = Document::parse_with(xml, ParseOptions::default())?;
    /// let root = document.root_element();
    /// assert_eq!(root.attributes()[0].value, "1x&");
    /// assert_eq!(root.unexpanded_attribute(0), Some("1&e;&#38;"));
    /// assert_eq!(root.unexpanded_attribute(1), None);
    /// let substituted = Document::parse_with(xml, ParseOptions::new(NOENT))?;
    /// assert_eq!(substituted.root_element().unexpanded_attribute(0), None);
    /// # Ok::<(), yaxml::Error>(())
    /// ```
    pub fn unexpanded_attribute(self, position: usize) -> Option<&'document str> {
        self.document.kept(self.id, position)
    }

    /// The node's input span, delimiters and an element's end tag included;
    /// `None` for content produced by entity expansion.
    pub fn range(self) -> Option<Range<usize>> {
        self.origin().input_range()
    }

    /// Where the node came from in the input.
    pub fn origin(self) -> SourceOrigin {
        self.document.origin(self.id)
    }

    /// The parent; `None` only for the synthetic root.
    #[inline]
    pub fn parent(self) -> Option<Self> {
        linked(self.record().parent).map(|id| self.at(id))
    }

    /// The first child.
    #[inline]
    pub fn first_child(self) -> Option<Self> {
        // Preorder: a first child follows its parent.
        let first = self.id.index() + 1;
        (first < self.record().subtree_end as usize).then(|| self.at(NodeId::new(first)))
    }

    /// The last child.
    #[inline]
    pub fn last_child(self) -> Option<Self> {
        linked(self.record().last_child).map(|id| self.at(id))
    }

    /// The next sibling.
    #[inline]
    pub fn next_sibling(self) -> Option<Self> {
        linked(self.record().next_sibling).map(|id| self.at(id))
    }

    /// The previous sibling.
    pub fn previous_sibling(self) -> Option<Self> {
        let parent = linked(self.record().parent)?;
        let mut id = NodeId::new(self.id.index() - 1);
        while id != parent {
            let up = linked(self.document.nodes[id.index()].parent)?;
            if up == parent {
                return Some(self.at(id));
            }
            id = up;
        }
        None
    }

    /// The children in document order.
    pub fn children(self) -> impl Iterator<Item = Self> + 'document {
        std::iter::successors(self.first_child(), |node| node.next_sibling())
    }

    /// This node and its descendants in document order.
    pub fn descendants(self) -> impl ExactSizeIterator<Item = Self> + 'document {
        (self.id.index()..self.record().subtree_end as usize).map(move |index| Self {
            document: self.document,
            id: NodeId::new(index),
        })
    }

    /// `xmlGetProp`: the value of the first attribute whose name (local name
    /// when namespaced) is `name`, in any namespace, else the DTD's default
    /// for it; namespace declarations are not attributes.
    pub fn attribute(self, name: &str) -> Option<&'document str> {
        tree::property(self.document, self.id, name, None)
    }

    /// `xmlGetNsProp`: the attribute `local` in `namespace` (`None`: no
    /// namespace), else the DTD's default for it.
    pub fn attribute_ns(self, local: &str, namespace: Option<&str>) -> Option<&'document str> {
        tree::property(self.document, self.id, local, Some(namespace))
    }

    /// `xmlNodeGetContent`: the payload of a leaf, or the concatenated
    /// Text/CDATA of a document, element or entity reference; `None` for the
    /// DOCTYPE. [`text_chunks`](Self::text_chunks) visits it without allocating.
    pub fn content(self) -> Option<String> {
        let doctype = matches!(self.kind(), NodeKind::Doctype(_));
        (!doctype).then(|| self.text_chunks().collect())
    }

    /// `xmlNodeListGetString`, as [`OwnedNode::list_string`](crate::OwnedNode::list_string).
    pub fn list_string(self, substitute: bool) -> String {
        let ascii = self
            .document
            .declaration()
            .is_none_or(|declaration| declaration.encoding.is_none());
        tree::list_string(
            self.document,
            self.id,
            (!substitute).then_some((false, ascii)),
        )
    }

    /// `xmlGetNodePath`: a location path such as `/r/p:a[2]/text()`; `None`
    /// for the DOCTYPE, entity references and their content.
    pub fn path(self) -> Option<String> {
        tree::path(self.document, self.id)
    }

    /// `xmlNodeGetBase`: `xml:base` values from this node outwards resolved
    /// against each other and the document [`url`](Document::url).
    pub fn base_uri(self) -> Option<String> {
        tree::base(self.document, self.id, self.document.url())
    }

    /// `xmlNodeGetLang`: the nearest `xml:lang`.
    pub fn lang(self) -> Option<&'document str> {
        tree::lang(self.document, self.id)
    }

    /// `xmlNodeGetSpacePreserve`: the nearest `xml:space` of an element,
    /// true for `preserve`, false for `default`; other values are skipped.
    pub fn space_preserve(self) -> Option<bool> {
        tree::space_preserve(self.document, self.id)
    }

    /// `xmlSearchNs`: the URI `prefix` (`None`: the default namespace) is
    /// bound to here; `Some("")` under `xmlns=""`. `xml` is always bound.
    pub fn search_ns(self, prefix: Option<&str>) -> Option<&'document str> {
        tree::search_ns(self.document, self.id, prefix)
    }

    /// `xmlSearchNsByHref`: the innermost in-scope binding of `uri`.
    pub fn search_ns_by_href(self, uri: &str) -> Option<NamespaceBinding<'document>> {
        tree::search_ns_by_href(self.document, self.id, uri)
    }

    /// `xmlGetNsList`: every in-scope declaration, innermost first.
    pub fn namespaces(self) -> Vec<NamespaceBinding<'document>> {
        tree::ns_list(self.document, self.id)
    }
}

#[cfg(test)]
#[path = "../tests/internal/dom_text_join_author.rs"]
mod text_join_author_tests;

#[cfg(test)]
#[path = "../tests/internal/dom_text_join_spec.rs"]
mod text_join_spec_tests;
