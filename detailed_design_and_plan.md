# yaxml performance redesign

**Decision.** Keep one XML resolver and two concrete tree owners. Share operations through small borrowed views. Give a fast operation a value that proves its prerequisites. Expose avoidable work at the API boundary, starting with UTF-8 validation.

This plan starts from `eaa832b3e`. [Current design](docs/design.md) describes shipped behavior. [Measurements](docs/benchmarks.md#buffered-text-and-tree-construction) and the tests decide which experiments survive. Preserve the supported feature set, public Rust APIs, FFI handles and ABI, safe Rust, MSRV, fallible input-sized growth and libxml2 compatibility. Treat lower production LOC and faster execution on each workload as goals to measure. Neither a projected record size nor an average speedup establishes them.

## Delivery status

The library is 552 lines smaller than `eaa832b3e`, counting everything in `src/`. The [pass after checkpoint 25c6fb195](docs/benchmarks.md#buffered-text-and-tree-construction) removed 124 production lines. The owned tree uses `Option<NodeId>` for every link. XPath follows live links directly and binds the resulting slot to its document. A replacement frame carries its own piece cursor. One buffered operation owns the failure guard. Both tag scanners share a typed boundary result, and one resolver uses the qualification and normalization masks.

**After the checkpoint.** Buffered DocBook won all 36 pairs across three chunk sizes. Four of the five earlier losses reversed in the longer three-build comparison. Reader mixed finished within 0.1% of the earlier build. Against the checkpoint, borrowed and owned SVG parse times fell 8.17% and 7.60% by geometric mean. Pugixml led by 1.93×, down from 2.19×. Only 40 of the 85 main XML medians improved over the checkpoint. Track owned namespaces, borrowed nested DTD, buffered deep input and the short attribute controls separately.

**Before the checkpoint.** Across 239 public UTF-8 SVGs, the sum of per-file parse medians fell 10.62% for borrowed trees and 10.40% for Reader. The largest gains came on files with literal attribute whitespace. Against the starting revision, all 956 SVG medians improved, with byte input for Reader in both builds. The new build improved 64 of 85 XML medians over its predecessor and 82 over the starting revision. [Longer runs](docs/benchmarks.md#xml-checks) confirmed five losses above 1% against the preceding build.

All twelve measured XPath queries improved over the starting revision in two runs. The 64-attribute append fell 24%. All 30 main XSD cases took less time and allocated less than M5. The HTML prefix scan and both earlier attempts to grow the tag table were rejected.

**The three persistent M6 losses reversed.** In twelve alternating pairs against the starting revision, borrowed DocBook took 30.0% less time, mixed content 12.2% less and flat Reader 4.7% less. Each won every pair in both the main run and the three-build recheck. The follow-up improved 80 of 85 byte parse medians, up from 53 at M6. See the [full comparison](docs/benchmarks.md#byte-inputs-after-m6).

**The per-workload goal remains open.** The preceding TextReader and XSD run beat the starting revision on 82 of 85 byte medians and all 14 tree operations. Against the preceding build, 78 byte medians were within 1% either way. The improvements are concentrated in the consumers that changed. All eight TextReader inputs, six subtree and cursor operations, eight streaming wildcard cases and 26 of 30 other validation medians improved. See the [results and rechecks](docs/benchmarks.md#textreader-and-schema-validation).

**Wide fields.** In the first continuation experiment with constant byte and field totals, the cost of moving from ten to eleven dropped from 77% to 1.1% for single quotes, from 142% to 1.1% for alternating quotes and from 46% to 2.6% for qualified names. The complete-token representation remains 88 bytes. The general parser resumes on the separator and resolves the entire element against all declarations.

**Streaming counts.** A counted UTF-8 window reuses the boundary and a bounded quote-pair hint, including when a value spans chunks. On the 128-field alternating-quote input, buffered parsing now skips all 128 suffix searches. The allocation count stays at 139. The earlier boundary-only trial used 651.

**Token delivery.** Match the scanner result by reference wherever the consumer only needs a borrow. This removes an 88-byte move in each tree builder on arm64. For buffered delivery, the suffix after a fresh or replayed `<` has the same interpretation. Only bytes from the current window advance the cursor. The [tokenizer tests](tests/internal/tokenizer.rs) check every truncation of a quoted tag and the DTD reference handoff.

**Short chunks and attribute reuse.** Check the remaining length before entering the complete-token loop. [TextReader](src/textreader.rs) and [streaming XSD](src/xsd.rs) now consume events inside [a scoped borrow](src/buffered.rs). The closure's result cannot retain any reference to the event. The type signature lets the parser reclaim the list while public pull callers keep their original ownership rights. Reuse only cleared allocations with capacity at most 128 in these new caches.

**XSD content matching.** [Run::Initial](src/xsd/model.rs) represents a model that has seen no child. It needs no vector. The first child starts the matcher. At close, borrow the existing state or test whether the model accepts empty input. Only computing expected children for a failure may need the initial transitions. There is no `Clone` operation on a run.

**TextReader.** One queue keeps live nodes ahead of at most four spares. Loading a spare cannot move the cursor until it succeeds. The cursor is on a node, an attribute or a child of a specific attribute. A failed or unwound read cannot expose an old node. The two earlier losses reversed even against the build before attribute reuse.

**XSD.** Keep the reason for choosing a declaration only for the start event. Keep the depth at which validation resumes for as long as a skip lasts. A schema list can resolve many QNames at one declaration. Load its bindings once on demand. Instance values borrow the live namespace stack directly. Construct a typed string only if the type or a consumer needs it. Keep the full path for derived types, IDs, fixed comparisons and identity constraints. Remove finished identity matchers in the reverse traversal that already visits them.

**Next experiments.** Isolate the interaction between repeated namespace declarations and nested prefixed children. Compare the same shapes with a self-closing parent and with inherited bindings alone. Measure the cost of handing replacement text back to the borrowed tree, including origin joins. Check the smaller SVGs separately from the large ones. Reject a parse win that makes sibling traversal slower. Count copies of normalized attribute values. The namespace and reference fixture still makes 4,116 requests in streaming validation for 2,048 elements while one ordinary attribute on 4,096 elements needs nine. Isolate references, line endings and namespace declarations before changing ownership. Investigate the owned-tree ID checks and the remaining cost of compiling long QName lists. Keep identities and diagnostics observable.

Keep the existing public owners until a replacement can demonstrate a smaller total implementation including compatibility code. In particular, the projected 2,030-line saving relied on deleting two working representations. Both builders now use the same budget calculation to grow text.

## Implementation map

| Area | Decision in this change | Evidence that guards it |
|---|---|---|
| M1 · [input](src/reader.rs) and [scanner](src/parser/plain.rs) | Add string constructors on all three slice entry points. Try Unicode names when a name component starts with a non-ASCII byte under Fifth Edition rules. | [Reader tests](tests/reader.rs) cover borrowing, malformed input, limits, encoding and recovery. [Parser tests](tests/internal/parser.rs) exercise every partial extent. |
| M2 · [XPath](src/xpath/eval.rs) | Validate focus without building a singleton vector. Prepare keys only for a real sort or comparison. Sort ID hits before filtering. Rank live detached trees separately. | [Cache behavior](tests/internal/xpath_values.rs), [moved and detached nodes](tests/xpath.rs) and [timing driver](harness/examples/tree_bench.rs). |
| M3 · [save](src/save.rs) | Borrow names, declarations and values during subtree reconciliation and XHTML metadata detection. Keep reusable storage for multi-pass element output. | [Save tests](tests/save.rs) and [namespace tests](tests/internal/save.rs) include declaration order, namespace conflicts and kept values. |
| M4 · [DTD validation](src/valid/engine.rs) | Skip optional-only work. Scan up to eight required declarations. Index wider sets with a distinct key for declarations and an overflow set for additional prefixes sharing a local name. | [Tree](tests/valid.rs) and [stream](tests/valid_stream.rs) check the same diagnostic order below and above the threshold. |
| M5 · [borrowed](src/dom.rs) and [owned](src/owned.rs) storage | Replace origin binary search with an enum. Compact two DOCTYPE identifier ranges. Share [cumulative text growth](src/parser.rs). | [Wide offsets, joins and deletion](tests/internal/dom_text_join_author.rs), [failure atomicity](tests/internal/dom_text_join_spec.rs), [compaction](tests/owned.rs) and [layout](tests/internal/owned.rs). |
| M6 · [streaming](src/buffered.rs) and [XSD](src/xsd/validate.rs) | Encode event acknowledgment in the reader status. Keep a single attribute list and materialize identity keys on demand. Reuse the first [model configuration](src/xsd/model.rs). | [Buffered reset and split tests](tests/buffered_io.rs), [streaming validation](tests/xsd_stream.rs) and allocation counts on wide tags followed by small ones. |
| M6 · [construction](src/owned/construction.rs) and [editing](src/owned/edit.rs) | Share the order of supplied fields, source locations and fallible growth conversions. Preserve the two distinct validation orders. | [Error precedence](tests/owned_construction.rs) and [allocation refusal](tests/internal/fallible.rs). |
| M6 · [XPath traversal](src/xpath/tree.rs) | Skip doctype siblings on demand. Check for an opaque reference only at a possible descent. Borrow the first path node. | The same XPath cases as M2, plus operation limits with a doctype and a retained entity. |
| Follow-up · [parser](src/parser/plain.rs) and [owners](src/owned.rs) | Keep two retention policies, a stack of temporary names and one resolver. Separate capacity checks from growth. | [Input ranges and charges](tests/reader.rs), [pooled names and event limits](tests/internal/parser.rs) and the same 85 byte workloads. |
| Follow-up · [schema compilation](src/xsd/fixup.rs) | Borrow facet values, cache only inherited fixed names, defer namespace work and encode the valid comparisons as `Require` or `Reject`. | [Oracle cases](tests/xsd.rs) and separate allocation counts for compilation. |
| Parser experiments · [resolution](src/parser.rs) and [tree construction](src/owned.rs) | Find the first attribute delimiter directly, tie alias lifetime to declaration order and reuse short normalized values after copying. | [Promotion and reset](tests/internal/parser.rs), [quota and duplicate priority](tests/reader.rs), [fallback text joins](tests/owned.rs) and [measurements](docs/benchmarks.md#parser-experiments). |

## What belongs in a type

| Boundary | Evidence available | Consequence |
|---|---|---|
| Input | A string proves valid UTF-8. Byte input needs validation or decoding. | Reuse `Slice::Text` through the regular constructor. Both paths enforce XML characters, declarations, recovery and limits. |
| Tag publication | All fields have been scanned, declarations resolved, duplicate names and limits checked. | Only the resolver constructs a publishable tag. A recovered tag may carry diagnostics. |
| Tree | An immutable document owns a preorder arena. An editable tree has stable slots, tombstones and links. | Only a dense slice permits a contiguous scan. Linked traversal remains valid after edits. |
| Names | Lexical QName, namespace binding, and XPath expanded name have different equality rules. | Use explicit projections. Never use a scope-local binding ID as a permanent URI identity. |
| Event | A slice reader borrows the input. A buffered reader can lend storage until its next advance. | Preserve those lifetimes. Use a generic associated item type only for a real shared consumer. |
| Query | A prepared order key includes either slot order or a rank table. | Singleton validation needs neither. Merging two singleton results may require both a comparison and rank construction. |
| Edit | A preflight can own an exclusive borrow, a validated plan and reserved storage. | Commit consumes the preflight. Dropping or forgetting it must leave a valid tree. |

Use a concrete slice, reference, closure or private enum when it already carries the proof. Use distinct structs when a transition changes the data. Use a phantom marker for a property that has no runtime payload. A constructor still has to check input-dependent facts. Keep this machinery private until an external caller needs the distinction.

### Retaining fields across events

[Retain](src/parser.rs) ties the lifetime of a token to the lifetime of the source. Only `BorrowInput` can keep the original reference, and its implementation requires those lifetimes to agree. `CopyInput` accepts a temporary token and charges retained bytes to the parse budget. Both are zero-sized. A slice reader can cross into generated entity text, so the caller chooses the policy per token. Giving each call site a different closure produced 22 copies of one event tag handler in the release driver. Two policies produced two copies.

An open name is a source slice or a starting offset in the name stack. Only the top frame can read its name. A pooled name ends at the current length and popping it truncates the pool. Borrowed frames leave the pool unchanged. This removes individual string destructors and avoids storing an end offset. [Tests](tests/internal/parser.rs) interleave the two policies, drop the input scratch early, and check both the stack and cumulative charges.

The scanner records whether each attribute is qualified and whether its value needs normalization. These are independent. The resolver specializes the field loop on the presence of qualified attributes. An unprefixed attribute stays outside the default namespace. An element can still be prefixed and two ordinary attributes can still collide. The [reader tests](tests/reader.rs) cover all three cases and the order of invalid-reference and duplicate diagnostics.

The [value scanner](src/parser.rs) returns a position with its meaning. Only `Literal` proves no normalization is needed. `Normalize` proves the closing quote was reached without a forbidden delimiter. `Less` names the offending byte, leaving error precedence to the general scanner. An incomplete window proves none of these. Keep [physical line endings](src/escape.rs) independent of the value kind. Replacing a reference can produce a newline that must survive normalization.

The normalized value, its original span and its resource charge are distinct. A single leading CRLF can become a borrowed LF and suffix in a complete plain text token. Preserve the original range and charge its raw length. Keep the allocating path when CDATA can join that text, since its capacity can affect later charges. A caller should use `event_range()` for source positions. The `Cow` variant describes storage.

[Replacement text](src/dtd_controller/content.rs) with no references, line-end changes or forbidden terminator can use the same plain resolver in content. Charge the token before scanning and locate event limit errors at the physical reference. Other tokens still use the replacement rules for catalog effects, diagnostics and line endings. `Reference::Input` borrows a complete spelling in the current window. Only `Reference::Scratch` may carry a previously resolved entity ID.

A complete general reference ends physical text in the DTD grammar. The scanner may return the preceding text only when the lookahead proves a boundary. A numeric or predefined reference belongs to the current text token. Leave missing delimiters and invalid names to the full scanner so an error can precede publication. The controller still resolves the entity and charges its work.

### Wide tags

Use a single table of ten fields. Keep 16-bit offsets for the start of each name, the equals sign and the closing quote. This covers the whole scan window without replaying long names or indentation. Assert at compile time that the two 16-bit masks cover every slot. The inline limit is independent of the eight-entry duplicate check for expanded names. The duplicate filter uses the last byte and length of the local name. Equal names always share a bit, and a collision always requires comparison.

At a possible eleventh field, retain the ten validated field boundaries. `Fields::Complete` carries the exact count. `Fields::Continue` carries a reservation hint only. A suffix with zero quote pairs can still contain a syntax error. Bound the remaining tag before changing state. On an incomplete window or a wide DTD tag, leave the cursor with the existing controller.

Write the prefix to the caller's store once. `StartTag` preserves the original field and binding boundaries. Resume on the separator so the general grammar checks the suffix in order. A declaration after slot ten can bind the element and earlier fields. A malformed suffix can take precedence over an earlier duplicate. Publish only after resolution and the deferred diagnostics succeed. The [contiguous tests](tests/internal/contiguous.rs) compare complete, split and malformed inputs with the general parser.

Separate finding the end of the tag from reading its attributes. The general tokenizer counts quotes up to the first `>` before scanning individual fields. An even count and a single quote style prove a boundary and supply a reservation hint. Mixed quote kinds and odd counts require the full scan. The field parser still owns XML syntax and diagnostics.

For 9–64 ordinary unprefixed attributes, distinct filter bits prove uniqueness. Any possible collision, prefix or `xmlns` still requires exact processing. The general parser uses a bounded table for 9–128 attributes that need it. Resolve each name and probe in the same pass. Keep the collision result separate from the resolution result. A repeated name followed by an unbound prefix under recovery must report the prefix diagnostic first. The same duplicate followed by a fatal copy failure must win over that failure. The sorted fallback above 128 shares this decision. See the [two precedence tests](tests/reader.rs).

### Namespace identity and normalized storage

The first binding that introduces a URI outlives all its aliases. Its stack slot supplies the identity until scope exit. A prefix can be shadowed while the original binding is still live. The optional `NamespaceIndex` owns both lookup tables, so a parser cannot enable prefix lookup with a stale URI table. Promotion builds both from the live bindings. Only the first binding owns the URI entry. Reset drops the whole index.

Prefix lookup returns `Result<Option<(Cow<str>, NamespaceId)>, Error>`. That pairs each available URI with its identity and distinguishes a missing binding from a failed copy. Aliases compare equal but can have different storage costs. Charge the binding selected by the prefix. Element and attribute callers decide how to handle absent bindings and reserved prefixes.

For a matched closing tag the tree only needs to pop a frame. Resolving the closing name can still charge the budget when the binding URI is owned. Record that possibility once at binding installation and keep it until reset. Events still require the actual closing name.

Use the existing bounded string scratch after copying normalized text and attributes into the editable tree. The raw value still costs the same number of bytes. Returning attributes in reverse order lets the next tag take buffers in field order. The borrowed tree exposes references to `NodeKind<'input>` and slices of `Attribute<'input>`. An arena owned by that same tree cannot supply references with the caller's input lifetime. Keep the public views intact. A separate caller-owned arena would need a demonstrated use case and its own API review.

### Identity and order

Keep public handles at full width. Check document identity, bounds and liveness before narrowing. A live node can be detached. No sort may infer document order from slot number after structural edits. Moving c under a in `<r><a/><b/><c/></r>` leaves a and c in slots 2 and 4. Slot 3 belongs to b.

For batches carrying many internal handles, benchmark a scoped view. The isolated prototype uses a fresh lifetime per call and an invariant marker on both view and slot.

```rust
use std::{marker::PhantomData, num::NonZeroU32};
use yaxml::OwnedDocument;

type Brand<'id> = PhantomData<fn(&'id ()) -> &'id ()>;
struct Slot<'id>(NonZeroU32, Brand<'id>);
struct View<'doc, 'id>(&'doc OwnedDocument, Brand<'id>);
fn scoped<'doc, R>(doc: &'doc OwnedDocument,
    f: impl for<'id> FnOnce(View<'doc, 'id>) -> R) -> R {
    f(View(doc, PhantomData))
}
```

The prototype's optional slot occupied four bytes. A covariant marker allowed the cross-document misuse to compile. Keep constructors private, allow equality and hashing, and expose ordering through a separate key. Test scope escape, wrong document, edits during a live view, wide handles and forged slots. Preserve a wide path. A brand alone cannot eliminate indexing checks. Prefer the existing node view for one-off access.

### Types at transition boundaries

Keep the small `Destination` trait. Its associated output lets tree construction skip producing an end event and lets readers keep the name that they need. The scanner passes a bounded name recognizer into tag scanning, so the edition and byte ceiling are fixed for that token. The common ASCII path avoids reading the edition flag. Once resolution starts mutating the namespace stack, a speculative miss can no longer restart at the original byte.

For a staged tag, use separate `PendingTag` and `ResolvedTag` structs if the payload changes. Give the resolver the only constructor of the second type. Let publication consume it. Keep the small-tag fast path free of new containers. For offsets, introduce a unit marker such as `Offset<Decoded>` only where a second coordinate system crosses the same interface. Converting a decoded offset to input requires actual decoder information.

An experimental pull trait can express both borrowing regimes with one associated family.

```rust
trait Pull {
    type Error;
    type Item<'next> where Self: 'next;
    fn pull(&mut self) -> Result<Option<Self::Item<'_>>, Self::Error>;
}
```

A slice reader can return `Event<'input>`. A buffered reader can return `(Event<'next>, SourceOrigin)`. The compiler rejected keeping a buffered event through a second pull in the prototype. Preserve the concrete APIs until a shared consumer can use both item types without copying. Likewise, keep edit plans internal while testing preflight, cancellation, refusal and commit.

### Edit and validation boundaries

The editor previously accepted an optional Boolean for the kind of field owner and another Boolean for whether to check a name. `Site` identifies an element, an attribute index or a namespace declaration index. `EditComponent` determines both the length limit and the lexical check. `NameSpec::visit` supplies the canonical field order. A full specification visits the same fields twice because a size error on the last attribute must precede a syntax error on the first. A single-item edit checks the length and syntax of each field together. Check the remaining byte allowance before adding, including when the limit is `usize::MAX`.

For duplicate detection, charge the probe and the first comparison together. For two unqualified names, compare the locals. For two qualified names, compare URIs before charging for the locals. With only one namespace, charge just the probe. The borrowed slices bound each length by `isize::MAX`, so the probe plus both lengths fits in `usize`. The namespace work limit bounds the quadratic search. An index would need to preserve the first collision and the same budget boundary, including refusals.

Make the failure conversion depend on what is known at the call site. `fallible::At` accepts a failed reservation and a source offset. An editor can use `?` because its allocation error needs no input position. Neither path can accidentally turn a syntax error into an allocation failure.

In XSD, a pending name and an assessed declaration occupy different variants of a single attribute state. Validate in the event's lifetime. Retain keys only for matching identity constraints. Preserve default creation even when no key matcher is active. The first matching configuration chooses the declaration and consumes one unit of the configuration cap. A second distinct match requires deduplication. An element may retain the vector's high-water capacity until it closes.

### Data layout and borrowing

Keep the parser's destination boundary. A prior unified-output trial lost 4.7% borrowed and 7.2% owned throughput. The 56-byte borrowed experiment also raised traversal instructions by 29.62% ([details](docs/benchmarks.md#smaller-borrowed-dom-nodes-same-day)). Compare against the two current owners using identical consumers.

Borrow only what a consumer reads. Save can compare a namespace URI and prefix directly. Keep each declaration at its original element ordinal and each unexpanded attribute at its source index. The full writer traverses attributes more than once. Removing its contiguous scratch regressed wide saves by 15–18% in the isolated trial. The public payload enums, borrowed attribute slices and allocator-generic checked writer remain intact.

A borrowed record uses `Span::Input` with a `NonZeroU32` end or `Span::Other(index)`. A zero end, provenance beyond the input or a wide document takes the full form. Only a last text leaf can gain a new side entry during a merge. Reserve before changing text. Reuse its entry on further joins. Removing leaves walks surviving records in order and moves entries downward. No public handle ever points at a side-table slot.

The largest owned payload sets the size of every slot. Two optional `PoolSpan` values store the one-based ends of public and system identifiers. This preserves `Some("")` at byte zero. The optional internal subset retains spare discriminants for the enclosing enum. Compacting all three fields gave the same record size and cost 8.4% on normalization in one isolated trial. The accepted variant reduced the 64-bit record from 200 to 184 bytes. This is a measured private layout on arm64, independent of the ABI.

Experiment with compact private record enums, nonzero links and typed overflow entries. Only elements can carry attribute ranges. Only editable slots can be removed. An isolated layout sketch reached 40 bytes borrowed, 56 editable and 16 per attribute without drop glue. It omitted secondary storage, fingerprints and summaries. Include all side storage in memory comparisons. Verify mixed origins, wide offsets, empty values, long names, prefix splits and allocator refusal. Only derive a name offset from an opening delimiter with physical provenance. A record without drop glue removes a walk over records. Kept strings, diagnostics, DTD data and clone ID remapping still cost work.

Normalize into final storage only after proving the charging and rollback rules. For `<r p:a="v" q:a="w" xmlns:p="urn:x" xmlns:q="urn:x"/>` the last declarations reveal the collision. Stage fields, resolve, check, then publish. Truncating unpublished storage cannot refund cumulative work. Existing borrowed text joins already grow geometrically. Count actual copies. Arena capacity shared by unrelated values must not decide a logical limit.

### Query execution

A result producer must establish document order and uniqueness before an expression consumes the set. The public value type also accepts unchecked input, so validate and normalize variables and callback results at entry. Check the node limit while collecting ID matches, then restore their order. On a single axis, run predicates before reversing a reverse axis. Sort combined steps. Stable filtering preserves order. A union with an empty operand can return the other vector directly. Merge two nonempty operands with a prepared key.

The private `order()` closure captures the tree and its prepared ranks. It removes the old requirement to call one method before another. Attached nodes come first, then each detached subtree in its own preorder. Tombstones are never valid contexts. In a detached subtree the preceding axis starts at its local root. Public comparison across roots stays undefined. If a future producer cannot directly guarantee ordering, introduce a private ordered-set type at the expression boundary and require it for the merge. Wrapping unchecked vectors just before merging would hide the original mistake.

A physical span, an XPath-visible axis and string-value traversal have different costs. Doctypes are invisible on axes. Retained references count as one visit without entering their children. String evaluation enters replacement content and charges text length. Only bulk-charge when the exact semantic count and error order are known. On `<r/>` with one allowed node, `//missing` succeeds and `//missing[1]` exceeds the node limit. A match can also cross text and CDATA boundaries.

Keep query indexes optional and tied to an immutable borrow. Measure build cost, peak bytes and break-even query count. Negative filters may reject candidates only after prior steps, prefix resolution and limits. Compare full names on hits. A 512-bit two-hash Bloom filter has about 96% false positives at 1,024 distinct keys even under independent uniform hashing. Avoid unconditional per-node query work. Never infer namespace independence from the absence of declarations. Moving a prefixed child beneath a conflicting binding requires reconciliation. XInclude must still enforce both visit and result limits even without inclusions.

## Delivery milestones

| Milestone | Independently reviewable work | Acceptance evidence |
|---|---|---|
| M0 | Establish baseline and project guidance | Pin revision, workloads, feature sets, toolchain and regression rules. |
| M1 | String entry points and focused scanner experiments | Byte/string parity for supported inputs, malformed declarations, limits, Unicode, recovery and positions. Report byte and string results separately. |
| M2 | Lazy XPath ordering and context validation | Prove singleton paths avoid rank construction, edited union order is correct and limits retain precedence. |
| M3 | Borrowed serialization views | Remove unnecessary reconstruction where measured. Compare borrowed and owned XML, XHTML, namespaces, kept forms and errors. |
| M4 | Reduce validation work | Start with DTD required attributes. Preserve prefix leniency, diagnostic ordering, streaming parity and fallible growth. Evaluate scratch by retained bytes too. |
| M5 | Storage and traversal experiments | Trial one owner at a time. Keep only improvements that survive parse, walk, save, XPath, edit, drop and memory comparisons. |
| M6 | Streaming, Unicode, HTML and schema follow-ups | Isolate each kernel. Preserve event boundaries, error precedence, lifetime and resource behavior. Reject unprofitable specializations. |
| Integration | Recheck the combined build and record accepted and rejected changes | Reproduce tests and performance against the pinned baseline. State unresolved cases explicitly. |

M1–M4 can proceed in parallel by assigning reader construction, order preparation, save and validation to separate owners. Integrate M5 after those edits to shared tree files. Integrate and remeasure before attributing a change to an individual kernel. A failed experiment can close a question without shipping its code. Keep the evidence for revisiting it.

### Experiment decisions

- On arm64 Rust 1.97 the isolated string constructor reduced median Reader time on the 500,013-byte text fixture from 61.27 to 45.49 µs. Adding 16 KiB tiles took 46.95 µs. A separate 128-byte four-delimiter screen regressed badly. Keep both scanning experiments out of the default path. The tiny fixture is 23 bytes.
- UTF-8 and XML character checks are distinct. Preserve declaration error priority, BOM handling, OLD10 name rules and mid-scalar token ceilings. Preparing the Unicode fallback eagerly slowed deeply nested owned XML by 9.3% in a 12-pair recheck. Selecting it only on a failed ASCII start retained the Unicode gains and reversed that loss in the follow-up trial.
- A counter probe disproved the suspected repeated suffix copy. For 10,000 repetitions of `<a x = '1'/>`, BufferedReader appended and validated all 120,014 input bytes exactly once, even with one-byte windows. The compact scanner did miss 10,000 times. Both an extra value offset and a whitespace mask avoided those misses but grew the tag from 72 bytes to 88 and 80 bytes respectively on arm64. Both slowed ordinary flat documents. Keep the current fallback.
- HTML fast scans must handle CR, NUL, high bytes and script escape transitions in the correct modes. Validators cannot retain event-borrowed references between calls. Prefer indices or owned scratch where reuse pays.
- The direct name visitor beat a flattened iterator on bare, plain, prefixed and wide appends. Wide specifications still trailed the starting revision until the duplicate probes combined their work charges. Check the exact limit before accepting a similar change. Two unqualified `é` attributes must fail on work at four units and report the duplicate at five.
- Narrowing the root-width check during span creation and removing it at close left DocBook slower and hurt flat borrowed XML. A separate non-inlined fallback for Reader with inlined DOM dispatch left DocBook slower too. Neither change earned its extra code. The follow-up separated record insertion from normalization with an inlining trial, a literal-text control and an LF-only DocBook control. See [parser comparisons](docs/benchmarks.md#typed-parser-and-tree-changes).

### What would change this design

- **Shared storage.** Prototype one consumer on the current owners first. Replace an owner only when the same public views, identity, edit, allocator and refusal tests pass and the comparison includes side tables, views, source lines and emitted code. Include cloning and disposal as separate clocks.
- **Buffered input.** A direct window should remove the remaining single token copy. Account for delayed acknowledgment, split UTF-8, exact consumption, one-byte lookahead and encoding switches. A returned event borrows storage until the next read. Compare one-byte windows as well as whole tokens.
- **Schema validation.** Measure retained capacity after many alternative configurations collapse to one. Profile complex attributes before introducing an index. Verify fixed values, wildcards, late errors, missing declarations, defaults, duplicate IDs and namespace shadowing on both trees and streams.
- **HTML.** A prefix screen that included CR, NUL, high bytes and script escapes cut long-text time by about 60%. Mixed and normalized inputs both slowed in two runs. Revisit only with an entry condition that avoids charging short tokens for long-run scanning.

## Verification and release criteria

Compare each change with the same revision on the same toolchain. Alternate release builds. Preflight output and separate setup, parse, drop and end-to-end work. Include tiny, real, mixed, text, Unicode, namespaces, wide tags, normalization, DTD, malformed, edited and unedited cases. Record repeatable losses and uncertainty. Compare peer libraries separately from improvements over yaxml. Report handwritten production lines, release code size and memory independently. Keep regression tests outside the deletion target.

Use [yaxml-typed-design](.agents/skills/yaxml-typed-design/SKILL.md) to review the invariant at a change boundary and [yaxml-performance](.agents/skills/yaxml-performance/SKILL.md) to plan a paired experiment. Each skill points back here. Update the relevant example when a counterexample changes a rule.

Use the [project process](docs/process.md), core tests, doctests, Clippy, feature checks, targeted allocation refusal and libxml2 differentials. Test the shortest counterexample for every shortcut. Keep tests of actual behavior alongside compile-fail checks. Retain a type when it removes an invalid state, repeated work or duplicated logic. Avoid multiplying generic parameters across the parser for independent runtime flags.
