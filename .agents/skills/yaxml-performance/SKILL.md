---
name: yaxml-performance
description: Use for yaxml optimization experiments, benchmark review, storage layout changes or performance claims. Compare Rust implementations across owners, APIs and workloads and reject improvements that hide regressions.
---

Read [benchmarks](../../../docs/benchmarks.md) for existing runners and [the design](../../../detailed_design_and_plan.md) for known losing trials. Use yaxml-typed-design for representation choices.

1. Pin the base revision, toolchain, target, features and release flags. Give base and candidate separate build directories. Keep the same driver, fixture bytes, flags, limits and lifecycle. Verify results before timing. Finish concurrent builds before comparing. Alternate execution order and keep raw timings per case.
2. State the work expected to disappear. Check it directly where feasible, for example an uninitialized XPath rank cache after a scalar query. Separate setup, parsing, observation, destruction, allocation count and peak bytes. Count side tables and retained scratch. Record production line changes separately from tests.
3. Select affected cases from the table. Include the common path with the optimized feature absent. Report per-case medians and variation. Recheck losses with the change isolated. Reduce or discard losing paths. Avoid generalizing from code size, record size, one machine or a grand mean.

| Change | Minimum comparisons to consider |
| --- | --- |
| Scanner or resolver | Same bytes and validated strings, tiny, large text, flat, mixed, Unicode, namespaces, wide tags, normalization, malformed, buffered splits. Compare a block search with scalar results at every byte and tail length. Include both fixed and variable attribute lengths. |
| Retention and normalization | Compare DocBook with LF-only input, mixed text with equal-length literals and flat tags without attributes. Count allocations separately from timing. Inspect release symbols for per-caller copies when changing generic dispatch. |
| Tree layout | Borrowed and owned parse, walk, drop, save, XPath, edited trees, wide and entity origins, allocation refusal |
| XPath | Parsed and edited, empty, singleton, many, union, reverse axes, detached, limits. Time compilation separately |
| Save | Whole document and subtree on both owners, declarations, XHTML, kept forms, refusal |
| Validation | No declarations, optional, required, repeated locals with different prefixes, thresholds on both sides, streaming and DOM |
| Buffered input | Compare 1, 7, 64 and 8192 byte chunks. Count token copies, validated bytes and scanner retries independently. Test reset with an event pending and during an encoding switch |
| TextReader | Forward reads, buffered subtrees, blank removal, attribute child moves and escaping. Check output digests and peak storage as well as allocation calls. Include a document with no attributes. |
| XSD | Measure validation on prebuilt trees separately from parsing a stream. Count allocations, peak bytes, alternatives after a match, defaults, absent key matchers and ID diagnostics. Test schema compilation with one QName and a long list on narrow and wide declarations. Compare shadowed prefixes, keys and duplicate IDs during validation. |
| Construction | Measure bare, ordinary, prefixed and wide appends. Combine several invalid fields to exercise precedence and verify unchanged topology on refusal |

Measure locating the tag boundary separately from resolving its fields. Hold total field count roughly constant across 7–14 attributes, then test 16, 64, 128 and 129. Include both quote styles, a literal opposite quote, a quoted `>` and truncated windows. If changing offset width, vary the name, separator and value lengths independently across 255 and 256 bytes. Record token size and allocations. For DTD text, distinguish a general reference that ends a token from numeric and predefined references that stay in it.

Confirm a width change with equal file lengths and equal field totals. Compare widths 8–11 with uniform quotes, alternating quotes and equal-length qualified names. Include flat Reader and both trees with one attribute. A cheaper suffix can still slow a tag that never leaves the inline table.

When passing a token between stages, inspect release code at each caller for copies of the field table. Compare returning the final variant directly and borrowing its payload in place. Check deep buffered tags with no fields and alternating quotes at 128 fields. Pair timings with allocation counts and peak bytes, since skipping a delimiter search can also discard a reservation hint.

Follow branches from the scanner return to the first use of the token in each tree builder. A value moved out of an option and immediately borrowed can still copy the whole table. Check the code section as well as the rounded segment size when specializing a shared helper.

When a tiny operation changes time without a corresponding source change, compare the iteration counts selected by the driver. Repeat with fixed batches on both sides of the calibration threshold in separate processes. Keep setup, compilation and correctness checks outside the timed loop.

For short chunks, check the caller as well as the helper. A helper that rejects a window immediately can still cost a call per token. Hold the byte count fixed across zero, one and two attributes. Count allocation requests and peak bytes separately for raw pull events, internal consumers and validation on prebuilt trees. Include one oversized element followed by small siblings.

For peer comparisons, state how much work each caller requests. Include mutable input copies, report unmatched outputs separately and keep byte and string lifecycles distinct. Recheck losses in rotated process order even when instruction counts improve.

Check changes together after isolated tests. Moving a loop out of line can change the generated code for tags that never enter it. Compare owned flat XML alongside normalized XML when recycling strings. Include duplicate and quota failures on both sides of 8, 10 and 128 attributes, and alias lifetimes during promotion across 16 bindings.

Run targeted regression tests, then the applicable repository checks. From the root use `cargo test --all-targets`, `cargo test --doc`, `cargo clippy --all-targets -- -D warnings` and `./oracle.sh` with the pinned fixtures. The harness and peers are separate workspaces. Verify feature combinations touched. Record command, scope, unresolved losses and rejected alternatives in the existing docs. Keep experimental drivers out of the library.

For value scanning, sweep literal runs from 0 to 256 bytes and include 1 KiB paths and values past the 16-bit token window. Mix empty, one-byte and longer gaps between references. Test adjacent named and numeric references, dense CRLF, malformed inputs without semicolons and valid EF sequences across a block boundary. Inspect the generated block loop. Removing a small array helper can cause scalar code to replace a vector operation. In the SVG corpus show both equal-file geometric means and sums of medians, with literal attribute whitespace separated from the rest.
