# Design direction

This document covers the common parser, the two tree owners and their
compatibility constraints. The [performance plan](../detailed_design_and_plan.md)
records how we test changes to these boundaries. The feature inventory
tracks the remaining gaps against libxml2.

## Constraints and compatibility

The library forbids unsafe code and uses Rust's standard library plus `memchr`.
No feature may quietly introduce another library dependency. `memchr` and the
standard library can contain their own unsafe implementation; the enforceable
crate guarantee is `#![forbid(unsafe_code)]`. Reimplementing their internals would
not improve that boundary.

Compatibility has three separate deliverables:

1. **Behavior:** accepted documents, normalized values, namespaces, tree shape,
   errors, serialization, and requested processing features.
2. **Migration APIs:** Rust entry points and later language adapters that let
   callers perform their existing operations with explicit ownership.
3. **C source/ABI compatibility:** symbol names, exposed struct layouts, pointer
   identity, callbacks, ownership, and allocator hooks expected by existing C
   callers.

The first two fit this core. Full C ABI compatibility with libxml2's mutable,
public pointer graph is a separate problem. Its public [tree API](https://gnome.pages.gitlab.gnome.org/libxml2/html/tree_8h.html)
exposes nodes, attributes, namespaces, and document ownership. An index arena
cannot impersonate that layout. Receiving and dereferencing arbitrary C pointers
also requires an unsafe boundary. We should report this incompatibility before
claiming a binary drop-in replacement. No unsafe binding adapter is authorized
by this design; keep the pure Rust core usable independently.

Use XML specifications as the strict-mode authority. Use a versioned libxml2
build as the behavioral reference for compatibility options, tree conventions,
and recovery. A mismatch is a triage result, not permission to imitate an oracle
bug. Record differences with the input, options, reference revision, and reason.

## Lessons from the references

These are design choices informed by the references, not claims that their
complete behavior has been reproduced.

| Reference | Structure worth adopting | Tradeoff to address |
| --- | --- | --- |
| [libxml2 parser API](https://gnome.pages.gitlab.gnome.org/libxml2/html/parser_8h.html) | Parser contexts, DOM/SAX/pull/push entry points, explicit resource loaders, amplification limits. | Legacy globals and permissive compatibility options complicate isolation. Keep policy and diagnostics per operation; require explicit access to external resources. |
| [quick-xml 0.42 reader](https://docs.rs/quick-xml/0.42.0/quick_xml/reader/struct.Reader.html) | Events borrowed from slices, caller-reused buffers for I/O, ownership conversion when callers retain data. | A low-level event stream is not automatically a validating, namespace-aware XML processor. Compare equivalent processing work in benchmarks. |
| [quick-xml 0.42 configuration source](https://docs.rs/quick-xml/0.42.0/src/quick_xml/reader/mod.rs.html) | Explicit parser state and configurable behavior. | Comment checking defaults off; per-event text trimming has mixed-content caveats. Our strict mode validates comments and preserves significant whitespace. Avoid option combinations that silently weaken its contract. |
| [roxmltree 0.20 source](https://github.com/RazrFalcon/roxmltree/blob/v0.20.0/src/lib.rs) | Compact index-based tree links, borrowed input text, allocation only when normalization requires it, iterator-based navigation. | Read-only storage simplifies lifetimes and traversal. Mutation, owned input, and stable foreign handles need deliberate later designs rather than promises of zero cost. |
| [xmloxide 0.5 module map](https://docs.rs/xmloxide/0.5.0/xmloxide/) | Separate parsing, tree, reader, SAX, query, validation, serialization, encoding, and inclusion modules; document-scoped node IDs. | Broad feature coverage expands the verification surface. Deliver independently tested subsystems and preserve common parser semantics across entry points. |
| [xmloxide FFI](https://docs.rs/xmloxide/0.5.0/xmloxide/ffi/index.html) | Explicit document/string ownership and a separate foreign interface. | Its raw-pointer interface is explicitly unsafe and uses a different symbol prefix. A pure Rust replacement and a libxml2 ABI replacement are distinct claims. |

The historical roxmltree benchmark table explicitly cautions that different
feature sets limit comparisons. Treat published results as hypotheses for our
own workload matrix, not as evidence of yaxml performance. Its [README](https://github.com/RazrFalcon/roxmltree/tree/v0.20.0)
also explains the read-only choice and input-borrowing strategy.

## One parser with several consumers

The parser uses a small state machine and two internal destinations.

```text
bytes -> decoder -> scan one token -> ParserState
                                         |
                               +---------+----------+
                               |                    |
                            Events                 Tree
                       pull / push / SAX     borrowed / owned
```

The scanner finds delimiters with safe slice operations and `memchr`.
The parser and validators share the ASCII name table and Unicode rules
in `name.rs`. A Name requires a valid first character, an NCName also
excludes colons, and an Nmtoken can start with any name character.

The parser owns document phase, element stack, namespace scope, and limits.
Parsing is iterative; input depth must not become Rust call-stack depth. Every
step either consumes input, emits an event, requests more input, or returns an
error. Errors terminate strict parsing; repeated calls must have a documented
terminal result. EOF validates the final state rather than merely exhausting
bytes.

The public event stream remains the reference for both tree builders. For
complete contiguous tokens, `ParserState::resolve_plain` applies the same
transition for all three consumers. Rust specializes it at compile time.
`Events` produces a public event with its own attributes. `Tree` supplies
the builder's attribute storage and needs only a marker for a matched
close. Closing still runs namespace accounting when a URI copy could
consume budget. Each token is consumed immediately, so the intermediate
representation takes constant space regardless of document length.

`Reader` over a complete byte slice emits borrowed events while retaining the
supplied input. Both DOMs preserve the UTF-8 guarantee of a caller's `&str`
through encoding detection. Byte input still requires validation, and every
input goes through the XML character and declaration checks. The borrowed
DOM estimates capacity only after the reader accepts the input. The slice
reader and DTD content scanner share markup classification, delimiter
search and token ceilings. Malformed declarations have different recovery
positions. The slice reader resumes after `<!`, while the DTD scanner
consumes through the first mismatching byte.

`PushParser` implements incremental `feed`/`finish`. Its bounded scanner
retains a raw token until its delimiter arrives,
including text until the next `<` or final EOF, so event boundaries and token
limits are independent of chunking. The lexer carries quote/delimiter state
instead of rescanning an accumulated prefix. Safe `memchr` searches copy ordinary
byte runs in bulk. Push callbacks can borrow complete tokens from a validated
UTF-8 chunk. A four-byte preamble handles split encoding signatures.

In strict mode, the slice reader and push callbacks first try to recognize
one complete token in place (`src/parser/plain.rs`). An unprefixed `<e>` or
`<e/>` needs just the name and an empty-element flag.
For Fifth Edition start tags, a non-ASCII initial byte can use the existing
Unicode name scanner. Its slice ends on a scalar boundary inside the current
token budget. Incomplete tags, including limits inside a scalar, fall back
without publishing any state. OLD10 uses the general rules for these names.
The scanner checks an end tag against the open name. It checks short text
byte by byte and continues longer runs with block searches. For a known
text extent a single search for `]`, `&` or CR can rule out both a forbidden
terminator and normalization. A hit leaves only the suffix to check.
A forbidden `]]>` goes to the general grammar for its diagnostic.

Both start-tag scanners use `ValueEnd`. A literal value carries its closing
quote. The first reference or control byte switches the search to the
closing quote or a forbidden `<`. The general scanner must still find a
closing quote before reporting that `<`, since an incomplete value takes
precedence. DTD declarations and character repair retain their own rules.

For a complete tag, an empty union of the qualification and normalization
masks proves that all fields are ordinary. Otherwise the resolver visits
each marked field according to its own mask. A marked name with no colon
must be the default namespace declaration. A colon alone does not prove
the field is a declaration. Resolve the tag after installing its bindings.

`ValueKind` distinguishes literal bodies, character data and attributes.
Only the last two expand references. Physical line endings are separate
from replacement text, where a CR and LF can be two distinct characters.
Long unchanged runs use the same block search as serialization. Adjacent
references stay in the reference loop. A repaired value uses one cursor
over invalid source spans to build the string and a clone to translate
later errors back to input offsets. Neither needs a table of repairs.

The normalizer recognizes the five predefined entity names together with
their semicolons. For other references it remembers the next semicolon's
offset or the end of the run. Recovery may consume only part of a malformed
reference, so multiple ampersands can share this search result. Each new
delimiter search starts beyond the preceding result. This keeps delimiter
search work linear and preserves the distinction between an unknown name
and a missing semicolon.

Delimited markup has a 256-byte lookahead. Within element content,
comments, CDATA and processing instructions
can borrow their bodies directly when their first possible terminator is
unambiguous and the payload needs no normalization. Reserved PI targets,
declarations and catalog instructions still use the full parser.
The scanner has no side effects.
On a miss, the general grammar starts at the original byte. This includes
split tokens, long delimited markup and input requiring recovery. Both scanners check
`xml:lang` and `xml:space` on the normalized value. The general grammar
handles `xml:id` so it can defer warnings until after namespace checks
and attribute defaults. The contiguous scanner records ten triples of
16-bit offsets, one each for the name, equals sign and closing quote.
Two 16-bit masks identify fields needing namespace work or normalization.
A compile-time assertion ensures every slot has a bit.

The scanner returns the final `PlainToken` directly. The element name
and optional prefix split suffice for an immediate `>` or `/>`, including
on a prefixed element. Resolving a bare name still checks for an unbound
prefix before entering its scope. Reader and both tree builders borrow
the matched token in place. Moving the value out of the match and
borrowing it for the append can copy the entire inline field table.

At a possible eleventh field, `Window::Slice` searches only the remaining
bytes for the closing delimiter. `Window::Counted` has the whole UTF-8
token and a nonzero hint from the tokenizer. It can skip that search
when the offsets cover the whole token. `Window::Dtd` leaves the suffix
to the general grammar. `Fields::Complete` holds an
exact field count. `Fields::Continue` means the table is full and carries
a bounded reservation hint. Even a suffix with no quotes can be invalid.
An incomplete window, a token beyond 65,535 bytes or a wide tag under
DTD control still takes the general path from the beginning.

Once the whole token is available, the destination accepts the prefix.
`StartTag` records where this element's attributes and namespace bindings
began. The general `TagScanner` resumes immediately after the last cached
quote, before the separator. It applies the usual limits, normalization,
declaration handling and syntax diagnostics. Only after the last field
can `resolve_tag` bind a prefix to a later declaration, check expanded
names, report a deferred `xml:id` warning and enter the element. No
callback or tree node sees the partial tag. The owned tree recycles
scratch for continuations because the suffix may have normalized values.

The attribute scanner tests 16 bytes at a time. Each matching byte sets
one bit in its own lane. Reading the lanes in little-endian order makes the
first set bit identify the earliest quote, reference, control or literal
`<` on either host byte order. A short tail uses scalar comparisons.

The general tokenizer also needs the tag boundary and a count of quoted
values for reservation. It checks the first `>` in the bounded window.
With at most one quote kind before it, even parity proves that the
delimiter is outside a value. Half the count gives the number of values.
Mixed quotes or odd parity require scanning from the original byte with
the matching quote as the terminator. The field parser checks syntax.

Push fallback and buffered adoption share the same complete-token scan.
When text has already consumed the opening `<`, the whole window is the
markup suffix. Otherwise stripping the prefix proves the delimiter is
present. The difference in slice lengths counts only bytes taken from
this window. The DTD specialization stops text at an earlier `&` so the
reference coordinator retains control.

Push checks the 32-byte minimum before calling the complete-token loop.
The tokenizer already handles shorter remainders. For comments, CDATA and
processing instructions it searches for each `>` and examines at most
two preceding bytes. Only a prefix made entirely of marker bytes can
extend the run from the preceding chunk. Any earlier `>` breaks that run.

The streaming tokenizer keeps a saturating byte count of *closed* quote
pairs. Adopting a complete input token preserves the count from the
delimiter search. Across chunks, closing the active quote increments it
once. Releasing the token clears the count, including before replaying
lookahead. Strict UTF-8 start tags pass the count through the same
128-field reservation cap as the slice reader. Recovery and decoded
tokens keep their existing handling.

Once recognized, a token goes through the shared namespace, normalization,
duplicate, stack and budget operations. There is no speculative publication
or retry after those operations begin. Push tracks the end and kind of the
current token while the decoder and tokenizer are idle. Leaving that window
commits both cursors once, including the lookahead `<` for text. This also
happens on an error, callback cancellation or unwinding.
For short lists a 64-bit filter combines the local name's byte length
and last byte. A hit requires a full comparison, including namespace
identity for expanded names. The same filter handles up to ten ordinary
literal fields on the contiguous path.
For 9 through 64 fields, unprefixed names other than `xmlns` that all
map to different bits are already distinct and need no URI lookup.
Otherwise 9 through 128 fields use a bounded table. Larger lists sort
the resolved names. Both record whether
the successfully resolved prefix contains a duplicate. Recoverable
namespace errors stay in resolution order. A duplicate takes precedence
over a later fatal error such as failure to copy a URI.

The prefix lookup returns an optional pair of URI and namespace ID. An
alias shares its ID with the original declaration, while the binding
selected by the prefix determines the URI copy charge. The element and
attribute callers decide separately how to handle a missing prefix,
the default namespace and reserved names.

The two DOM builders can drain consecutive complete tokens without
materializing public events. Each builder tracks one current parent and
follows the node's parent link on close, including entity boundaries.
The borrowing builder places attributes directly in the document's array.
The owning builder reuses one scratch list and copies strings to the pool
in the same order as event delivery. After copying a normalized value it
can return the empty buffer to the parser. The parser keeps at most 32
buffers of at most 256 bytes each. Reusing a buffer still charges the
full raw value. The borrowed tree can retain those strings or extend them
on a text join, so it never returns them. A comment, CDATA section or processing
instruction goes directly into the pool from its scanned fields. Both resume the reader at the first
unhandled byte.

After a DOCTYPE, the same scanner and semantic transition serve slice
events, push windows and both tree builders. Only strict physical input
with no pending expansion or replay is eligible. Attribute declarations
send start tags back to the controller and disable direct tree building.
For short physical text followed by a complete ASCII entity name and
semicolon, the plain scanner can publish the preceding text. The controller
still handles the reference itself. Numeric and predefined references
stay within their text token. Ambiguous, incomplete and malformed references
go through the full scanner before the text is published.
In complete tags without attribute declarations,
an ampersand outside quotes is a name or syntax error. Only a reference
inside a value triggers DTD normalization, preserving which error is
reported first under a tight ownership limit.
Each direct token costs two units of DTD work per byte. The same tree loop
runs before and after a DOCTYPE. It bounds the run by the remaining work
and charges the consumed prefix once, including any token whose append
failed. An unaffordable token remains untouched so the general scanner
reports the original error and offset. When push encounters a reference,
it advances the replacement frames directly using the buffered reader's
expansion and lending routines. Entity markers are delivered in order
before the next replacement step.

Each live entity frame owns its replacement byte offset and the number of
completed pieces. Entering a nested entity advances both positions on
the parent. A skipped reference advances the same positions as a token.
Popping a frame retires both cursors together. Catalog lookup returns
the entity ID and only consumers of the replacement borrow its text.

On stable input, replay of a recorded expansion consumes its last event
and retires the cursor in the same step. Empty templates incur the full
recorded cost without creating a cursor. For DTD attribute literals with
no reference or CR, normalization can walk the characters directly.
Both that walk and the entity stack use the same emitter to charge work,
enforce storage limits and collapse whitespace. Literal tabs and newlines
become spaces before emission. A character reference to a tab or newline
keeps its value.

Both frontends use `ParserState` for names, declarations, normalization, document
phase, namespaces, and budgets. Two zero-sized types implement `Retain`.
`BorrowInput` keeps a slice when the token lives as long as the input.
`CopyInput` charges and copies fields from shorter-lived tokens. Open names
borrow a slice or store the start of their copy in a shared string. Only the
top frame reads its name, so the end of that string is also the end of the
current copy. Popping a copied frame truncates the string.

Validate a root namespace URI without creating a cache. Inside the root,
successive siblings can reuse the scheme check for the last short URI.
This cache never determines which binding a prefix selects.

The first live declaration of an ordinary namespace URI supplies its
stack slot as the namespace ID. All later aliases unwind before the parser
can reuse that slot. The seventeenth binding creates both lookup tables in
one `NamespaceIndex`. Returning to eight bindings or resetting the parser
discards both. Matched tree end tags can simply pop the frame until the
first owned binding URI. From then on the parser resolves closing names
to preserve URI copy charges, even when the builder discards the name.
Slice events never borrow owned parser state. Streaming events lend retained namespace URIs
for the delivery borrow instead of copying one per name, so a closed scope is
removed when the next token starts. The current default binding has a
dedicated slot. Each declaration saves the shadowed slot for unwinding,
including when an empty URI clears the default. An open element also
retains the validated prefix length for the matching close.

Push callbacks borrow events for their call and receive raw source ranges. A
callback break is terminal cancellation. `read_from` is a thin buffered `Read`
driver with explicit I/O failures. `BufferedReader` provides lending pull events
over bounded `BufRead` input using the same incremental engine. After UTF-8
detection it can forward the caller's window to the tokenizer directly.
In DTD content the tokenizer can copy a complete markup token or a text
run ending at `<` in one step. An earlier `&` in text stops this shortcut.
One buffered loop handles source reads, interruptions and input quotas
across the DOCTYPE handoff. Each phase drains its saved input before the
next read. The reader consumes exactly the accepted prefix on success and
error. Push and buffered readers share validation and publication of a
parked token. Both keep external I/O failures terminal.
The buffered reader's status records whether an event still needs to be
released. Only an active reader has one. Initial, closing, failed and
finished states cannot also carry a pending acknowledgment. Before a
source callback, the reader marks itself poisoned so an unwind cannot
resume an uncertain transition.

Async runtimes remain caller concerns. Split-point tests cover
UTF-8 sequences, CRLF, references, quotes, comments, and CDATA terminators.

Whole-input slice validation and incremental token validation can choose different
first errors when several defects occur. Streaming can deliver a valid prefix
before a later failure. Grammar acceptance and logical event/spans agree for
successful documents; resource comparisons account for streaming's additional
retained string copies. No frontend silently buffers the entire stream to imitate
the slice constructor's error precedence.

### Consuming a buffered event

The buffered reader stays poisoned from release through publication.
It marks an event active only after lending succeeds. Push delivery guards
the entire drive instead. The DTD session needs no second failure guard
for each individual prepare, lend and release.

In strict UTF-8 content a complete text token with no forbidden terminator
can use the slice parser's text path. In particular, if the only change is
a leading CRLF, the normalized value can borrow the suffix starting at LF.
The span and budget still cover the raw token. Recovery, transcoding and
entity replacement keep their own offset and line-ending rules.

Public pull calls hand the attribute list to the caller. Internal
TextReader and streaming XSD consumers finish with an event in one call.
`BufferedReader::with_event` lends the event to a closure whose return
type is independent of that borrow. It can return an owned value, a count
or a diagnostic. It cannot return a reference into the event. On return
the reader consumes the event and offers its list to the active parser,
including a DTD content controller. SAX and owned construction also
consume their slice events when returning lists.

TextReader keeps the current node and lookahead at the front of one
deque. Only the first `live` nodes count toward the buffered byte limit.
Up to four slots at the back retain storage. Consuming the only live
node leaves its slot in place for the next read. Dropping blank text
swaps its successor into the gap. A new node becomes live only after
loading succeeds. Until the new front and its scope are ready, a read
leaves the cursor in the error state, even if the source unwinds.

`Cursor::Child` carries both the attribute and its child index. A failed
move to the next child leaves both intact. Moving to the next node
clears both. Public attributes and subtree serialization continue to
follow libxml2 order.

The XSD validator has a second list for attributes under assessment.
Both new caches accept at most 128 slots by capacity. Clearing the vector
drops every value before `fallible::emptied` changes the element lifetime.
A compile-time check requires matching size and alignment. In-place
collection is a measured optimization of this toolchain. Correctness
does not depend on the allocator reusing the address.

An XSD frame starts with `Run::Initial`. The first element child starts
the graph or the `xs:all` bit vector. Closing a frame borrows its run.
For an untouched frame, graph state zero already records whether the
content can be empty. An all group can be absent if it is optional or
all its members are optional. Only a missing-child diagnostic needs to
enumerate the initial transitions in this case.

## Values, namespaces, and diagnostics

The existing public vocabulary includes `Reader`, `PushParser`, `Writer`,
`Event`, `Element`, `Attribute`, `Declaration`, `Name`, `Limits`, `WriterLimits`,
`Document`, `Node`, `NodeId`, `NodeKind`, `OwnedDocument`, `OwnedNode`, `OwnedNodeId`,
`Editor`, `EditLimits`, `EditError`, `EditErrorKind`, and `EditLimit`.
Retain these names while behavior stabilizes. New parser policy should extend
explicit configuration, with strict XML as the default; avoid a bag of
independent switches that permits contradictory contracts.
Parser policy is one `ParseOptions` value: libxml2's `xmlParserOption`
bits (so bindings pass existing integers), limits and the resolver. Each
surface validates the bits it implements up front and rejects the rest, and
the bits map to a few internal decisions (substitute or report entity
boundaries, add defaults, what may load) rather than separate code paths.

`Name` must distinguish lexical qualified name from expanded name (namespace
URI plus local name). End tags match the lexical start name. Attributes must be
unique by expanded name after namespace declarations are processed. The default
namespace applies to unprefixed elements, not unprefixed attributes. Preserve
prefixes and declaration order when serialization or compatibility requires
them; namespace identity does not depend on prefix spelling.

Borrow unchanged UTF-8 text. Allocate on the first normalization change and keep
source offsets separate from normalized values. Character references preserve
their specified character; source whitespace normalization must not rewrite
them as if they were literal source whitespace. Do not trim mixed content as a
parser shortcut. DTD-driven attribute normalization is a later semantic layer.

Keep `ErrorKind` and a zero-based byte offset machine-readable. Add source IDs
when external inputs arrive; add line/column mapping without replacing offsets.
Distinguish malformed XML, unsupported features, exhausted resource budgets,
allocation failure, and underlying I/O errors. Recovery (`RECOVER`) returns
the tree or events plus the errors (`errors()`, non-empty exactly when the
input is malformed), so failure never looks like a valid strict document. Each
error site decides through the shared `Budget`: strict parsing fails, recovery
records the error and continues with libxml2's repair; an error no site
repairs ends parsing and the reader closes what is open with events. Limits stay fatal
([compatibility](compatibility.md#recovery-recover)).

## Output validation

`Writer` checks XML characters and raw delimiters before touching the sink.
It can write unchanged text inside the root directly from the event. Other
spellings use a reusable bounded scratch token. Comments, CDATA and ordinary
processing instructions without a CR can use the encoder's delimiter checks
directly. Reserved targets and catalog instructions go through the parser.
For small tags with no namespace bindings, the writer can check NCNames,
namespace metadata and
attribute uniqueness directly and apply the reader's stack transitions.
Every replacement grows, so the encoder knows which values would need
normalization on reparse. It charges the same encoded lengths to the owned
byte budget. If the attribute sum would exceed the budget, the full parser
identifies the first failing value and its exact offset. For other events
the writer reparses the encoded token and compares it with the caller's
metadata before any output. This comparison borrows namespace URIs from
the active scope and preserves the original per-name byte charges.

The sink is an explicit `Write` capability. Output limits count encoded bytes;
confirmed partial writes remain visible, and a failed or panicking operation
poisons later calls. Completion validates closure and flushes without generating
missing end tags. Namespace repair, pretty printing and raw insertion each need
a separate contract. Formatting can change mixed content, and repair can change
prefix spelling, so neither belongs in the strict default implicitly. See the
[writer contract](writer.md) for the current API and normalization behavior.

## DOM ownership and mutation

Use document-owned contiguous node storage with indices for parent/child/sibling
relationships. Keep attributes contiguous where practical. This avoids one heap
allocation per node and permits safe navigation after storage grows. A `Node`
view borrows its document; no public reference points into a `Vec` across a
mutation. Keep storage representation private so measurements can change it.

`Document` borrows input and remains an immutable performance baseline.
Before construction it estimates node and attribute capacity in one pass.
Adjacent byte pairs identify opening delimiters other than end tags and
possible text before each `<`. This counts the whitespace between siblings
that would otherwise cause a large tree to grow late in the parse. The
counter skips blocks containing neither `<` nor `=`, including long runs
of text and SVG path data. Quoted markup and comments can skew both
estimates. Document limits cap the reservations and the builder can grow
on demand if a hint fails.

A borrowed record stores either a pair of input offsets or the index of a
full origin. A nonzero end leaves space for the index in the same eight bytes.
A zero end, entity replacement and mixed text use the full form. When the
whole input exceeds 32 bits, even early openings use it so later closing
offsets fit. Blank removal compacts both tables in document order.

XML, HTML and XInclude build into the same `OwnedBuilder`. Closing a
subtree records its size. Finishing assigns the document identity before
binding ID attributes to it. HTML can finish without a root element and
move the DOCTYPE to the front. XInclude preserves copied ID positions
and text boundaries.

`OwnedDocument` stores ranges into its UTF-8 pool. Joining text at the pool
tail appends only the suffix. A join
elsewhere reserves the combined range once and copies the earlier range
within the pool before appending the suffix. Names and attributes resolve
to borrowed views at access time. Prefix and local parts share one stored
qualified spelling. Original source spans
are separate from pool ranges. This supports long-lived application state and
future bindings without self-references or changing the borrowing API.

A borrowing tree or `Reader` over UTF-16 or single-byte input needs decoded
UTF-8 that outlives it. `Transcoded::new(input, &options)` is that owner: it
borrows UTF-8 input unchanged and otherwise runs the streaming `Decoder` once
(the same detection, declaration switch, `max_input_bytes` and `DecodeLimits`;
external entities decode through it too). The caller keeps it beside the tree
and parses it with `Document::parse_transcoded` or `Reader::transcoded`, which
seed the parser with the detected encoding, so the declaration is checked
exactly as a stream checks it (a BOM outranks the label, BOM-less UTF-16 needs
one, a single-byte label is already applied). Rejected: a closure API
(`parse_decoded(input, |doc| ..)`) cannot return the tree; owned strings per
node fail on `Declaration` and `Doctype`, which lend `&str`; a bare
`Cow<[u8]>` loses the detected encoding, so the parser could not tell decoded
text from UTF-8 that names another charset. The cost: offsets of a transcoded
parse count bytes of the UTF-8 text. Mapping every origin to the input needs
an offset map or a rescan per node, so `Transcoded::source_offset` converts one
offset on demand (linear in it) and `LineIndex::transcoded` gives libxml2's
lines and columns, which do not depend on the source encoding. UTF-8 stays
zero-copy: the plain constructors are unchanged, and transcoding UTF-8 is one
prefix check.

Both forms consume the same validated parser events. Borrowing records retain
their compact immutable preorder layout; owned records separately carry the
links and live subtree counts required for mutation. Owned pool growth charges
full new capacities to the parser's cumulative normalization budget before
reservation. Namespace values are copied into owned storage; repeated-URI
storage and other layout optimizations need adversarial size-series evidence.
The [owned contract](owned-dom.md) records the view API, limits and remaining
storage work.

When an edit binds a prefix, the editor searches explicit declarations,
generated declarations and ancestors in that order. A local miss answers
both the conflict check and the local part of scope resolution. Both still
count toward the namespace work limit, even though the names are compared
once.

The borrowing tree's `NodeId` remains document-local; checked lookup rejects
out-of-range slots but does not detect foreign documents. Owned trees use
`OwnedNodeId` with a private non-recycled document identity and slot, rejecting
foreign handles and preserving identity when a document moves. Parsed owned
source ranges are optional persistent provenance, independent of later logical
content. Removed owned slots are permanent tombstones and are never reused, so
an old handle cannot identify a new node. Neither type promises stable C
addresses or replaces a future binding registry.

The first mutation slices replace existing leaf and ordinary-attribute values,
append fresh Text/CDATA/comment/PI leaves and permanently remove non-root
subtrees through an exclusive `Editor`. They validate before reservation and
publish only after every fallible step succeeds. Original source locations
remain provenance; they do not describe rewritten bytes. Editing has cumulative
capacity, created-slot and created-attribute counters that persist across editor sessions, with
parsed storage as the baseline and no refunds on removal.

Rooted creation and fresh element append accept borrowed name/attribute specs.
They gather explicit declarations before resolving names, preserve exact prefix
requests and bound automatic scope lookup by deterministic work units. Planning
uses fallible input/work-bounded scratch, then reserves persistent arenas before
publishing the element. Each new element receives one contiguous attribute
range; existing attribute read paths stay shared with parsed trees. This avoids
choosing a general attribute-membership representation prematurely.

Owned records carry reciprocal parent/child/sibling links and cached live
subtree sizes. Each link is an `Option<NodeId>`. The nonzero representation
of a live ID leaves a value for `None`. An append reserves its slot before
changing any links, then takes the old last child as the new node's previous
sibling. XPath checks the starting handle, follows live child and sibling
links past document types and binds the resulting slot to the same document.
This avoids creating a view merely to recover its ID. Parsed and value-only
documents keep contiguous-preorder traversal. The first successful structural
edit switches permanently to linked traversal.
Removal clears each record to a tombstone iteratively while retaining its slot
identity. The pool and attribute arena remain append-only, so removal is logical
deletion rather than memory reclamation or secret-data erasure. Existing-element
attribute insertion/removal, sibling insertion, detach/move/copy, cross-document
import/adoption, namespace repair, compaction and slot reuse remain future
contracts. Those operations must preserve acyclicity, single ownership,
namespace well-formedness and stale-handle rejection. See the
[owned contract](owned-dom.md) for the implemented lexical, placement, quota and
error-order rules.

## Allocator strategy

[`fallible::At`](../src/fallible.rs) attaches a source offset to a
`TryReserveError` at a parse boundary. Edits have no such input offset
and use `EditError::from`. Both conversions accept only allocation errors.
Syntax and quota errors retain their own locations and precedence.

[Rust PR #156882](https://github.com/rust-lang/rust/pull/156882) stabilizes an
allocator MVP for Rust 1.100; the rest stays under
[`allocator_ext` #163177](https://github.com/rust-lang/rust/issues/163177).
A probe on `rustc 1.100.0-beta.7 (2026-10-17)`, compiling each item with a
generic `A: Allocator` under `forbid(unsafe_code)`, found:

| Stable in 1.100 | Still unstable or absent |
| --- | --- |
| `Allocator`, `Global`, `System`; `Allocator` for `&A`, `Box<A>`, `Rc<A>`, `Arc<A>` and `Arc<dyn Allocator + Send + Sync>` | Implementing `Allocator` safely (E0200: it needs `unsafe impl`) |
| `Vec::<T, A>::new_in`, `with_capacity_in`, `try_reserve`, `try_reserve_exact`, `allocator` | `Vec::try_with_capacity_in`, `<[T]>::to_vec_in`, `drain`, `splice`, `extract_if`; `const` `new_in`; `into_raw_parts_with_alloc` |
| Every other `Vec<T, A>` method we use: `push`, `extend`, `retain`, `truncate`, `into_iter`, `into_boxed_slice`, `Clone`/`split_off` (with `A: Clone`), `Debug`, `Hash`, `PartialEq`; `Send`/`Sync` follow `A` | `TryReserveError::kind` |
| `Box::<T, A>::new_in`, `Box::allocator` | `Box::try_new_in`, `Rc::new_in`, `Arc::new_in` |
| | Any allocator parameter on `String`, `HashMap`, `HashSet`, `VecDeque`, `BTreeMap`, `BinaryHeap` or `LinkedList` (`String` has none; the others' `new_in` is `allocator_ext`) |

yaxml uses the stable subset behind the `allocator_api` cargo feature, which
requires Rust 1.100. Without it the crate builds on MSRV 1.97 unchanged.
`src/allocator.rs` is the only switch: with the feature it re-exports
`std::alloc::{Allocator, Global}` and `Vec<T, A>`; without it a sealed
stand-in `Global` and a `Vec` newtype over the global heap keep the same
generic code compiling. Outside callers cannot name either stand-in.

**API.** `OwnedDocument<A: Allocator = Global>`, `OwnedNode<'d, A = Global>`
and `Editor<'d, A = Global>` carry the allocator. The feature adds
`OwnedDocument::parse_in(input, options, allocator)`, `create_in(root,
limits, allocator)` and `allocator()`. Constructors that already exist stay in
the `Global` impl, so `OwnedDocument::parse(..)` still infers its type. Each
document needs `A: Clone` and holds one clone per allocator-backed vector,
which is two clones. The `Allocator` contract already requires a clone to
behave as the same allocator. `&A` is itself a `Copy` allocator, so sharing
by reference is the `A = &Arena` case of this bound, not a separate design.
For bindings, `Arc<dyn Allocator + Send + Sync>` is one owned, `'static`,
erased type: the adapter has no generics or lifetimes, documents stay
`Send + Sync`, and a host-owned document can outlive any Rust stack frame.
Storing `&A` in every document instead would tie each document to a borrow,
and a garbage-collected host cannot hold one.

**Boundary.** Generics stop where memory stops being document storage. Node
records and attributes live in `A`. On arm64 the current records occupy
184 bytes and the attributes 64. The [owned storage notes](owned-dom.md)
explain capacity estimates and which allocations remain global. Navigation
and editing are generic. So is every consumer behind the crate-private `Navigate` trait:
XPath, XPointer, C14N, patterns, DTD validation, RELAX NG, XSD and
Schematron. `Writer::write_owned_document` is generic through a private
`save::Walk` trait. The public `save::Tree` stays
non-generic. A defaulted parameter there would break `Tree::Borrowed(node)`
call sites (E0283), because defaults never drive expression inference. So
`save::to_vec`, `html::to_html`/`save`, `xinclude::process`,
`TextReader::expand` and `html::parse` accept or return global-heap documents
only. `parse_in` rejects `XINCLUDE` as `UnsupportedOption`, as
`Document::parse_with` does, because XInclude builds its result on the
global heap.

**Still global.** The string pool is a `String`: `String` takes no allocator.
A `Vec<u8, A>` pool would need `str::from_utf8` on every view, because there
is no safe unchecked conversion. Also global: ID and validity lists, recovered
errors, the DTD, HTML metadata, parser stacks, normalization and decoding
buffers, the input, temporary construction scratch, and every consumer's
output and working memory. `docs/owned-dom.md` lists them per call.

**Fallibility.** Node and attribute vectors grow only through `try_reserve*`.
Failure is `ErrorKind::Allocation` for parsing or `EditErrorKind::Allocation`
for editing. A failed parse publishes nothing, and allocator clones are
dropped with the partial builder. Edits reserve every arena before linking
anything. Tests cannot write a counting or capped allocator without unsafe
code, so `tests/allocator.rs` proves routing through `Arc` reference counts
and `&System` identity. The private failpoint injects reservation failure at
each site of a `&System` document. Real allocator failure is injected by the
`allocfail` fuzz target (fuzz/), whose global allocator fails one
chosen allocation of a parse, edit, copy or save; that subsumes a failing
`A` for the arena, which also needs `unsafe impl Allocator`
([security](security.md#allocation-failure)).

Do not make the streaming reader generic over an allocator just to claim
allocator support. Add parameters only where document storage is allocated.

## Security boundaries

Safe Rust removes a major class of memory errors in our code; it does not bound
CPU, memory, entity amplification, or external effects. Budgets belong in the
parser state and must be checked before allocating or performing expensive work.
All size arithmetic needs checked addition/multiplication. Limits must apply to
recovery and skip operations as well as normal parsing.

The first slice limits input bytes, token bytes, nesting, attributes, event
count, and cumulative requested string capacity for normalization and namespace
copies. DOM node/text totals, namespace work, query steps, schema states, expanded
entity bytes, external bytes, and inclusion depth are required as those features
arrive. Distinguish the input buffer supplied by the caller from extra memory
retained by the parser. A byte ceiling alone does not prevent quadratic work on
many attributes or namespace declarations; measure and bound those paths too.

No implicit network, filesystem, process environment, or global catalog lookup
belongs in parsing. A future resolver is an explicit per-operation capability
with a shared budget and cancellation policy. DTD/entity support can then be
added without changing the default trust boundary. Unsupported DTDs and encodings
must be rejected explicitly until implemented.

Every public byte-processing surface needs a fuzz target and a maintained corpus.
Use structural invariants, independent specifications, and versioned external
oracles alongside panic detection. Exercise valid and invalid input, limits,
terminal states, normalization, and future chunk boundaries. Track source-region
and branch coverage separately from API-target coverage. The goal is 100%
reachable crate coverage with reviewed exclusions; any reported percentage must
include the compiler, enabled features, corpus, execution budget, and denominator.
No coverage percentage proves absence of security defects.

## Performance evidence and bindings

Measure full DOM parsing, event consumption, actual bounded I/O streaming,
serialization, and destruction separately. Include tiny files, large text,
attribute-heavy documents, namespace-heavy documents, Unicode, normalization,
deep nesting, and adversarial failures. Record throughput, latency, allocations,
and peak memory. Match parser options and materialized outputs across libxml2
and yaxml. Fix the reference version, compiler settings, hardware, and corpus.
Beating libxml2 across workloads is the target; a geometric mean must not conceal
individual regressions. No claim is justified by an unvalidated microbenchmark.

Python, Ruby, JavaScript/TypeScript, and Go benefit from owned document handles,
batch traversal, stable error categories, bounded operations, and explicit
string lifetimes. Keep language runtime ownership and garbage collection out of
the core. Prefer bulk iteration or query results over one foreign call per byte
or attribute. Browser integration can use a future separately scoped WebAssembly
adapter, but no runtime dependency enters the core by accident.

Bindings may require unsafe code or ecosystem dependencies in a separate adapter
package. That requires an explicit scope decision later; it is not an exception
to today's constraints. Designing for adapters now means choosing portable
ownership and IDs, not implementing speculative wrappers.

## Order of work

Land strict UTF-8 parsing, namespace correctness, bounded failure, and DOM
traversal together with regression tests and fuzz entry points. Next establish
the conformance/differential harness and honest performance baseline. Callback
push input, the `Read` adapter, buffered lending pull input and strict UTF-8
event output now share that semantic engine. Owned storage builds independent
trees from its events; complete-tree serialization and bounded leaf/value edits
are implemented. UTF-16 input shares incremental decoding across owning and
streaming interfaces. Bounded rooted creation and fresh element append retain
contiguous attributes, and a finite feedback-guided campaign is available.
The next work includes broader construction fuzz coverage, sustained campaigns,
existing-element attribute membership, broader comparative performance evidence and
allocator support on the target compiler. XPath 1.0 is implemented over both DOMs
(see [the XPath contract](xpath.md)). HTML parsing and serialization reuse
owned storage through a separate libxml2-dialect tokenizer and tree builder
([html.md](html.md)). DTDs, remaining encodings, validation,
canonicalization, inclusion and adapters each need their own feature burndown
and verification criteria. Recovery is an
explicit compatibility project with a versioned oracle, not a shortcut around
strict-parser failures; DTD errors and invalid characters are not yet repaired.
