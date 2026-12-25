# Parser, serialization and mutation benchmark evidence

Matched parsing and structural runners compare yaxml with pinned libxml2.
Separate drivers compare revisions and other Rust and C++ parsers.
Results apply to their recorded workloads and lifecycles. Build release
binaries before recording runs. Debug execution under
`cargo test --all-targets` is only a functional smoke check. The
`cargo` commands and relative paths below run in `harness/` (its own Cargo
workspace). `./bench.sh` at the repository root wraps the matched parse
comparison.

## Buffered text and tree construction

The build after `25c6fb195` removes 124 lines from `src/`. Tests grow
by 31 lines. Owned links use `Option<NodeId>`, and the pool reserves
space for each copied string directly. A frame owns both its byte
position and its next replacement piece. Buffered delivery keeps a
single failure guard through release, preparation and publication.
See the [design](design.md#consuming-a-buffered-event).

Compare with two baselines on arm64 macOS, Rust 1.97.0, default features
and thin LTO. **Checkpoint** means `25c6fb195`. **Earlier** means the
build before [value scanning and normalization](#value-scanning-and-normalization),
the baseline for the five regressions in [XML checks](#xml-checks).
In the bundle these are `old` and `prev`. Negative percentages mean
less elapsed time. The historical results below use their own baselines.

### Physical line endings and XML

A complete UTF-8 text token can use the same handling as a text slice.
When only a leading CRLF changes, borrowing from LF gives the exact
value. The parser still charges the raw length and preserves both input
bytes in the origin. A quota failure, an invalid terminator, recovery,
transcoding or an entity boundary must still follow its own rules.

The combined changes save seven allocation requests on buffered DocBook
(4,732 to 4,725), versus one on its LF copy. Peak live requested bytes
fall from 10,318 to 10,115 on the CRLF input. Both push and buffered
nested DTD make one fewer request and save 48 peak bytes each. The
separate 130 XML allocation controls show no increase in requests or
peak bytes. Seventy-two improve on at least one measure.

The XML driver rotates three builds and reverses their order over 12
rounds. Timings include drop. The event APIs include observation, and
the trees time observation separately. All observations matched.
The recheck doubles batches up to 10,000 iterations for DocBook, flat,
mixed and any case over 0.5% slower than either baseline.

Of 85 main medians, 40 improved over the checkpoint, with 36 within
1% either way. Against the earlier build, 60 improved. The owned tree
improved on 12 of 17 files. The largest drop in the main matrix was
13.06% on the tiny borrowed document. The comparison below includes
all five earlier losses and selected controls.

| API and file | vs earlier | vs checkpoint | Pairs won vs checkpoint | Longer run vs checkpoint |
| --- | ---: | ---: | ---: | ---: |
| Buffered DocBook | −3.72% | −4.74% | 11/12 | −5.18% |
| Buffered nested DTD | −3.88% | −4.43% | 12/12 | −4.68% |
| Reader mixed | −1.02% | −2.74% | 9/12 | −0.67% |
| Owned Unicode | −2.87% | −4.14% | 12/12 | −2.77% |
| Owned `parser_8c` | −2.26% | −2.42% | 9/12 | −3.06% |
| Owned namespaces | −0.83% | +5.77% | 2/12 | +6.01% |
| Borrowed nested DTD | +4.43% | +4.34% | 0/12 | +3.20% |
| Borrowed mixed | +0.41% | +1.31% | 5/12 | −0.41% |
| Reader flat | −0.02% | +0.44% | 3/12 | −1.41% |

The last column above uses nine selected three-build rechecks. The
longer results below use the separate two-build run. Against the earlier
baseline, four of the five previous losses reversed in the three-build
repeat. Reader mixed was +0.07%, winning six of twelve pairs.

In a separate buffered sweep, CRLF DocBook fell 4.30%, 5.05% and
4.93% at 7, 64 and 8,192 bytes respectively against the checkpoint.
It won all 36 pairs. The LF-only copy stayed within 0.65%. In another
run with longer batches, buffered DocBook fell 5.55%.

Of 46 selected two-build rechecks, 14 cost over 1% more. Owned
namespaces (+6.10%), buffered deep (+5.23%) and borrowed nested DTD
(+5.23%) were the largest. The namespace slowdown reproduced in a
separate screen from 128 through 8,192 repeated parents. Removing
the nested prefixed child or the repeated namespace declaration
brought the difference below 1% at 4,096 parents in that screen.
Neither changing the reservation estimate nor restoring two field
resolvers fixed the original shape.

Mixed content depends on the API. In the two-build recheck owned
mixed improved 3.60%, while borrowed mixed, Reader and buffered
stayed within 0.7%. Push took 1.59% more time. Reader mixed changed
sign across runs. Flat Reader was within 0.5% in both the main run
and the two-build repeat.

Of the 68 width and split controls, 28 stayed within 1% of the checkpoint,
27 were over 1% slower and 13 over 1% faster. Of 50 synthetic value
controls, 19 were over 1% slower and 9 over 1% faster. Eleven prefixed
fields cost 6.79% more in the first run, though the candidate still
won five pairs. Small sample differences deserve a fresh run.

In the separately linked immediate-drop driver, buffered DocBook
improved 8.32% but the LF copy cost 3.21% more. Owned namespaces
cost 2.45% more. An earlier candidate took 19.51% longer on borrowed
mixed content in that driver. Restarting the same executable on a
smaller mix reduced that difference to +0.94%. The final build gave
−0.28% in the full driver and +0.05% on the smaller mix. These runs
do not establish the cause of the outlier.

### SVG performance after the checkpoint

Twelve alternating pairs used the same 239 UTF-8 [SVG files](#public-svg-corpus).
Document, OwnedDocument and Reader take strings. TextReader takes bytes.
The geometric mean weights each file equally. The sum compares one parse
per file using the median for each. The request column sums calls across
the corpus in a separate allocation run.

| API | Geometric mean | Sum | Faster files | Requests before → after |
| --- | ---: | ---: | ---: | ---: |
| Document | −8.17% | −2.67% | 238 | 2,332 → 1,744 |
| OwnedDocument | −7.60% | −7.35% | 233 | 5,621 → 5,037 |
| Reader | −4.55% | −1.28% | 219 | 12,756 → 12,168 |
| TextReader | −0.89% | −0.36% | 159 | 10,581 → 10,130 |

All 956 combinations used fewer requests and fewer peak live bytes.
Of 107 initial slowdowns, 42 remained slower in 20 larger pairs.
Six exceeded 1% on repeat, five in TextReader and one in Reader.
The largest was +2.51% on TextReader for `regional-19`.

A fresh second pass over all 239 files gave geometric mean changes of
−9.13%, −7.77%, −5.88% and −1.07% in the same API order. The sums
changed by −2.84%, −7.44%, −2.50% and −0.44%. The Latin-1 file with
transcoding changed by −0.61%, winning six of twelve pairs. In 20
longer pairs against the earlier build all eight previously flagged
SVG cases improved, including the six over 1% in both previous builds.

### Distance to pugixml

The separate 12-round peer comparison rotates eight APIs. Each ratio
divides peer time by yaxml time. The [projection](#public-svg-corpus)
matches ordered names, attributes and coalesced text. It omits the
prolog, comments and processing instructions. Validation and ownership
contracts differ. RapidXML includes the mutable input copy and excludes
31 whitespace mismatches.

| Peer vs yaxml | Geometric mean | Ratio of sums | Faster for yaxml |
| --- | ---: | ---: | ---: |
| roxmltree 0.21.3 vs Document | 1.533× | 1.575× | 236/239 |
| quick-xml 0.42.0 NsReader vs Reader | 2.838× | 4.830× | 237/239 |
| pugixml 1.16 vs Document | 0.518× | 0.759× | 25/239 |
| Boost 1.90 RapidXML vs Document | 0.820× | 1.329× | 52/208 |

Across files, pugixml's geometric mean speed advantage narrowed from
2.19× to 1.93×. Its summed time was 1.746 ms against 2.301 ms for
yaxml. Below 1 KiB, Document took 13.66% less time than the checkpoint
by geometric mean, yet pugixml still won all 84 files. In the 1 to
8 KiB range, the difference in summed times was 299 µs, over half the
total gap. Yaxml won 21 of 26 files at least 32 KiB long. File source
and size vary together. Regional maps account for 21 of the 25 wins
overall. A useful follow-up would vary size within each source family.

### Navigation after the link change

A first version followed each owned link through a node view and then
recovered its ID. The XPath benchmark caught a 30.12% slowdown for
`count(//missing)` on a parsed tree and 26.26% on the edited tree.
The final implementation validates the originating handle and follows
the live link directly, skipping document type nodes. No change to
public handle validation was needed. Across ten process pairs with
seven batches per operation, the changes against the checkpoint were
+3.46% and −1.69%. The corresponding `count(//i)` measurements were
+1.81% and −1.50%. Both origin checks were within 1.1%.

### Which experiments survived

- Skipping the root URI cache still checks every URI. Later siblings
  can reuse the last short URI. Changing the attribute mask's length
  multiplier from 17 to 3 reduces potential collisions from 5,275 to
  984 in a lexical census of 9,795 SVG tags with two to ten fields.
  Exact comparisons still decide duplicates. The census estimates
  collisions. Actual comparison counts depend on the resolver path.
- Removing the attribute filter from short expanded-name lists cost
  38% on eight prefixed fields. Keeping two field resolvers did not
  recover owned namespace throughput. One implementation uses the two
  masks for qualification and normalization.
- A shared whole-input capacity estimate cost 13% on owned text. Scaling
  the same estimate from a prefix cost 43% on owned mixed content.
  The owned builder keeps its existing sample. Removing the borrowed
  sibling link cost 40% when checking each descendant's next sibling.
  All three changes were discarded.

The differential probes matched on 60,095 cases including 41,600 with
damaged input, limits, recovery and chunk splits. Run
`sh replay.sh /absolute/path/to/yaxml` in a fresh copy of the evidence
bundle for the parser benchmarks. It includes library patches, the
fixture manifest, the raw timing samples and the optional C++ commands.

## Value scanning and normalization

Both tag scanners now return the [same evidence about a quoted value](design.md).
Ordinary attributes need no second search for references or whitespace.
The normalizer skips long literal runs and consumes adjacent references
together. XML character validation screens 128 bytes at a time. Recovery
and error offsets share one iterator over invalid source ranges.

These results compare the build immediately before those changes with
the combined change, on arm64 macOS with Rust 1.97.0, default features
and thin LTO. Negative numbers mean less elapsed time. The benchmark
bundle contains the two library patches against `eaa832b3e`, raw times
and a replay script. Run `sh replay.sh /absolute/path/to/yaxml` in a
fresh copy of the bundle. Timings come from one machine.

### SVG results

Twelve paired rounds shuffled the [public corpus](#public-svg-corpus)
and alternated which build ran first. Document, OwnedDocument and Reader
received UTF-8 strings. TextReader received bytes. The first three columns
give geometric means of per-file time ratios. The sum compares the time
to parse each file once, using its median. The whitespace group contains
literal tabs or line breaks in attributes.

| API | 31 with whitespace | Other 208 | All 239 | Sum | Faster files |
| --- | ---: | ---: | ---: | ---: | ---: |
| Document | −24.29% | −4.21% | −7.08% | −10.62% | 197 |
| OwnedDocument | −21.61% | −2.66% | −5.35% | −7.87% | 158 |
| Reader | −25.99% | −5.08% | −8.10% | −10.40% | 227 |
| TextReader | −16.34% | −2.74% | −4.62% | −5.95% | 174 |

Borrowed tree time summed to 2.336 ms, down from 2.613 ms. All 31
whitespace files improved for Document and Reader. The ISO-8859-1
file measured separately with transcoding took 12.87 µs versus 12.88 µs.
Of 198 initial slowdowns across file and API combinations, 120 remained
slower in 20 more pairs with larger batches. Twenty-seven exceeded 1%.
The two above 2% were both borrowed trees, `emoji-01` (+3.13%, slower
in all 20 pairs) and `flags-07` (+2.83%, slower in 18).

A clean rebuild repeated the full run. Summed times fell 10.67% for
Document, 7.67% for OwnedDocument, 10.35% for Reader and 6.40% for
TextReader. Per-file rankings were less stable. Six cases were slower
by more than 1% in both longer rechecks. Owned trees accounted for five
of them (`icons-11`, `icons-14`, `icons-17`, `charts-03`, `spec-11`).
The sixth was Reader on `charts-03`. Neither of the two largest initial
losses cleared that threshold in both builds.

The cumulative comparison with `eaa832b3e` uses a separate driver.
Reader takes bytes in both builds because the original revision has
no `Reader::from_str`. Both tree APIs take strings and TextReader takes
bytes as above. All 956 per-file medians improved. The smallest change
was −4.87% on TextReader for `emoji-01`.

| API vs original | Geometric mean | Sum of medians |
| --- | ---: | ---: |
| Document | −29.24% | −35.36% |
| OwnedDocument | −28.92% | −33.77% |
| Reader | −25.97% | −32.36% |
| TextReader | −18.68% | −24.96% |

Recompiling the original driver and repeating all twelve pairs again
gave lower times on all 956 medians. Summed times fell 35.21%, 31.42%,
31.94% and 24.28% respectively. The owned result varied most between
runs, so use the range when estimating the overall improvement.

The peer run used twelve rounds and the projection checks described
[below](#public-svg-corpus). Ratios divide peer time by yaxml time.
The C++ parsers differ in output and validation. RapidXML includes
the mutable copy and excludes the 31 mismatched results.

| Peer vs yaxml | Geometric mean | Ratio of sums | Faster for yaxml |
| --- | ---: | ---: | ---: |
| roxmltree 0.21.3 vs Document | 1.43× | 1.54× | 236/239 |
| quick-xml 0.42.0 NsReader vs Reader | 2.69× | 4.77× | 236/239 |
| pugixml 1.16 vs Document | 0.46× | 0.74× | 24/239 |
| Boost 1.90 RapidXML vs Document | 0.75× | 1.30× | 42/208 |

Pugixml still led overall. Regional maps accounted for 21 of yaxml's
24 wins against it. RapidXML won on most matching files, while yaxml
spent less time in total on those 208 files.

### XML checks

Twelve rounds rotated three builds and reversed their order. Timings
include parsing and drop. Tree observation runs separately. Event APIs
include observation. All builds produced the same observations. Of 85
byte-input medians, 64 improved over the preceding build and 82 improved
over `eaa832b3e`. The exceptions against that original revision were
Reader text (+0.03%), PushParser text (+0.08%) and PushParser mixed
(+0.83%). The table compares with the preceding build.

| XML | Document | OwnedDocument | Reader | PushParser | BufferedReader |
| --- | ---: | ---: | ---: | ---: | ---: |
| Flat | −1.22% | −0.48% | −0.40% | −0.33% | −4.64% |
| Mixed | +2.28% | +0.55% | +1.28% | +1.86% | −9.24% |
| Normalized | −2.92% | −1.33% | −0.27% | −1.18% | −2.84% |
| Attributes | −5.91% | −3.21% | −1.98% | −1.93% | −1.72% |
| DocBook | −1.05% | −0.38% | −0.82% | −0.19% | +1.46% |

Longer batches rechecked 22 cases, including every slowdown above 0.5%,
every loss to the original revision and all flat, mixed and DocBook cases.
Borrowed mixed fell to +0.27% and buffered mixed held at −9.35%.
Five slowdowns exceeded 1% on repeat. Owned `parser_8c` (+1.80%),
owned Unicode (+1.65%) and buffered DocBook (+1.29%) lost all 12 pairs.
Reader mixed (+1.42%) and buffered nested DTD (+1.28%) lost ten each.

The rebuild improved 58 of 85 over the preceding build. Against the
starting revision 84 improved and buffered text was within 0.01%.
On the second longer run, owned Unicode (+2.09%), Reader mixed (+1.57%),
buffered DocBook (+1.30%) and buffered nested DTD (+1.18%) remained
above 1%. Owned `parser_8c` moved to +0.96% and PushParser mixed to +1.19%.

A separate 16-pair driver dropped trees immediately and passed each
event to `black_box` without the observation digest. Owned `parser_8c`
improved on bytes (−0.88%) and strings (−0.91%). Owned Unicode moved
by +0.44% and +0.09%. The owned results depend on the driver. Switching
between bytes and validated strings alone did not reverse their signs.
Reader mixed took 0.49% more on bytes. Replacing `&amp;` with five
literal bytes made the change −0.31%. Buffered nested DTD still cost
2.29% more. The clearest split was buffered DocBook. On the original
input with 9,141 CRs it took 1.64% more time. With CRLF converted to LF
it took 8.27% less. Each comparison uses identical input on both builds.
Measure physical line endings and chunk boundaries together next.

The new build improved 66 of 68 width, quoting, split and control cases
and 44 of 50 synthetic borrowed tree cases. Adjacent named references
fell 27.15%, numeric references 15.98% and 1 KiB literal paths 20.54%.
With 1 KiB gaps, references and line breaks each took about 53% less
time. Eight-byte gaps between references cost 2.64% more.

Testing 64-byte character checks in place of 128 helped small SVGs, but
owned `parser_8c` rose 4.26% and owned `index` rose 2.08% relative to
the retained build. Summed SVG time also rose for both trees. Keep the
128-byte screen. A ten-line reduction that replaced the block search
with a single enumerated loop helped owned Unicode by 2.60% in a
12-pair recheck. It also cost 5.54% on owned namespaces and 18.31% on
32 KiB runs between references, losing every pair on both. Keep the
existing shared search.

Differential checks matched on 60,095 cases. Allocation requests and
peak live requested bytes matched on 130 XML and 956 SVG cases. The
release drivers' code sections shrank by 14,028 bytes for XML and
18,068 for SVG. This pass removed 19 production lines and added a net
29 test lines, six of them under `src/`.

## Public SVG corpus

These initial measurements and the exploratory probe predate the
[combined changes](#value-scanning-and-normalization).

The SVG run sampled 24 distinct files at evenly spaced size ranks from
each of ten collections. The sample includes Feather, Simple Icons,
Twemoji, flag-icons, Mapsicon, svg-maps, Vega, the Rust book, Pro Git
and the W3C SVG working group. The benchmark bundle records archive
revisions, member paths and SHA-256 hashes in `manifest.tsv`. Run
`uv run --no-project restore.py` in the bundle to reconstruct the input.
One ISO-8859-1 example used `Transcoded` separately. The remaining 239
documents total 5,210,085 bytes. No rendering or external resources are
part of these timings.

On arm64 macOS with Rust 1.97.0 and thin LTO, ten alternating pairs
compared the pre-change library with `eaa832b3e`. The geometric mean elapsed
time per file fell 28.25% for borrowed trees, 23.90% for owned trees,
19.23% for byte Reader and 14.10% for TextReader. All 27 initial
per-file losses were Mapsicon outlines. Sixteen still had higher
medians in a longer 20-pair check. The largest was Reader on Senegal
at +2.80%, losing all 20 pairs.

Twelve rounds on UTF-8 strings compared each peer's median time with
yaxml's. Equal weighting gives a different answer from summing the time
to parse each file once. Ratios above one favor yaxml.

| Reference | Matched | Geometric mean | Ratio of sums |
| --- | ---: | ---: | ---: |
| roxmltree 0.21.3 vs Document | 239 | 1.32× | 1.37× |
| quick-xml 0.42.0 NsReader vs Reader | 239 | 2.50× | 4.31× |
| pugixml 1.16 vs Document | 239 | 0.42× | 0.67× |
| Boost 1.90 RapidXML vs Document | 208 | 0.72× | 1.21× |

The Rust peer checks use the harness projections. The C++ checks compare
ordered names, attribute values and coalesced text. They omit prolog,
comments and processing instructions. RapidXML includes the mutable copy.
Its 31 mismatches disappeared after replacing literal attribute whitespace
with spaces. Those modified inputs are excluded from the comparison.

In 2,276 borrowed DOM stack samples, value scanning accounted for about
23%, the tree loop including inlined work 21%, other start-tag scanning
13%, capacity estimation 9% and XML character checks 9%. The US counties
and world maps contributed 31% of summed parse time. Across the two book
collections, Vega and Feather, the tree loop alone reached 35%.

On the original 31 whitespace cases, a temporary `normalize_text` probe
used `memchr3` to skip literal runs in long attributes without references.
Borrowed medians fell on all 31 in two runs, with geometric mean reductions
of 23.57% and 24.14%. On the other 208, the first run rose 1.29% and
the repeat fell 0.56%. The probe remains outside the library. Recheck
short values, references, recovery and both tree owners before adopting
any change to that loop.

## TextReader and schema validation

The reference for this pass is [attribute reuse](#short-chunks-and-attribute-reuse).
These are changes in median elapsed time on arm64 macOS with Rust 1.97.0,
default features and thin LTO. Negative numbers mean less time. Runs rotated
the builds and reversed their order. Allocation counts include reallocations
and come from separate runs. This pass removed 149 lines under `src/`
and added 148 integration test lines.

### Reading without moving the current node

One deque holds the live prefix and up to four spare nodes. A forward read
can reload the same slot. Each TextReader case saved one allocation request
and 608 peak requested bytes. The table includes 18 rounds of four reads or stream
validations each. The schema accepts arbitrary attributes without assessing
their values. Counts in parentheses are faster pairs.

| Input | TextReader | Streaming XSD |
| --- | ---: | ---: |
| No attributes | −13.60% (18) | −2.43% (18) |
| One attribute | −12.73% (18) | −3.26% (17) |
| Two attributes | −11.62% (18) | −6.75% (18) |
| Eleven attributes | −2.95% (17) | −7.38% (18) |
| 128 attributes | −0.89% (14) | −6.29% (18) |
| Wide then small | −13.68% (18) | −3.36% (17) |
| Namespaces and references | −4.16% (17) | −5.51% (18) |
| Mixed content | −11.91% (18) | −2.76% (18) |

Against the build *before* attribute reuse, TextReader recovered the two
previous losses. Attribute-free documents took 7.70% less time and mixed
content 6.48% less. The 128-attribute case took 1.11% more. Flat input
went from 4,109 requests before reuse to 14 after reuse and now 13.

Twelve paired rounds also checked subtree output, counts, lengths and
digests. Group serialization took 1.25% less time, blank removal 8.16%
less, draining a buffered root 2.07% less, attribute navigation 3.49%
less, escaping 3.53% less and long text 22.51% less. The reader now
shares the serializer's escape tables.

### Validation and compilation

Each of twelve rounds contributed five related samples per case. Tree
measurements use prebuilt documents. Streaming includes parsing. The
second run compared only the preceding and final builds.

| Workload | Borrowed | Owned | Stream |
| --- | ---: | ---: | ---: |
| Tiny | −10.48% | −10.90% | −3.73% |
| Empty | −6.36% | +0.33% | −4.58% |
| Default | −7.21% | −1.21% | −4.49% |
| One string | −24.78% | −28.19% | −23.44% |
| Sixteen strings | −51.20% | −49.90% | −41.33% |
| Shadowed QName | −23.91% | −23.15% | −19.14% |
| IDs | −0.11% | +0.51% | −3.45% |
| Duplicate ID | +0.14% | +1.12% | −3.78% |
| Identity key | −5.10% | −4.01% | −7.05% |
| Wide then small | −3.08% | −0.05% | −4.26% |

On 240 elements with 16 string attributes, omitting unobserved values
reduced tree validation from 3,849 requests to 9. The initial rewrite
slowed borrowed QName validation by 5.01%. Searching the active namespace
stack removed 2,240 requests across 1,120 values and reversed that loss.
The identity matcher visits states in reverse order, so it can remove each
finished state immediately. This saved 751 requests on 750 keys. The
recheck confirmed the key gains across all three paths. Owned IDs and
duplicate IDs remained slower by 1.05% and 1.57% in the recheck.

Schema compilation exposed a different cost. A default with 512 QNames on
a declaration with 128 extra attributes took 136 µs before this pass.
Searching ancestors anew for every item took 668 µs. Loading bindings once
on first use took 138 µs. In a 24-round recheck, one QName took 2.29% less
time on a narrow declaration and 0.92% less on a wide one. Lists still
took 1.17% and 0.94% more respectively.

### Parser controls

The parser and tree benchmark executables had identical instruction
hashes across the final schema revisions. Two separate experiments
combined field readers or factored out prefix handling. Namespace Push
slowed by 8.5% and 3.4% in short screens. Neither change was retained.

Over eight rounds, 42 of 85 byte medians fell against the preceding build
and 78 moved by at most 1% either way. Borrowed `parser_8c` rose 1.51%
and 2.06% on recheck. Against `eaa832b3e`, 82 of 85 byte medians fell
and all 14 tree operations improved. With longer runs, borrowed DocBook,
borrowed mixed content and flat Reader took 47.80%, 14.77% and 15.17%
less time than the original respectively. All three won eight of eight
pairs. Reader and Push on long text remained 0.29% and 0.30% slower.
These figures describe the local samples, with no significance threshold.

## Short chunks and attribute reuse

The baseline here is [token delivery](#token-delivery). The earlier
[streaming counts](#streaming-counts-and-short-tags) build predates the
seven-byte mixed Push regression. Runs used the previous arm64 macOS
configuration, Rust 1.97.0, default features and thin LTO. Each change
compares median elapsed times including disposal. Counts in parentheses
are faster pairs. The order rotates in both directions. These local
measurements describe the indicated workloads.

### Where the short-chunk time went

The complete-token loop used to reject a window shorter than 32 bytes
*inside* an out-of-line function. Moving the check to the caller skips
the function even if the chunk could never use that loop. In the arm64
driver the remaining-length comparison and branch now precede argument
setup and the call. On seven-byte mixed Push the medians were 1,038 µs
before, 991 µs with just the check moved and 985 µs after integration.
Most of that improvement was present with the guard alone.

The delimiter scan also lost two mutable variables. A failed `>` already
interrupts a run of `-`, `]` or `?`. Looking at the last one or two
bytes before each candidate accounts for the previous chunk exactly
when that entire prefix consists of markers. A scalar loop, smaller
lookahead representations and forced outlining were screened separately.
None showed a consistent advantage across the controls. We kept the
existing lookahead and duplicate filter.

| 16 rounds | vs token delivery | vs streaming counts |
|---|---:|---:|
| Mixed Push, 1 B | −8.96% (16) | −8.12% (16) |
| Mixed Push, 7 B | −5.06% (16) | −2.63% (16) |
| Equal-length literal Push, 7 B | −4.01% (15) | −2.64% (16) |
| Flat Push, 7 B | −3.39% (16) | −3.08% (16) |
| Flat Push, 64 B | +2.17% (1) | +1.55% (6) |
| Mixed Push, 8 KiB | −1.44% (15) | −1.51% (14) |
| Mixed buffered, 1 B | −3.55% (15) | −3.26% (15) |
| Mixed buffered, 7 B | −0.86% (15) | −0.40% (15) |

The separate six-round run found −5.10% on seven-byte mixed Push
and +0.88% on 64-byte flat Push. Instrumented builds agreed across 88
cases on suffix searches, boundary counts, bytes copied to token storage,
bytes passed to stream validation and start-tag scan attempts. Both
token types remain 88 bytes. The parse driver's `__text` section grew
from 1,310,708 to 1,312,476 bytes. Library source grew by 31 lines,
leaving it 266 lines below `eaa832b3e`.

### Consumers that finish with an event

Public Reader and buffered pull still hand an attribute list to their
caller. The flat input made 4,097 and 4,100 allocation requests
respectively in both builds. Push made four. An internal consumer can
instead [borrow the event for one call](design.md#consuming-a-buffered-event).
The parser takes the emptied list back, and the validator also reuses
its own list of assessed attributes. Each new cache accepts up to 128
slots by capacity. Finally, `Run::Initial` can accept empty content
without materializing the matcher. Closing a frame borrows its run.

On 4,096 one-attribute items, each optimization removed roughly one
request per element from streaming XSD. The first reuse saves 4,095
requests, the second another 4,095, and lazy matching removes 4,097.
Flat TextReader shows why request counts alone are insufficient.

| Flat input | Requests | Peak requested bytes | Median µs |
|---|---:|---:|---:|
| TextReader before | 4,109 | 11,856 | 1,315 |
| TextReader after | 14 | 11,856 | 1,311 |
| Streaming XSD before | 12,296 | 11,184 | 1,505 |
| Reuse parser list | 8,201 | 11,184 | 1,458 |
| Reuse validator list too | 4,106 | 11,216 | 1,345 |
| Start matching on demand | 9 | 11,184 | 1,234 |

Timings use four operations per process, with separate allocation probes.
The no-attribute, one-attribute and two-attribute fixtures have equal
byte counts. The transition starts with 128 attributes and continues
with 4,095 small siblings. TextReader peak rose by 368 bytes on the
transition. The other TextReader peaks were unchanged.

| 16 rounds | TextReader | Streaming XSD |
|---|---:|---:|
| No attributes | +6.03% (1) | −5.47% (15) |
| One | −0.32% (9) | −17.99% (16) |
| Two | −1.00% (14) | −16.12% (16) |
| Eleven | −3.59% (16) | −20.22% (16) |
| 128 | +0.98% (3) | −5.16% (16) |
| Transition | +0.16% (7) | −17.51% (16) |
| Namespace and normalized values | −4.41% (15) | −11.34% (16) |
| Mixed | +4.40% (1) | +2.64% (9) |

A second 18-round comparison reproduced the TextReader losses on
attribute-free and mixed content at 6.25% and 5.39%. Forcing the scoped
consumer inline removed the call in the release driver and reduced
these losses to 4.19% and 3.81%. It also turned the streaming XSD
no-attribute improvement into a 5.37% loss and made mixed XSD 11.52%
slower. The delivered version leaves inlining to the compiler. Its
mixed XSD time fell 1.15% in that recheck, reversing the first result.

A separate ten-input XSD comparison on two prebuilt trees and a stream
improved 26 of 30 medians. Each of twelve processes per version emitted
five samples per case. With a declared string attribute, borrowed,
owned and streaming times fell 13.84%, 9.93% and 12.82%. A 1,024-field
element followed by 1,200 small siblings reduced stream requests from
2,431 to 32 with unchanged peak and 15.81% less time. Empty and
defaulted cases rose 3.58% and 2.47% on borrowed trees and 2.08% and
2.20% on streams. Both improved on owned trees.

### Checks against earlier builds

In eight rounds the new build won 82 of 85 medians over `eaa832b3e`,
including all 25 real-document cases. Borrowed DocBook fell 47.76%,
borrowed mixed content 14.42% and flat Reader 15.12%. The three small
losses persisted when doubling the repetitions. Reader on long text
rose 0.22%, buffered long text 0.49% and buffered DTD references 0.85%.
The 14 tree operations all beat the original revision.

Against token delivery, 31 of 85 byte medians fell, 54 rose and 73 were
within 1% in either direction. Six rose more than 1% and six fell more
than 1%. In twelve confirmation rounds, 8 KiB mixed Push fell 1.19%
(11 wins), yet still took 1.22% longer than the ten-field parser
(1 win). For the same chunks, Push namespaces rose 1.53%, normalized
Push rose 1.03% and buffered variable-width 11 rose 2.09% vs token
delivery. The last case still beat the ten-field parser by 20.24%.

Ten further rounds isolated the guard, then the delimiter scan, both
list caches and finally lazy matching. This covered the 26 increases
over 1% across the main, extra, confirmation and short-chunk comparisons,
the three losses against the original build and three controls. Nine
of the 26 remained over 1%. Seven-byte mixed Push improved 5.57%
(10 wins). Flat 64-byte Push regressed 1.17% (1 win). Push namespaces
rose 2.85% (0 wins), 3.81% vs guard plus delimiter scan and only
0.16% vs list reuse. The regression was already present before lazy
matching. Push does not call the XSD consumer on this workload, so
the timings alone cannot attribute that loss to validation. The
4.58% confirmation loss on owned alternating 128 did not repeat.
Variable-width 11 stayed slower on Push and buffered at both 64 B and
8 KiB, and on buffered at 7 B. Nested DTD and variable-width 32
remained slower on borrowed trees.

The separate [C++ comparison](#edited-xpath-and-c-comparisons) repeated
the string-input lifecycle including disposal and a fresh mutable copy
for RapidXML. The geometric mean elapsed-time ratios were 1.82× pugixml
on five real documents and 1.40× RapidXML on four. RapidXML again
differed on DocBook and the synthetic normalization case. For mixed
content, yaxml took 243 µs, pugixml 102 µs and RapidXML 116 µs.
For long text they took 55, 118 and 192 µs. The shared projection
omits some node kinds and the parsers differ on malformed input.

### Verification scope

The three differential probes agreed on 18,495 inputs. The full test
run with list reuse passed replay and structure comparisons with
libxml2 and retained 9,810 required XML conformance pairs. It also passed
the minimal and allocator feature suites. After lazy matching, the
default tests including ignored cases ran in two groups, alongside
doctests, targeted allocator tests, three Clippy configurations, the
release libxml2 schema suite and 5,000 random XSD comparisons including
streaming. A separate compile probe allowed returning a count from the
consumer and rejected a borrowed attribute value.

## Token delivery

This round compares the integrated parser with [streaming counts](#streaming-counts-and-short-tags),
the immediately preceding build. The ten-field parser predates continuation.
An additional comparison includes the [resumable parser](#resuming-wide-start-tags)
to check whether the losses introduced by streaming counts reversed.
All builds use default features, Rust 1.97.0 and thin LTO on arm64 macOS.

### What changed in the release build

After scanning a token, both tree builders moved it out of the option and
then borrowed it for the append. On this target that moved five 16-byte
blocks and one 8-byte word on every successful iteration, even for text.
Matching by reference lets both loops dispatch on the original slot.
The existing Reader path already does this. Both `PlainToken` and `Tag`
still occupy 88 bytes.

The complete-token scan now accepts either a replayed opening delimiter
or a fresh window. Stripping a fresh `<` gives both cases the same markup
suffix. The DTD specialization still yields control at a reference in
text. In the release driver both adoption paths now call `tag_close_counting`
directly for tags. The `__text` section grew from 1,302,812 to 1,310,708
bytes while the rounded `__TEXT` segment remained 1,507,328 bytes.
Library source grew by one line this round.

Instrumented copies agreed on suffix searches, total tag boundary
searches, token bytes appended, bytes entering validation and start tag
scan attempts for eleven inputs, two streaming APIs and four chunk sizes.
With 8 KiB chunks, both the mixed fixture and its equal-length literal
control sent 153 bytes through the push token buffer and 100,405 through
the buffered reader. For the Doxygen index the counts were 9,850 and
1,177,067. The buffered reader still copies each complete token.

### Selecting the implementation

Twenty variants were screened in groups against the same preceding
parser. A twelve-round repeat compared four finalists. Just borrowing the
tree token cut mixed DOM time by 6.2% but left buffered deep input
0.4% slower. Forcing both original helpers inline helped buffered deep
input by 3.8% while push deep took 2.9% longer. Running complete non-text
tokens through the strict slice scanner improved buffered mixed by 11.0%
but repeated delimiter work and recovered only 1.0% on buffered deep
input. The shared markup suffix improved buffered mixed by 4.1%, buffered
deep by 3.7% and push deep by 1.8% in that screen.

### What allocates

All 115 allocation and peak-byte measurements matched the previous
parser. A separate control kept the same byte count and 4,096 elements
with either ten spaces, ` a='value'` or ` a='' b=''` after each item name.
The last two columns compare 2,048 repetitions of mixed content with
`&amp;` or the five bytes `12345`. Each cell counts allocation requests
including reallocations on a warmed process.

| API | No fields | One | Two | Mixed | Literal |
|---|---:|---:|---:|---:|---:|
| Borrowed DOM | 2 | 3 | 3 | 2,050 | 2 |
| Owned DOM | 17 | 29 | 30 | 20 | 17 |
| Reader | 1 | 4,097 | 4,097 | 2,049 | 1 |
| Push | 3 | 4 | 4 | 6 | 3 |
| Buffered | 4 | 4,100 | 4,100 | 7 | 4 |

The two pull APIs return an event with its own attribute vector. The
first attribute costs one allocation per list. The second doubles the
space needed for a list but leaves the allocation count unchanged.
Push can reclaim the list after the callback returns. On mixed input
the borrowed DOM and slice Reader allocate once per replaced reference
in this fixture. The two streaming APIs add only three requests over
the literal control. This makes a single allocation-based explanation
for the mixed timings unlikely.

### Time against streaming counts

The main run rotated four builds for eight rounds on 17 byte inputs
and five APIs. Negative numbers indicate less time for parsing and
disposal. The two streaming APIs used 8 KiB chunks. Observation of a
finished tree was timed separately. Every comparison checked the
output first.

Against streaming counts, 63 of 85 medians fell. Of these, 34 fell
by more than 1%. Four rose by more than 1%. All 25 real-document
medians fell, 15 by more than 1%. Against `eaa832b3e`, 82 of 85 fell.
The three higher medians were long text on owned DOM (+0.19%), Reader
(+0.23%) and buffered input (+0.04%). Each split its eight pairs evenly.

| Byte input | DOM | Owned DOM | Reader | Push | Buffered |
|---|---:|---:|---:|---:|---:|
| tiny | -1.84% | +1.32% | -0.35% | +0.98% | +0.75% |
| flat | -5.52% | -2.64% | +0.07% | -0.67% | -2.57% |
| text | +0.92% | -1.53% | +0.30% | -0.29% | -0.23% |
| mixed | -8.29% | +1.08% | -0.08% | -0.49% | -3.77% |
| normalized | -2.42% | -0.03% | -0.02% | -0.66% | -1.93% |
| unicode | -3.22% | -0.79% | -0.69% | +0.27% | -1.56% |
| attributes | +0.27% | -0.92% | +0.06% | +0.03% | -0.28% |
| namespaces | -1.30% | +0.84% | -0.05% | +0.05% | -1.08% |
| deep | -3.09% | -5.61% | +0.94% | -1.11% | -3.85% |
| dtd | +0.88% | -0.26% | -0.18% | +0.57% | -0.49% |
| dtd-refs | +1.16% | -4.57% | +0.46% | +0.20% | -0.15% |
| dtd-nested | +2.25% | -1.16% | -0.76% | +0.47% | +0.16% |
| index | -5.76% | -2.65% | -0.80% | -0.37% | -3.56% |
| parser_8c | -2.11% | -3.61% | -0.30% | -0.44% | -1.58% |
| comps_0 | -5.70% | -2.66% | -0.26% | -0.46% | -1.25% |
| docbook | -2.00% | -2.97% | -2.08% | -1.34% | -0.70% |
| apache_pb | -1.46% | -2.08% | -0.27% | -0.29% | -0.65% |

### Rechecking recent losses

The twelve-round run rotated streaming counts, the ten-field parser
and the integrated build, doubling inner iterations. A win means
the integrated build took less time in that pair. Large outliers
occurred on the index and deep inputs. Medians describe this run
on one machine.

| Case | vs streaming counts | Wins | vs ten-field | Wins |
|---|---:|---:|---:|---:|
| Flat DOM | -6.02% | 12 | -11.01% | 12 |
| Flat owned DOM | -3.46% | 12 | -7.15% | 12 |
| Flat Reader | -0.49% | 7 | -8.36% | 12 |
| Borrowed DocBook | -3.72% | 12 | -6.96% | 12 |
| Mixed DOM | -6.15% | 12 | -6.23% | 12 |
| Mixed owned DOM | -2.60% | 10 | -1.51% | 10 |
| Mixed Reader | +0.62% | 5 | -2.57% | 10 |
| Mixed push | -0.59% | 7 | +1.16% | 3 |
| Mixed buffered | -3.64% | 12 | -0.65% | 8 |
| Buffered deep | -3.77% | 11 | -1.96% | 9 |
| Buffered index | -3.97% | 10 | -0.09% | 7 |
| Buffered comps_0 | -0.76% | 8 | +0.23% | 6 |
| Buffered alternating 128 | -1.47% | 8 | -5.57% | 12 |
| Buffered variable 11 | -1.75% | 9 | -20.56% | 12 |

Eight more rounds included the resumable build immediately before
streaming counts. Against that build, deep buffered input fell 1.15%
(6 wins), the buffered index fell 1.04% (7), mixed buffered fell 2.13%
(8) and borrowed mixed DOM fell 4.41% (7). Owned mixed fell only 0.26%
(5). Buffered comps_0 was within 0.10% (5). Mixed push was still 2.51%
slower (1). Its literal control was also 1.62% slower (1), even though
it had no references. The slowdown extends beyond entity replacement.

In a separate 16-round check, all three long-text losses reversed
against the original revision, each winning 11 pairs. Against streaming
counts the higher main medians on nested DTD, DTD references, tiny
owned DOM and mixed owned DOM also reversed. These changes of direction
are a reason to keep those cases in the benchmark.

**Short chunks remain a loss.** With seven-byte feeds, mixed push took
4.21% longer than streaming counts (1 win in 16) and 2.17% longer than
the tree-borrow change alone (4 wins). The literal control rose 2.07%
against streaming counts. Buffered mixed rose 1.94% at seven bytes
but fell 1.77% at 64 and 3.03% at 8 KiB. Both complete-window shortcuts
require 32 bytes. The seven-byte cases never use the new scan, and the
counters agree on 100,405 appended and validated bytes. Compare code
layout and incremental dispatch before changing delimiter recognition.

The three differential probes matched on 18,495 inputs. The pinned
libxml2 replay and structure suites reported no disagreements and XML
conformance retained all 9,810 required pairs.

### Edited XPath and C++ comparisons

The general tree driver doubles its batch until it takes at least 2 ms.
For `self::a` this puts the switch between 32,768 and 65,536 calls at
61.04 ns. The edited query measured 63.76 ns in the integrated binary,
62.52 ns with streaming counts and 62.53 ns in the ten-field binary.
The earlier 57.17 ns ten-field result did not repeat.

A separate executable checked the same result before and after timing,
with independent processes for parsed and edited trees. Each process
warmed one batch and measured seven. The table gives medians over twelve
rotated process medians, in ns per edited query. The gap did not
reproduce with equal work. This does not establish calibration as the
only cause. No XPath source changed.

| Calls per batch | Ten-field | Streaming counts | Integrated |
|---|---:|---:|---:|
| 32,768 | 61.187 | 60.966 | 61.141 |
| 65,536 | 62.231 | 62.486 | 62.197 |

For the separate UTF-8 comparison, `Document::parse` received a string,
pugixml 1.16 used `load_buffer` and Boost 1.90 RapidXML received a fresh
mutable copy inside each measurement. All times include destruction.
Across five real files the geometric mean of the yaxml/pugixml ratios
was 1.81. Against RapidXML it was 1.34 across four. RapidXML differed
on DocBook line endings and on the synthetic normalization case. Both
were excluded from its comparisons. The tree check compares ordered
names and attribute values and coalesces text and CDATA. It omits the
prolog, comments and processing instructions. Namespace diagnostics
and malformed-input behavior still differ.

| UTF-8 DOM, median µs | yaxml | pugixml | RapidXML |
|---|---:|---:|---:|
| Doxygen index | 1,513.37 | 805.43 | 1,102.50 |
| parser_8c | 811.03 | 397.03 | 576.51 |
| comps_0 | 1,211.85 | 675.97 | 887.27 |
| DocBook | 544.70 | 312.99 | mismatch |
| Apache SVG | 205.42 | 127.52 | 170.22 |
| Mixed | 248.44 | 102.82 | 118.21 |
| Long text | 56.69 | 120.13 | 199.64 |

## Streaming counts and short tags

This round compares four builds on arm64 macOS using Rust 1.97.0,
default features and thin LTO. The ten-field build predates continuation.
The [resumable parser](#resuming-wide-start-tags) immediately precedes
this change. The original revision is `eaa832b3e`.

### Where the work went

Neither the one-attribute flat fixture nor the namespace fixture reaches
the eleventh field. In the resumable build the ARM64 code after
`Tag::scan` moved the table twice in each tree builder and three times
in Reader. The scanner now checks limits before returning the final
`PlainToken` directly. Reader borrows that result in place. Prefixed
elements with no fields and an immediate close also skip the table.
Both `Tag` and `PlainToken` remain 88 bytes. The release driver's
`__TEXT` segment remains 1,507,328 bytes.

The tokenizer already visits each closing quote. It now preserves the
number of closed pairs on whole-token adoption and across chunk splits.
A counted window can use the complete token's boundary and reserve up
to 128 attributes. A malformed suffix still goes through the grammar,
even if it has no quotes. Ordinary input slices still need a delimiter
search when the inline table fills.

The following counts come from separately instrumented copies of both
builds. They measure calls to the suffix search with 8 KiB chunks.

| Input | Buffered before | Buffered after | Push before | Push after |
|---|---:|---:|---:|---:|
| Eleven variable-length fields | 1,489 | 0 | 1,491 | 1,443 |
| 128 fields with alternating quotes | 128 | 0 | 173 | 123 |

With 1, 7 and 64 byte chunks, the new build made zero suffix searches
on both inputs in both modes. Across five files, four chunk sizes and
two APIs, bytes copied to the token buffer, bytes entering stream
validation and start-tag scan attempts were unchanged. This change
eliminates repeated boundary work on already complete tokens. Push can
still try a short window before finishing a split token.

The two builds agreed on 18,495 differential inputs. The pinned libxml2
replay and structure checks reported zero disagreements and all 9,810
required XML conformance pairs passed. All 115 allocation comparisons
matched in both request count and peak requested bytes. In particular,
buffered parsing of the alternating 128-field file still made 139
requests with a peak of 23,354 bytes. A prior boundary-only trial
needed 651 requests. Four production files added 136 lines and removed
67. The three internal test files grew by 48 lines net.

### Trial selection

Returning the token directly and borrowing it in Reader both helped
flat input. Dropping the short-list duplicate filter slowed the eight
qualified attribute control by 32–34%. Moving value scanning out of
line made the 128-field DOM control about 5% slower than the ten-field
build, giving up a double-digit improvement. Both trials were rejected.
Skipping an empty count update reduced a slowdown on deep buffered
input from 11.2% to 4.8% in the four-round selection run.

### Eight-round comparison

All four builds rotated through every process position twice. The byte
timings include destruction and streaming event consumption, excluding
traversal of a completed tree. Push and buffered input use 8 KiB chunks.
The table compares median elapsed time with the resumable parser.
Negative means faster. Of 85 medians, **59 fell and 26 rose**. Forty
fell by more than 1% and fourteen rose by more than 1%. Against the
ten-field build 54 improved. Against the original revision 81 improved,
including 24 of 25 real-file results.

| Input | DOM | Owned DOM | Reader | Push | Buffered |
|---|---:|---:|---:|---:|---:|
| tiny | -0.66% | -0.84% | -2.72% | +1.70% | -1.27% |
| flat | -8.32% | -6.26% | -11.58% | -5.97% | +1.26% |
| text | -0.83% | -0.01% | +0.01% | -0.63% | +0.27% |
| mixed | +3.13% | +3.03% | -2.04% | +3.06% | +0.95% |
| normalized | -5.21% | -3.53% | -5.62% | -1.31% | +0.63% |
| unicode | -6.02% | -3.26% | -1.80% | -1.61% | -0.53% |
| attributes | -3.15% | +0.49% | -0.68% | -0.97% | -1.25% |
| namespaces | -13.58% | -8.85% | -10.34% | -7.33% | -3.36% |
| deep | +1.22% | +0.37% | -0.66% | -0.12% | +1.80% |
| dtd | -1.77% | -1.13% | -1.25% | +1.19% | +1.61% |
| dtd-refs | -0.64% | -1.27% | +0.50% | +0.77% | +0.07% |
| dtd-nested | -2.12% | -0.17% | -0.39% | -0.62% | +0.14% |
| index | -2.46% | -2.84% | -4.30% | -0.18% | +3.16% |
| parser_8c | -0.80% | -1.41% | -2.09% | +0.90% | +2.08% |
| comps_0 | -1.76% | +2.74% | -2.09% | +1.90% | +0.93% |
| docbook | -3.24% | -2.64% | -1.37% | -0.70% | -0.30% |
| apache_pb | -7.90% | -2.94% | -1.26% | +2.07% | -0.55% |

A separate six-round comparison used 1, 7, 64 and 8,192 byte chunks
on 128 fields with alternating quotes per element. Buffered time fell 6.6%, 10.1%,
13.2% and 11.3% respectively against the resumable parser. Push time
fell 5.6%, 6.7%, 11.7% and 6.2%. Every pair favored the new parser.

### Rechecking the tradeoffs

Twelve additional rounds with double the inner iterations gave the
following changes. The first three rows won all twelve pairs against
both baselines. Paired results include outliers, so the medians and
individual wins are more informative than any single run.

| Input | Versus resumable | Versus ten-field |
|---|---:|---:|
| Flat Reader | -10.57% | -8.18% |
| Flat borrowed DOM | -9.90% | -6.58% |
| Owned namespaces | -9.33% | -0.95% |
| Buffered alternating 128 | -13.29% | -3.76% |
| Push alternating 128 | -7.24% | -2.54% |
| Buffered variable 11 | -2.76% | -19.45% |
| Borrowed DocBook | -5.25% | -5.32% |
| Mixed borrowed DOM | +3.03% | -0.19% |
| Mixed owned DOM | +2.47% | -0.74% |
| Mixed push | +2.81% | +3.60% |
| Mixed buffered | +0.87% | +2.41% |
| Flat buffered | +1.28% | +2.17% |

Buffered variable 11 had risen 3.0% in the shorter run. The direction
reversed in ten of twelve new pairs. The edited XPath `self::a` query
still took 61.86 ns, compared with 62.71 ns in the resumable build and
57.17 ns in the ten-field build. No XPath source changed.

An eight-round recheck of additional losses found higher buffered times
for deep input (+4.85%) and the Doxygen index (+3.64%) against the
resumable build in every pair. Against the original revision, the long
text losses reversed, while mixed push (+1.56%) and buffered comps_0
(+0.48%) remained slower. Both mixed content and buffered delivery
need further work.

On validated UTF-8 input the geometric mean of the per-file ratios
was **1.88× pugixml's time** over five real files and **1.45× RapidXML's
time** over four matching real files. The [peer settings](#current-c-comparison)
include C++ copies and disposal. RapidXML's DocBook result differs
at a carriage return. Validation and namespace semantics differ across
the three libraries.

## Resuming wide start tags

The previous [ten-field parser](#start-tags-across-the-eight-field-boundary)
discarded its table at the eleventh field. This version keeps the table
and resumes in the general grammar at the end of the tenth value. The
remaining delimiter search starts in the suffix. The parser still needs
a complete token before staging any attributes. An incomplete window,
a wide DTD tag or a spelling the prefix scanner cannot recognize still
uses the established fallback.

### What changed in the parser

`Fields::Complete` carries an exact count. `Fields::Continue` carries
only a bounded reservation hint. Consider ten valid fields followed by
` broken/>`. There are no more quote pairs, yet the suffix must be read
to diagnose the missing equals sign. A late namespace declaration can
also bind an earlier field. The parser stages fields in their destination
in source order, then resolves the element and the current slice of
attributes together. No event is delivered in between.

For 9–64 unprefixed, ordinary fields, distinct bits in a name filter
prove that a table lookup is unnecessary. Each bit mixes the last byte
with 17 times the byte length. A prefix, `xmlns` or a collision sends
the list through full resolution. In particular, `a` and `xR` share a
bit. The tests check both a valid collision and a real duplicate.

The prefix table and temporary token stayed at 60 and 88 bytes
respectively. The arm64 release driver's Mach-O `__TEXT` segment grew
from 1,474,560 to 1,507,328 bytes. Three production files added 186 lines
and removed 77. The total under `src/` is 367 lines below `eaa832b3e`.
The two internal test files grew by 45 lines net.

### Space and correctness checks

Of 105 allocation comparisons, 12 used fewer allocations, none used
more, and 20 had a lower peak. The borrowed DOM saved one allocation
and 880 peak bytes on eleven fields. On the standard 128-field input
it saved one allocation and 10,240 peak bytes. Owned SVG needed three
fewer allocations and 720 more peak bytes, the only peak increase.

All 9,360 existing comparisons, 5,616 field and Unicode cases and 3,519
additional continuation cases matched the previous build. The latter
compare Reader, both tree owners, push and buffered input on each case.
They cover quota errors, malformed and truncated suffixes, late namespace
declarations, DTD defaults, recovery and splits around UTF-8 boundaries.
The pinned libxml2 replay and structural checks had zero disagreements.
All 9,810 required XML conformance pairs passed.

### The ten-to-eleven transition

These UTF-8 inputs have exactly 15,840 child attributes in 403,943 bytes.
Changing the number of fields changes the number of elements. Shorter
markup is offset with longer values, each 18 or 19 bytes. Alternating
quotes changes only the delimiters. Qualified names replace an underscore
with a colon and use the binding on the root. Values below are median
build and disposal times in µs over all 24 execution orders.

| Fields per element | Previous | Resumed | pugixml | RapidXML |
|---|---:|---:|---:|---:|
| Single 8 | 428.0 | 437.1 | 206.0 | 295.2 |
| Single 9 | 421.0 | 428.7 | 204.0 | 291.8 |
| Single 10 | 413.4 | 421.9 | 202.8 | 288.4 |
| Single 11 | 731.1 | 426.4 | 201.9 | 286.1 |
| Alternating 8 | 425.1 | 438.7 | 216.3 | 288.3 |
| Alternating 9 | 420.6 | 430.9 | 213.5 | 284.4 |
| Alternating 10 | 412.9 | 422.7 | 211.8 | 281.3 |
| Alternating 11 | 998.5 | 427.3 | 210.5 | 279.0 |
| Qualified 8 | 601.1 | 612.4 | 206.2 | 294.6 |
| Qualified 9 | 647.2 | 651.5 | 207.4 | 293.5 |
| Qualified 10 | 627.5 | 631.7 | 202.6 | 287.6 |
| Qualified 11 | 915.5 | 648.3 | 201.1 | 286.0 |

With single quotes, the cost of moving from ten to eleven fields fell
from **76.8% to 1.1%**. With alternating quotes it fell from **141.8%
to 1.1%**. With qualified names it fell from **45.9% to 2.6%**.
At eleven fields the parser saved 41.7%, 57.2% and 29.2% respectively.
Part of the smaller jump comes from a slower ten-field result, up 2.0%,
2.4% and 0.7%. On the same inputs at eleven fields, the other two parsers
still take less time.

A separate ten-pair byte test varied value lengths and held total field
count near 16,384. At eleven fields DOM time fell 43.6%, owned DOM
35.7%, Reader 15.2%, push 17.4% and buffered input 17.8%. The DOM
improvement persisted at 16, 32, 64, 128 and 129 fields (36.6%, 18.4%,
14.4%, 11.5% and 8.9%). An additional eighteen pairs put the eleven-field
gain at 42.8%, but nine and ten fields lost 2.3% and 4.0%.

### Incremental and cumulative results

The following changes are relative to the preceding ten-field parser,
using Rust 1.97.0 default features and thin LTO on arm64 macOS.
Twelve alternating pairs include disposal and event consumption and
exclude traversal of the finished tree. Push and buffered use 8 KiB
chunks. Negative is faster. **32 of 85 medians fell and 53 rose** before
rounding. Fourteen fell by more than 1% and twenty rose by more than 1%.
The standard attribute fixture has 128 fields.

| Input | DOM | Owned DOM | Reader | Push | Buffered |
|---|---:|---:|---:|---:|---:|
| tiny | -0.3% | +0.2% | +1.3% | +0.4% | +0.6% |
| flat | +3.0% | +1.9% | +3.6% | +0.4% | -0.4% |
| text | -0.2% | +0.6% | +0.0% | -1.3% | +0.7% |
| mixed | -2.5% | -3.3% | -0.2% | -0.4% | +1.6% |
| normalized | +1.9% | +0.8% | +0.1% | +1.1% | -0.3% |
| unicode | +1.6% | +0.6% | +0.4% | +1.0% | +0.7% |
| attributes | -12.1% | -5.2% | -3.3% | -4.3% | -6.3% |
| namespaces | +1.7% | +8.1% | -1.7% | -0.9% | +1.9% |
| deep | -2.5% | +0.9% | -0.3% | -0.8% | +0.1% |
| dtd | -0.3% | -0.6% | -2.4% | +2.4% | +0.9% |
| dtd-refs | -1.7% | +0.0% | +0.3% | +0.3% | +1.5% |
| dtd-nested | -0.6% | +2.0% | +0.3% | -0.4% | +1.5% |
| index | +0.2% | +0.1% | +0.7% | -0.1% | -0.1% |
| parser_8c | -0.6% | -1.9% | +0.6% | +0.8% | +0.5% |
| comps_0 | -1.7% | +0.8% | +0.2% | -0.1% | +0.5% |
| docbook | +1.1% | +0.7% | +1.3% | +0.3% | +0.5% |
| apache_pb | +1.9% | +2.6% | +0.2% | -0.7% | +0.0% |

A recheck used the original, previous and current builds in all six orders
twice. Owned namespaces (+9.4%), flat Reader (+4.0%) and flat DOM (+3.3%)
lost every pair in both runs. Borrowed mixed content improved 2.4% in
the recheck. The edited XPath `self::a` query rose from 58.1 to 62.9 ns
in four pairs and from 57.1 to 62.8 ns in twelve more. No XPath source
changed. The cause of this sensitivity to unrelated changes is unresolved.

Compared with `eaa832b3e`, **81 of 85 medians improved** over six
alternating pairs, including all 25 real-file and API combinations.
Borrowed DocBook took 43.2% less time, mixed borrowed DOM 11.8% less,
mixed owned DOM 31.5% less and flat Reader 4.1% less. The four losses
were Reader, push and buffered long text and buffered DTD references.
In eighteen extra pairs these changed by +0.69%, −0.20%, +0.33% and
+1.06% respectively. Each won 8–10 of 18 pairs. There is no consistent
winner on these four cases.

### Why keep the suffix scan for buffered input?

An additional 128-field fixture alternates single and double quotes.
Borrowed DOM time fell 10.4%, owned DOM 5.4% and Reader 2.5%, while
push rose 4.5% and buffered input rose 10.1%. On a complete token
the scanner rediscovers the closing delimiter to count quoted values.
With both quote styles present it has to follow individual pairs.

Two trials passed the known boundary through a runtime argument or a
constant parameter. In twelve rotated rounds they brought the buffered
change from +11.3% to −2.1% and −1.5% respectively, and push from +3.1%
to −2.9% for both. But they reserved space for only ten attributes.
Buffered allocations rose from 139 to 651 and peak requested bytes from
23,354 to 25,914 on that file. At eleven fields allocations rose from
1,500 to 2,989. Push recycled the storage and its counts stayed flat.
On the standard attribute fixture the buffered saving shrank from 5.9%
to 3.1%. Both trials were rejected.

Three other trials changed how the prefix reached the general parser.
Moving the tag reader out of line, specializing the continuation and
using an optional hint still cost 14.4%, 10.4% and 11.0% on owned
namespaces and 4.5%, 3.1% and 3.2% on flat Reader against the previous
build. These trials do not establish the cause of the short-tag losses.

### UTF-8 peer timings for the continuation build

On the five real files yaxml took **1.95× pugixml's time**. On the four
matching RapidXML files yaxml took **1.50× RapidXML's time**. These are
geometric means of the per-file median time ratios. Construction alone
gave 1.88× and 1.44×. The results use the [same peer configuration](#current-c-comparison)
as the preceding round, including the C++ input copies. They measure
different validation and namespace semantics. RapidXML still returned
a different character for DocBook and normalized XML, so these cells
are excluded. The timings include disposal and omit traversal.

| UTF-8 input | yaxml (µs) | pugixml 1.16 (µs) | RapidXML (µs) |
|---|---:|---:|---:|
| Doxygen index | 1,613 | 764 | 1,036 |
| Doxygen parser | 835 | 390 | 530 |
| comps_0 | 1,260 | 649 | 779 |
| DocBook | 581 | 307 | — |
| Apache SVG | 215 | 125 | 168 |
| Wide attributes | 379 | 147 | 286 |
| Namespaces | 690 | 140 | 271 |
| Long text | 55 | 119 | 196 |

Compare builds using the paired timings above. Independent runs of the
peers vary enough to move the ratios even when yaxml's elapsed time falls.

## Start tags across the eight-field boundary

This round begins after the [qualified-name and attribute changes](#qualified-names-wide-tags-and-dtd-references).
The four source files remove 76 lines and add 60. The three test files
add 42 lines net. That leaves the
library 476 lines smaller than `eaa832b3e`. The release driver's
`__TEXT` segment remains 1,474,560 bytes on arm64 macOS.

### What caused the discontinuity

Previously, a ninth attribute discarded eight scanned fields. The
general tokenizer then searched their quote pairs one at a time before
trying its bulk count. The general parser built a separate attribute
list and switched duplicate checks from the small filter to hashing.
Meanwhile, on the eight-field side, the filter tested only length. Names
such as `a0` through `a7` sent every field after the first into a linear
comparison with earlier fields.

In separate short screens, moving quote counting to the beginning saved
23% on the nine-field DOM case. Mixing the last byte into the length
filter saved 35% on eight fields. Replaying only the suffix after eight
cut nine-field time in half but raised variable-length 128-field time by 26%.
A bounded replay still raised time by 16% on seventeen. These trials
overlap and their gains cannot be added.

The selected layout retains three 16-bit offsets per field, for the
name, equals sign and closing quote. Ten fields fit the same grammar
regardless of namespace or normalization work. Both masks cover all ten
positions. The table has 60 bytes of offsets. The temporary token grows from 72 to 88 bytes on this target. This
change adds no storage to a retained node or attribute.

Why stop at ten? In a six-run screen of the same code at four capacities,
twelve raised owned mixed content and flat Reader time by 6% each. A
compact 72-byte version that reconstructed the name start lost 5% on
flat DOM and 7% on SVG, confirmed in a three-way recheck. Packing
sixteen fields into byte lengths made a single 256-byte value 89%
slower and a 256-byte name 153% slower. Full offsets keep the
same window limit for names, separators and values.

A block scanner for mixed quotes saved 26% on short one-byte values
but lost 68% on 126-byte values in the initial trial. The general
tokenizer keeps its matching-quote scan for mixed or ambiguous inputs.
The contiguous grammar accepts both quote styles independently.

### Allocation and behavior checks

Across 45 existing and 60 additional allocation cases, five reduced
allocation counts, ten reduced peak requested bytes and none
increased either metric. On the nine-field fixture the borrowing DOM
went from seven allocations to six and the peak fell by 720 bytes.
Reader allocation counts were unchanged. Two differential runs against
the preceding release build matched 9,360 existing and 5,616 additional
observations. They include Unicode and OLD10, recovery, long names and
separator runs, duplicate diagnostics, quoted delimiters and byte limits.

### Holding field count and byte length constant

The variable-length sweep from the previous round holds the total
attribute count near 16,384. It varies element count, attribute names,
value lengths and file size. A second sweep uses exactly 15,840 child
attributes in 403,943 bytes for each input. Removing an empty element
frees four bytes, distributed across the first values, so values are
18 or 19 bytes. One root binding appears in every file. Alternating
quotes changes only the delimiters. Qualified names replace the
underscore in each name with a colon and use the root binding.

Each number is median µs to build and dispose of a UTF-8 tree
over all 24 execution orders. The same peer settings and result checks
apply as in the [C++ comparison](#current-c-comparison).

| Quote style or name, fields | Previous | Current | pugixml | RapidXML |
|---|---:|---:|---:|---:|
| Single 8 | 669 | 434 | 207 | 306 |
| Single 9 | 1023 | 430 | 206 | 294 |
| Single 10 | 960 | 422 | 210 | 292 |
| Single 11 | 898 | 748 | 203 | 288 |
| Alternating 8 | 682 | 436 | 222 | 302 |
| Alternating 9 | 1035 | 440 | 220 | 298 |
| Alternating 10 | 996 | 430 | 218 | 291 |
| Alternating 11 | 987 | 1030 | 216 | 283 |
| Qualified 8 | 880 | 625 | 212 | 311 |
| Qualified 9 | 1213 | 661 | 206 | 302 |
| Qualified 10 | 1126 | 632 | 210 | 291 |
| Qualified 11 | 1069 | 929 | 203 | 297 |

With uniform quotes, nine fields previously cost 53% more than eight.
They now cost 0.8% less. At nine fields, total time fell 58% with one
quote style, 57% with alternating quotes and 45% with qualified names.
The discontinuity **moved to eleven**. Time there rose 77% over ten
with uniform quotes and 140% with alternating quotes. At eleven,
alternating quotes also lost 4.4% to the preceding build. The C++
parsers show no similar discontinuity. This identifies a cost in our
speculative scan and restart strategy. A larger table cannot remove it.

On the original variable-length UTF-8 fixtures, eight and nine fields
went from 639 and 1,009 µs to 410 and 400 µs. In a separate ten-pair
byte run, nine-field time fell 57.8% for DOM, 51.7% for owned DOM,
27.5% for Reader, 27.9% for push and 28.0% for buffered input. At 128
fields the borrowed DOM changed by less than 1% with both uniform
and alternating quotes.

Eighteen extra pairs confirmed a separate loss on tags with a single
long value. The borrowed DOM took 4.4% more time for 255 bytes, 4.5%
more for 256 and 7.2% more for 4,096. A 256-byte separator changed
by −0.6%. Alternating quotes on sixteen fields cost 3.3% more. These
are incremental changes from the previous build.

### Incremental change on byte inputs

The table compares the ten-field build with the immediately preceding
eight-field build on arm64 macOS. Both use Rust 1.97.0, default features,
thin LTO, the same fixtures and identical drivers. Twelve alternating
pairs include disposal and event consumption, and exclude DOM traversal.
Push and buffered input use 8 KiB chunks. Negative is faster.

**36 of 85 medians fell and 49 rose** before rounding. Of these,
18 fell by more than 1% and 25 rose by more than 1%. The standard
attribute fixture has 128 fields. The nine-field gains are separate.

| Input | DOM | Owned DOM | Reader | Push | Buffered |
|---|---:|---:|---:|---:|---:|
| tiny | +2.0% | +1.2% | +2.6% | +0.3% | +0.2% |
| flat | +0.2% | +0.6% | +3.4% | +0.9% | +1.0% |
| text | +0.8% | -1.3% | +0.1% | +0.7% | -0.0% |
| mixed | -0.4% | +1.3% | +1.8% | -2.3% | -0.2% |
| normalized | -0.8% | +0.2% | +0.4% | -0.0% | +3.2% |
| unicode | -2.1% | -3.0% | -0.5% | -2.1% | -1.0% |
| attributes | -5.0% | -3.7% | -2.1% | -1.3% | +0.1% |
| namespaces | -0.6% | -5.6% | +1.3% | +0.6% | -0.6% |
| deep | +0.6% | +0.9% | +0.7% | -1.7% | -0.7% |
| dtd | -1.0% | +1.0% | +2.5% | -0.4% | +2.2% |
| dtd-refs | +2.4% | +0.8% | +4.1% | +1.6% | -0.4% |
| dtd-nested | -0.7% | -0.4% | +1.1% | -0.6% | -0.0% |
| index | +2.3% | +0.6% | -2.1% | +2.1% | -1.4% |
| parser_8c | +0.6% | +2.4% | -3.3% | -1.8% | +0.9% |
| comps_0 | +2.7% | -1.2% | +0.3% | -0.1% | +1.8% |
| docbook | +0.3% | +0.7% | +2.0% | +1.4% | +1.2% |
| apache_pb | +0.5% | +3.2% | -0.6% | +1.1% | -4.9% |

A second run rotated the original, preceding and current builds through
all six orders twice. Relative to the preceding build, the Unicode
improvements held for both trees (−3.9%, −3.2%). Owned namespaces won
24 of 24 pairs across the two runs. In the second run **flat Reader
rose 4.0%, Reader DTD references 2.2% and buffered normalized input
3.0%**. Each lost all twelve pairs. The Doxygen index and comps_0
also took 1.6% and 1.9% longer on the borrowed DOM. A separate six-pair
chunk check found flat push up 3.2% at 8 KiB and 0.1% at one byte.
These workloads need a follow-up. The larger token is a candidate
explanation, but the capacity screens do not show a consistent
relationship between token size and elapsed time.

### Full redesign and repeat checks

Against `eaa832b3e`, six alternating pairs showed **81 of 85 byte
medians lower**, including all 25 real-file results. Borrowed DocBook
fell 43.9%, borrowed mixed content 7.9%, owned mixed content 32.0%
and flat Reader 8.0%. The three-build recheck found 43.2%, 10.1%,
29.5% and 7.1% respectively. The four increases were all long text.
In eighteen extra pairs the changes for owned DOM, Reader, push and
buffered input were −0.78%, −0.08%, +0.06% and +0.13%. Reader DTD
references won all eighteen pairs against the original.

The separate edited `self::a` regression from the preceding round
reversed, from 66.0 to 58.8 ns in four pairs and 62.7 to 56.8 ns
in twelve more. Every pair in the longer run improved. The XPath
source did not change. Treat this result as sensitive to the build.

### Current C++ comparison

With a UTF-8 string, yaxml took **1.93× pugixml's time** on five real
documents and **1.41× RapidXML's time** on the four matching files.
These are geometric means of per-file median time ratios. Counting
only construction gives 1.85× and 1.35×. Even free destruction would
leave most of the gap.

| UTF-8 input | yaxml (µs) | pugixml 1.16 (µs) | RapidXML (µs) |
|---|---:|---:|---:|
| Doxygen index | 1,673 | 808 | 1,138 |
| Doxygen parser | 856 | 405 | 592 |
| comps_0 | 1,321 | 673 | 875 |
| DocBook | 585 | 314 | — |
| Apache SVG | 216 | 127 | 176 |
| Long text | 56 | 126 | 201 |
| Namespaces | 691 | 143 | 276 |
| Same length with prefixes and declarations replaced | 393 | 140 | 277 |

The table includes construction and disposal. Each engine runs twelve
times with all six orders repeated twice. The C++ calls include a
mutable copy. pugixml uses `parse_full | parse_ws_pcdata`, and Boost
1.90's RapidXML uses `parse_full | parse_no_element_values`. The check
covers lexical names, ordered attributes, nesting and coalesced text.
It omits comments, processing instructions and the prolog. RapidXML
retained CR on DocBook and normalized XML. Neither enters a matched
ratio. The C++ parsers also accept some duplicates and invalid
characters that yaxml rejects. The prefix control shows the cost of
the qualified path in this workload. It cannot isolate URI lookup
from the other work triggered by a qualified name.

## Qualified names, wide tags and DTD references

This round starts from the [parser experiments](#parser-experiments).
The three production files add 110 lines and remove 120, bringing the
net reduction under `src/` to 460 lines from `eaa832b3e`. The release
driver's Mach-O `__TEXT` segment grew from 1,458,176 to 1,474,560 bytes.
Heap allocation counts and peak requested bytes matched the previous
build in all 45 measured cases. A 9,360-case differential run matched
Reader events, origins, positions, tree observations, errors and limits.

### Byte input compared with the previous parser

Twelve alternating pairs on arm64 macOS use identical drivers, fixtures,
Rust 1.97.0 default features and thin LTO. Values are median elapsed time
changes, including disposal, excluding tree traversal and including
event consumption. Push and buffered input use 8 KiB chunks. Negative is
faster. All observations matched. **67 of 85 medians fell.** Wide
attributes won 60 of 60 pairs. DTD references won 48 of 48 across the
two trees, Reader and push. Buffered DTD references and namespaces
changed by less than 1% in both this run and the three-build recheck.

| Input | DOM | Owned DOM | Reader | Push | Buffered |
|---|---:|---:|---:|---:|---:|
| tiny | -0.4% | -1.0% | -1.4% | -1.1% | -0.1% |
| flat | +0.6% | -3.2% | -3.9% | -3.7% | -0.1% |
| text | -0.1% | +0.0% | -0.2% | -0.2% | -0.0% |
| mixed | -1.0% | -3.4% | +0.3% | -0.5% | -0.8% |
| normalized | +0.6% | -0.2% | -2.1% | -1.9% | +0.0% |
| unicode | +2.5% | +1.4% | -0.7% | -0.3% | +0.1% |
| attributes | -36.8% | -29.6% | -17.5% | -16.0% | -14.4% |
| namespaces | -2.3% | -3.2% | -6.0% | -1.4% | +0.0% |
| deep | -3.4% | -6.0% | +0.3% | -1.8% | +1.8% |
| dtd | -2.8% | -0.6% | -1.2% | -1.9% | -0.8% |
| dtd-refs | -18.9% | -19.4% | -13.5% | -13.2% | -0.5% |
| dtd-nested | -1.4% | -2.4% | -2.0% | -2.5% | -1.7% |
| index | +0.8% | -0.8% | -2.7% | -0.7% | +1.0% |
| parser_8c | -0.8% | -0.1% | -4.2% | -2.0% | +0.7% |
| comps_0 | +1.8% | -0.3% | -1.8% | -1.4% | -0.1% |
| docbook | +1.1% | -2.0% | -0.1% | -0.4% | +0.7% |
| apache_pb | -0.6% | -0.2% | -1.0% | -0.0% | +0.5% |

The recheck used all six execution orders of original, previous and final
twice. Relative to the previous parser, Unicode DOM took 2.64% longer
and owned Unicode 2.62% longer. They still beat the original by 29.27%
and 24.85%. DOM on comps_0 and DocBook took 0.86% and 0.66% longer
than the previous build in the recheck. In a separate six-pair chunk
check, flat one-byte push and buffered time fell 1.5% and 2.1%.
Mixed seven-byte chunks fell 0.5% and 1.7% respectively.

### Full redesign against eaa832b3e

In six alternating pairs **82 of 85 medians improved**, including all 25
real document and API combinations. DOM DocBook took 42.3% less time,
mixed DOM 8.1% less, mixed owned DOM 31.5% less and flat Reader 9.8%
less. The three-build recheck put DOM DocBook at −43.7%, mixed DOM at
−10.6% and flat Reader at −9.7%. The table includes all three losses
in the six-pair run and two previously sensitive cases.

| Input | Six pairs | Eighteen extra pairs | Wins in extra pairs |
|---|---:|---:|---:|
| Reader DTD references | −12.7% | −12.3% | 18/18 |
| Owned tiny | −4.4% | −3.8% | 17/18 |
| Reader long text | +0.1% | −0.2% | 10/18 |
| Push mixed | +1.2% | −1.0% | 13/18 |
| Buffered long text | +0.5% | +0.4% | 9/18 |

The separate tree driver also exposed a repeatable loss **against the
preceding build**. Evaluating `self::a` on the edited tree rose from
57.7 to 64.7 ns in four pairs and 57.2 to 62.9 ns in twelve more.
All twelve process medians moved in the same direction. The original
revision took 33.8 µs. The parsed-tree query and the other twelve
tree measurements were within 1% of the previous build in the longer
run. No XPath code changed in this round. The cause is unresolved.

### What changed

The wide synthetic workload spends a large fraction of its time finding
the end of a tag before reading the fields. In six rounds, changing just
the tokenizer reduced DOM time by 35.4% on the standard
128-attribute fixture and 31.3% on varied lengths. Alternating quote
styles eliminated that gain. The tokenizer makes a single probe at the ninth
opening quote. It can count the remaining pairs in bulk when one kind of
quote occurs before the next `>` and the count is even. The scalar
differential test covers both quotes, every replacement byte, 34 padding
lengths and partial windows.

A separate publication path for ordinary attributes performed well on
some wide tags. It required a second way to construct attributes or
an extra flag through the general grammar. The integrated version keeps
one publication path. For 9–128 attributes it probes the duplicate table
while resolving each name. Recording a collision and reporting it are
distinct. Reporting immediately can reorder recovery diagnostics. The
new Reader tests run on both sides of the sorting threshold.

Resolving an element and an attribute separately cut namespace time in
the first screen but increased flat owned time about 7% in two runs.
Carrying an extra prefix length inside each field also slowed flat
owned input and limited the fast grammar to 255-byte attribute names.
The shared lookup returns the binding URI together with its identity.
An absent binding needs a different diagnostic at each call site.

For physical DTD text such as ` and &b;`, the previous scanner saw
`&`, discarded its progress and sent the whole text run to the controller.
The controller found the same boundary before consuming the reference.
A complete ASCII name and semicolon, excluding predefined names, now
prove the end of short text. The controller still owns expansion, limits
and diagnostics. The isolated change cut Reader time on the reference
fixture by 11.3% against the original in six rounds. A nested reference
without the same physical text prefix showed no comparable gain.

### UTF-8 trees against C++ parsers

The same peer setup as in the [previous comparison](#c-comparison-after-the-parser-experiments)
uses Rust 1.97.0 on arm64 macOS, pugixml 1.16 and Boost 1.90's RapidXML.
Twelve runs per engine rotate all six orders twice. The C++ timings include
the mutable input copy. The Rust parser takes `&str`. All totals include
disposal. The preflight compares ordered lexical names, attributes, nesting
and coalesced text. It omits comments, processing instructions and prolog.
It does not establish equal namespace handling, validation or resource
limits. RapidXML preserved CR where yaxml normalized it in DocBook and
the normalization case. Those cells are excluded from ratios.

| Input | yaxml µs | pugixml µs | RapidXML µs | yaxml / pugixml | yaxml / RapidXML |
|---|---:|---:|---:|---:|---:|
| index | 1643.12 | 800.78 | 1100.07 | 2.05× | 1.49× |
| parser_8c | 835.78 | 396.92 | 542.57 | 2.11× | 1.54× |
| comps_0 | 1325.66 | 682.81 | 830.83 | 1.94× | 1.60× |
| docbook | 585.26 | 312.39 | — | 1.87× | Infinity× |
| apache_pb | 217.47 | 127.70 | 170.47 | 1.70× | 1.28× |
| flat | 286.88 | 133.54 | 183.86 | 2.15× | 1.56× |
| mixed | 257.00 | 103.75 | 118.23 | 2.48× | 2.17× |
| normalized | 740.35 | 224.92 | — | 3.29× | Infinity× |
| namespaces | 691.41 | 142.66 | 276.62 | 4.85× | 2.50× |
| unicode | 569.15 | 121.64 | 207.92 | 4.68× | 2.74× |
| attributes | 473.04 | 148.85 | 290.14 | 3.18× | 1.63× |
| text | 56.17 | 120.58 | 198.98 | 0.47× | 0.28× |
| docbookLF | 544.76 | 263.20 | 337.05 | 2.07× | 1.62× |
| unqualified | 405.44 | 146.37 | 277.65 | 2.77× | 1.46× |
| literal | 355.21 | 119.58 | 172.70 | 2.97× | 2.06× |

The geometric mean of the time ratios on the real files was 1.93×
pugixml (five matches) and 1.47× RapidXML (four). The largest gain was
on wide attributes, a synthetic workload. It moved from 4.96× to 3.18×
pugixml and from 2.56× to 1.63× RapidXML across separate benchmark runs.
On the qualified workload, replacing declarations and prefixes with
ordinary names of equal length reduced yaxml time from 691 to 405 µs.
Both C++ parsers moved less than 3%. The 286 µs difference covers
declaration handling, scope changes, expanded-name checks and different
scanner paths. It cannot be assigned entirely to the cost of a lookup.
Even the unqualified case took 2.77× pugixml time.

### Where the wide-tag gain stops

A second UTF-8 run rotated both yaxml builds and both C++ engines
through all 24 orders. The generated width sweep uses about 16,384
attributes per file and changes the number of elements to fit. Varying
values have lengths from 0 to 36 bytes. The two 128-field variable
cases differ only in quote style. Times include disposal, in µs.

| Input | Previous | Final | pugixml | RapidXML |
|---|---:|---:|---:|---:|
| Standard 128 | 715.77 | 452.64 | 147.21 | 283.22 |
| Variable 8 | 636.54 | 631.09 | 201.80 | 351.72 |
| Variable 9 | 1006.08 | 1004.11 | 199.18 | 341.85 |
| Variable 16 | 890.81 | 770.91 | 201.27 | 324.22 |
| Variable 64 | 785.86 | 531.80 | 202.24 | 328.10 |
| Variable 128 | 757.93 | 499.11 | 200.61 | 323.20 |
| Alternating 128 | 768.32 | 755.01 | 210.07 | 332.23 |
| Variable 129 | 900.39 | 638.06 | 204.31 | 333.52 |
| Qualified 64 | 1002.64 | 755.02 | 213.61 | 345.58 |
| Namespace declarations | 695.74 | 671.55 | 138.87 | 267.55 |
| Unqualified control | 402.24 | 389.86 | 139.44 | 273.47 |
| Unicode | 541.94 | 558.40 | 117.53 | 206.90 |

Nine fields still cost 59% more than eight at roughly constant total
field count. That transition loses the small tag representation and
changes duplicate handling. At 129 the sorted fallback replaces hashing.
The quote count helps when there is enough uniform input beyond the
eighth value. In ten byte-input pairs variable 128 fell 33.1% on DOM,
14.3% on Reader, 26.7% on owned DOM, 13.3% on push and 10.6% on
buffered. Alternating quotes changed DOM by +0.7% and Reader by −0.2%.
The 3.5% namespace improvement in this four-engine run is close to the
3.1% on its unqualified control. These results show little evidence
that the extra cost specific to namespaces has been removed.

## Parser experiments

This round starts at the end of the first M6 follow-up, the
424-line reduction described below. The production changes touch
`parser.rs`, `parser/plain.rs` and `owned.rs`. They remove another 26
lines in total. The arm64 macOS release parse driver's `__TEXT` segment
fell from 1,490,944 to 1,458,176 bytes.

### Full redesign against the original revision

Six alternating pairs against `eaa832b3e` put **81 of 85 medians
below the original**, including every real document on all five APIs.
DocBook DOM fell 43.9%, mixed DOM 11.9% and flat Reader 6.7%. In a
separate twelve-round comparison the same cases fell 44.2%, 10.6% and
5.6%. These measurements use byte inputs and include destruction.

| Cases rechecked against the original | Six pairs | Eighteen more pairs | Wins in the extra pairs |
|---|---:|---:|---:|
| Tiny owned | −1.8% | −2.9% | 15/18 |
| Owned long text | +0.4% | −1.3% | 12/18 |
| Push long text | +0.3% | +0.4% | 8/18 |
| Buffered long text | +0.1% | −0.4% | 12/18 |
| Reader with DTD references | +0.9% | +2.0% | 2/18 |

Forcing either Reader boundary inline did not close the reference gap.
Across eight rounds against the original, the integrated build took
1.3% longer, inlining `read_session` took 3.0% longer and inlining
`read_general` took 1.4% longer. Inlining the session did help both
trees on DTD inputs. Neither variant improved flat Reader compared
with the integrated build. The [next round](#qualified-names-wide-tags-and-dtd-references) resolved the Reader loss.

### Byte input compared with the preceding build

The same default features, Rust 1.97.0, thin LTO, fixtures and drivers
were used for both builds. Twelve alternating pairs include disposal,
exclude tree traversal and include consuming events in the stream APIs.
All observations matched. Push and buffered input used 8 KiB chunks.
Negative means less time. 62 of 85 medians fell. One very small change
rounds to −0.0%. Across wide attributes, DocBook and Apache SVG, the
five APIs won 173 of 180 pairs.

| Input | DOM | Owned DOM | Reader | Push | Buffered |
|---|---:|---:|---:|---:|---:|
| tiny | -3.8% | -2.6% | -2.7% | -1.0% | +1.3% |
| flat | -3.9% | +1.8% | -2.1% | +2.2% | -0.2% |
| text | -0.6% | -0.4% | +0.1% | -0.1% | +0.2% |
| mixed | +2.5% | -10.6% | +1.7% | -0.2% | -0.5% |
| normalized | +1.2% | -15.0% | -0.2% | +1.2% | -0.6% |
| unicode | -15.3% | -12.7% | -1.2% | -0.8% | +0.2% |
| attributes | -7.4% | -7.1% | -5.1% | -5.1% | -5.9% |
| namespaces | -5.9% | +0.1% | -0.8% | -0.0% | +0.1% |
| deep | -2.1% | -3.3% | -2.1% | +1.6% | -0.2% |
| dtd | +3.1% | +3.1% | -0.5% | +0.2% | -0.5% |
| dtd-refs | -0.6% | +0.5% | -0.9% | -0.1% | +1.0% |
| dtd-nested | -0.3% | +1.0% | +1.3% | -0.3% | -0.4% |
| index | -8.3% | -5.1% | -2.2% | -4.1% | -0.7% |
| parser_8c | -4.3% | -0.4% | -3.3% | -1.2% | +0.2% |
| comps_0 | -0.3% | +1.7% | -0.4% | -0.4% | +1.2% |
| docbook | -19.9% | -13.3% | -3.9% | -2.7% | -0.5% |
| apache_pb | -20.0% | -16.9% | -5.4% | -5.5% | -3.3% |

The recheck used twelve rounds, rotating three builds through all six
orderings twice. Against the previous build, DTD DOM lost 11 of 12
rounds (+2.84%), normalized DOM lost 10 (+2.46%) and normalized push
lost all 12 (+1.85%). Flat push was +1.76% and mixed DOM +0.97%,
with mixed DOM winning half the rounds. Flat owned was +0.48%.
The owned DTD and nested DTD medians were +1.49% and +2.61%.
In six separate pairs, flat push with 64-byte chunks was +1.5% and
lost every pair. At one byte it was −0.2% with four wins. Small changes
and individual outliers on this shared machine warrant caution.

### C++ comparison after the parser experiments

Times below are median microseconds per document for construction and
disposal together. Twelve processes per parser per file ran all six
orderings twice. Each process warmed up once. File reads and output
checks were outside the clock. The Rust driver used `Document::parse`
on a UTF-8 string. Both C++ drivers included their input copy. The
[earlier comparison](#comparison-with-other-parsers) describes the flags
and the lexical projection. The projection omits processing instructions,
comments and the prolog. Neither C++ parser resolves namespaces or
performs all of yaxml's validation. Both accepted duplicate attributes,
an unknown entity and a U+0001 character in separate checks.

| Input | yaxml | pugixml 1.16 | Boost 1.90 RapidXML |
|---|---:|---:|---:|
| Doxygen index | 1,731 | 826 | 1,170 |
| Doxygen parser | 897 | 397 | 602 |
| comps_0 | 1,300 | 673 | 850 |
| DocBook | 594 | 312 | mismatch |
| Apache SVG | 222 | 128 | 170 |
| Flat | 293 | 134 | 186 |
| Mixed | 263 | 106 | 121 |
| Normalized | 749 | 226 | mismatch |
| Namespaces | 732 | 146 | 282 |
| Unicode | 561 | 128 | 217 |
| 128 attributes | 739 | 149 | 288 |
| Long text | 56 | 118 | 196 |

Across five real documents the geometric mean of yaxml time divided
by pugixml time was **1.98×**. It was **1.45×** against RapidXML on
four. RapidXML retained CR where normalized text required LF or a space,
so DocBook and normalized XML were excluded from its ratios. Construction
alone gave **1.89×** and **1.39×**. Disposal accounts for a small part
of the gap.

Replacing declarations and prefixes with equal-length ordinary names
reduced yaxml time from 732 to 422 µs. Replacing normalization triggers
with equal-length literal bytes took it from 749 to 334 µs. The same
controls moved pugixml from 146 to 144 µs and 226 to 117 µs. The first
comparison changes the semantics of the names. It estimates the work
associated with qualification on this input, including its effect on
scanner dispatch. It does not isolate a single lookup routine.

### Which changes survived

- Finding the first interesting byte directly in a 16-byte mask avoided
  a second scalar scan of the matching block. In six screening rounds
  the isolated change cut DocBook DOM time by 8%, the Doxygen index by
  8.8% and Apache SVG by 17%. Flat DOM changed by +0.2%. Keeping one
  generic loop for literal and deferred fields added 8.4% on flat DOM
  and 7.3% on flat Reader. Moving a uniqueness proof into the scanner
  still added 3.4% on flat Reader. Both experiments were dropped.
- The parser keeps the namespace enum. Assigning each URI the stack slot
  of its first live declaration removes reference counts. Both maps
  are built together when needed. Skipping resolution of a matched tree
  close before the first owned URI saved 12% on Unicode DOM in isolation.
  A smaller integer identity and rewritten lookup lost 8.9% there.
- Two lists of scratch keys became one for more than 128 attributes.
  A counted tag can reserve up to 128 attributes, previously 64.
  This can reserve more space up front for malformed XML.
  One Reader pass over the 128-attribute fixture went from 257 allocator
  calls to 129 at the same peak of 11,264 requested bytes.
- Reusing temporary strings after copying into the owned tree cut
  allocation and reallocation calls. The first version also slowed flat
  owned XML by 14.8%. The integrated version checks the scanner's
  normalization mask and keeps the recycling loop out of line. A
  borrowed document can retain the strings for its public views.

| Owned tree | Calls before | Calls after | Peak requested bytes before | After |
|---|---:|---:|---:|---:|
| Mixed | 2,065 | 20 | 3,091,248 | 3,091,408 |
| Normalized | 8,222 | 34 | 3,416,536 | 3,416,692 |
| Doxygen parser | 255 | 107 | 6,814,615 | 6,814,723 |
| comps_0 | 62 | 39 | 16,461,840 | 16,462,198 |
| Flat | 29 | 29 | 3,346,016 | 3,346,016 |

These are separate single-parse allocation counts. The gains concern
allocation frequency. Retaining scratch slightly raises the peak on
some inputs. The same 9,360 generated inputs gave matching digests of
Reader events, origins, positions, diagnostics and selected tree views
before and after. Cases crossed the attribute and namespace thresholds
under strict parsing, recovery, CDATA joining and four byte budgets.

## Typed parser and tree changes

The follow-up to M6 uses the same baseline `eaa832b3e`, arm64 macOS,
Rust 1.97.0 and default features. The library and drivers were built
before timing. Both builds used the same fixtures, flags, limits and
release drivers with thin LTO. We ran 12 alternating process pairs per
cell and required equal observations. The five real files also appear
in the [peer comparison](#comparison-with-other-parsers).

**All three priority cases won all 12 pairs and all 12 additional
three-build rounds.** The first comparison uses matched byte inputs.
The additional rounds rotate the original, M6 and final builds.

| Case | Original | Current | Time change | Range across pairs | M6 vs original in recheck | Current vs original in recheck |
|---|---:|---:|---:|---:|---:|---:|
| DocBook DOM | 1,112 µs | 778 µs | −30.0% | −32.0 to −28.2% | +3.7% | −30.1% |
| Mixed DOM | 329 µs | 289 µs | −12.2% | −19.1 to −5.1% | +2.7% | −10.7% |
| Flat Reader | 772 µs | 735 µs | −4.7% | −6.9 to −3.3% | +3.3% | −6.0% |

### Byte inputs after M6

Time per document including disposal, relative to the original.
Negative is faster. Tree traversal is timed separately. Streaming includes
consuming and hashing each event. Push and buffered use 8 KiB chunks.
Use the counts as a description of this run. Close outcomes can change sign.

| Input | DOM | Owned DOM | Reader | Push | Buffered |
|---|---:|---:|---:|---:|---:|
| tiny | -7.3% | +0.8% | -4.9% | -0.6% | -2.3% |
| flat | -13.9% | -16.6% | -4.7% | -10.1% | -2.8% |
| text | -2.1% | +0.0% | -0.1% | -0.7% | -0.2% |
| mixed | -12.2% | -20.6% | -3.1% | -1.8% | -1.0% |
| normalized | -16.4% | -13.7% | -5.9% | -12.8% | -5.7% |
| unicode | -17.4% | -16.2% | -6.9% | -6.5% | -2.8% |
| attributes | -0.1% | -2.2% | -0.2% | +0.5% | -0.6% |
| namespaces | -7.0% | -14.9% | -1.2% | -2.8% | -0.9% |
| deep | -20.3% | -33.9% | -16.4% | -12.3% | -8.5% |
| dtd | -15.6% | -10.3% | -2.6% | -6.6% | -6.0% |
| dtd-refs | -10.3% | -6.6% | +1.0% | -10.3% | -1.5% |
| dtd-nested | -24.0% | -11.0% | -1.5% | -12.8% | -5.8% |
| index | -11.0% | -15.8% | -5.4% | -3.8% | -4.6% |
| parser_8c | -11.6% | -19.1% | -7.4% | -7.0% | -2.1% |
| comps_0 | -13.5% | -31.2% | -8.2% | -6.8% | -4.7% |
| docbook | -30.0% | -32.5% | -17.0% | -8.9% | -3.0% |
| apache_pb | -2.6% | -8.1% | +0.1% | -1.4% | -1.5% |

80 of 85 medians improved. In another 12 rounds, using all permutations
of three builds twice, tiny owned documents lost 9 times (+2.27% at
the median) and Reader on DTD references lost 10 times (+1.88%).
Those two cells also lost 9 pairs each in the main run. The other three
positive medians were inconclusive. Owned long text, Reader on Apache
SVG and push on wide attributes came in at −1.95%, +0.32% and −0.53%
on recheck. The tiny owned difference in the main run was about 4 ns.
The DTD-reference change removes a copy but did not recover the last
part of the Reader regression.

Chunk size still matters. In six further pairs, 1-byte flat input was
−5.0% buffered and +1.0% push. At 64 bytes it was −4.9% and −5.5%.
With 7-byte mixed input, buffered was +0.7% and push +2.5%. All three
slower chunk medians had individual pairs in both directions.
The 12 XPath medians improved in four alternating pairs. Origin walks
fell 45.0% on input nodes and 87.9% on replacement nodes.

### What changed the result

- In a ten-round isolation trial, forcing only the DOM text append into its
  caller reduced mixed-content time from 335 to 309 µs and DocBook from
  1,186 to 1,093 µs against M6. Moving only the outer reader call out of
  line gave 340 and 1,179 µs. The literal control replaces `&amp;` with
  five ordinary bytes. A gain there survives removing reference decoding.
- The DocBook input has 9,141 CRLF pairs. For a plain token starting with
  CRLF and requiring no other changes, its normalized value is the input
  starting one byte later. Borrowing that suffix preserves the event span
  and budget. In a separate run replacing all CRLFs with LF, the large
  gain mostly disappeared. Across one parse of the original document,
  the borrowed DOM requested 9,144 allocations or reallocations at M6 and
  7 here. Owned DOM fell from 9,172 to 35 and Reader from 13,857 to 4,720.
  The peak live requested bytes for borrowed DOM fell from 2,108,161 to
  2,012,435. On flat and mixed inputs the allocation counts stayed equal.
- Removing attributes from flat XML flipped the M6 Reader change from
  slower to faster. The long-lived names in the stack now borrow a
  source slice or record a single offset into a shared string. Retention
  is selected by two zero-sized policies. On this build `nm -C` found
  two implementations of `Events::tag` instead of 22. No frame has a
  destructor. A change in symbol count alone cannot explain elapsed time.
- Complete, unchanged DTD replacement text reuses the plain resolver.
  Forcing all replacement tokens through the scanner for complete physical
  tags made Reader slower on references. Keep the general replacement rules
  for markup, changed values and diagnostics.
- Schema compilation borrows facet values and caches fixed names.
  The separate schema builder probe counted 6,411 → 3,851 allocation
  calls for 256 defaulted attributes and 16,916 → 6,415 for 256 constrained
  decimal types. Peak live requested bytes were unchanged at 329,052 for
  the attributes and fell from 1,122,892 to 1,093,820 for decimals. These
  numbers exclude validation and say nothing about elapsed time.
- A tag with only unprefixed attributes used to run namespace logic
  whenever a value needed normalization. Specialize the same field loop
  on the scanner's mask. Element prefixes still resolve, and duplicate
  attributes still fail after normalization. An isolated run with fixed
  numeric radices alone left normalized owned input 2.3% slower than
  the original. Adding this specialization made it 13.7% faster.
- A physical reference entirely in the current window lends its spelling.
  Coordinator and catalog references still use scratch. This reduced
  push time on the reference-heavy case by a further four percentage
  points in isolation, with smaller effects on Reader.

On macOS the release driver's `__TEXT` segment went from 1,687,552
bytes at M6 to 1,490,944. Whole-process retired instructions against
the original fell 24.0% on DocBook DOM, 6.5% on mixed DOM and 4.0% on
flat Reader. They also fell 0.6% on tiny owned input and 3.6% on Reader
with DTD references, despite the timing losses. These separate counter
runs include process setup, observation and disposal. Four paired
peak RSS measurements on 250,000 empty elements and 50,000 references
gave −0.2% and −4.1% for borrowed DOM, −7.6% and −7.3% for owned DOM.

### Comparison with other parsers

Five real documents are the two Doxygen files (`index`, `parser_8c`),
`comps_0`, DocBook and the Apache SVG. The wider set adds nine synthetic
fixtures. Each ratio is the geometric mean of **peer time divided by
yaxml time** on matching inputs, with equal weight per file. Above one
favors yaxml. The two input types use different drivers and observations.
All runs include destruction and exclude disk I/O.

| Operation | Peer | All matched | yaxml wins | Real files | yaxml wins |
|---|---|---:|---:|---:|---:|
| UTF-8 reader | quick-xml 0.42.0 NsReader | 1.509× | 13/14 | 1.890× | 5/5 |
| UTF-8 borrowed tree | roxmltree 0.21.3 | 1.844× | 13/14 | 1.578× | 5/5 |
| Byte reader | libxml2 2.15.4 | 2.242× | 14/14 | 2.198× | 5/5 |
| Byte DOM | libxml2 2.15.4 | 3.214× | 14/14 | 3.329× | 5/5 |
| UTF-8 tree | pugixml 1.16 | 0.364× | 1/14 | 0.455× | 0/5 |
| UTF-8 tree | Boost 1.90 RapidXML | 0.579× | 1/12 | 0.655× | 0/4 |

The [Rust driver](../harness/peers/src/main.rs) used `--str`, four
processes and twelve measured batches per API per input per process.
The reader loop resolves names, visits attributes and decodes values.
It checks element and attribute counts, while the tree check compares
expanded element names, ordinary attributes and concatenated text.
The match is workload-specific. A tokenizer skipping attributes has a
different cost. On long text quick-xml took 37.1 µs and yaxml 46.2 µs.
On Unicode roxmltree took 621 µs and yaxml 683 µs. On DocBook the
respective reader times were 1.430 ms and 0.789 ms, and tree times
were 1.611 ms and 0.743 ms.

The byte comparison uses the matched driver below with six alternating
pairs, including event observations on both readers. Tree traversal and
the result hash are checked separately from construction and drop.
The C++ comparison uses Clang C++17 `-O3 -DNDEBUG` and six batches per
file, with the input copy inside the timed loop. The Rust tree column
for these ratios comes from the Rust driver. The C++ preflight checks
ordered lexical element and attribute names, attribute values, nesting
and coalesced text including CDATA. It ignores prolog, comments and PIs.
[The pugixml loader](https://pugixml.org/docs/manual.html) used
`parse_full | parse_ws_pcdata` and an explicit UTF-8 encoding.
[Boost RapidXML](https://www.boost.org/doc/libs/latest/doc/html/property_tree/parsers.html)
used `parse_full | parse_no_element_values` on a mutable copy. Its
normalized text and DocBook projections differed, so both are excluded.
The C++ parsers supply useful speed targets for tree construction. These
checks establish neither namespace-resolution nor error-handling parity.

## M1–M6 comparison

M1–M6 against `eaa832b3e` on arm64 macOS, Rust 1.97.0, default features,
release library and identical drivers. The [design plan](../detailed_design_and_plan.md)
explains which experiments survived. XSD compares against M5 to separate
the validator work. All percentages are changes in time per operation.
Negative is faster. Alternating process order reduces drift. Small differences
can still change sign, even on the same machine. A libxml2 differential
was running during sampling. These measurements compare yaxml revisions.

### Byte inputs

Each cell compares medians over six alternating process pairs. Build
`parse_bench` at each revision and run `parse_bench MODE FILE ITERATIONS 8192`
with a trailing `dtd` on DTD fixtures. Compare every non-timing field including
the hash. DOM columns include parsing and disposal. Streaming includes
observation. The separate DOM walk clock is excluded. Use the
[matched fixtures](#matched-dom-and-streaming-parsing) and
[five real documents](#other-parsers-on-real-documents-2026-12-21-0cd0f87da).
Iterations per batch were 10,000 for tiny, 350 for deep, 80 for text, three
for DTDs, index, parser_8c and comps_0, and twelve for the remaining inputs.

| Input | Borrowed | Owned | Reader | Push | Buffered |
|---|---:|---:|---:|---:|---:|
| tiny | +2.2% | -0.9% | +1.7% | +1.6% | +0.8% |
| flat | +2.4% | -5.5% | +3.2% | -1.2% | +0.7% |
| text | -1.6% | -0.4% | +0.6% | +0.3% | -0.5% |
| mixed | +2.9% | -5.8% | -1.3% | -1.1% | +0.3% |
| normalized | -3.3% | -1.4% | +0.0% | -1.7% | -0.1% |
| unicode | -20.0% | -16.9% | -5.2% | -3.2% | -1.5% |
| attributes | -1.1% | -0.6% | -0.3% | +0.4% | +4.2% |
| namespaces | +0.4% | -1.8% | -0.3% | +0.5% | +1.3% |
| deep | +1.9% | +1.2% | -0.1% | -3.1% | +0.3% |
| dtd | -10.4% | -0.6% | +0.5% | +1.9% | -0.6% |
| dtd-refs | -10.2% | -1.9% | +1.4% | +2.0% | -0.3% |
| dtd-nested | -21.6% | -0.5% | +2.7% | +0.6% | -0.6% |
| index | +0.3% | -3.7% | -0.5% | -1.2% | -1.6% |
| parser_8c | -0.1% | -0.7% | +1.9% | -0.2% | +1.0% |
| comps_0 | -0.2% | -17.1% | +0.0% | +1.0% | -0.1% |
| docbook | +4.2% | -4.6% | -0.4% | -0.6% | -0.2% |
| apache_pb | -0.2% | -0.9% | -0.1% | -0.9% | -1.2% |

Of 85 cells, 53 medians fell, 30 rose and two rounded to zero change.
The owned builder improved on 16 of 17 inputs. All five Unicode paths
improved. A second run with twelve pairs confirmed the Unicode changes
at -20.1% borrowed and -16.9% owned. The older mixed Reader loss of 3.8%
fell to +0.2% in that run. Owned deep rose 2.1%.

A separate recheck covered the 13 cases with an initial increase of at
least 1.5%. Each used twelve rounds with every ordering of base, M5 and
M6 twice. The following five still cost at least 1.5% more than the
original. Both borrowed cases and the flat Reader lost every round.
The other eight rechecks ranged from -0.4% to +1.0%.

| Case | M5 vs original | M6 vs original | M6 vs M5 |
|---|---:|---:|---:|
| Borrowed mixed | +0.6% | +3.7% | +3.1% |
| Borrowed DocBook | -2.6% | +4.3% | +7.0% |
| Reader flat | +2.1% | +2.8% | +0.7% |
| Reader nested DTD | -0.1% | +1.5% | +1.6% |
| Push DTD references | +1.7% | +2.0% | +0.3% |

Ten additional buffered pairs put the wide-attribute case at 0.0%, after
+4.2% in the first run. One-byte flat input fell 0.9% and seven-byte
mixed input rose 1.3%. On 10,000 tags with spaces around the equals sign,
a counter showed one append and one validation per byte across window
sizes. The compact scanner missed each of those tags. The two proposed
scanner extensions increased the tag size and slowed ordinary flat XML.

### Origin walks and XPath

Run `cargo run --release --example tree_bench` in the harness. For an older
revision, compile the same example against both release rlibs using
`rustc --edition 2024 -O -C lto=thin`, `--extern yaxml=...` and
`-L dependency=...`. The driver checks results before timing. Each median
covers four alternating process pairs with seven timed batches per process.
The edited tree moves b before a across 10,000 siblings. Compilation and
editing are outside the evaluation clock. Origin walks count nodes with
an input range across 5,000 repetitions.

| Tree | Operation | Base ns | New ns | Change |
|---|---|---:|---:|---:|
| input | origin | 16268.6 | 8591.1 | -47.2% |
| replacement | origin | 163074.2 | 19491.2 | -88.0% |
| parsed | scalar | 49.2 | 29.3 | -40.5% |
| parsed | self | 104.8 | 63.6 | -39.3% |
| parsed | head | 146539.1 | 134958.3 | -7.9% |
| parsed | absent | 170052.1 | 97123.0 | -42.9% |
| parsed | many | 237776.0 | 162066.4 | -31.8% |
| parsed | union | 233899.7 | 219378.9 | -6.2% |
| edited | scalar | 34671.5 | 29.0 | -99.9% |
| edited | self | 34680.7 | 59.0 | -99.8% |
| edited | head | 196910.2 | 135170.6 | -31.4% |
| edited | absent | 214256.5 | 100688.1 | -53.0% |
| edited | many | 295546.9 | 164178.4 | -44.4% |
| edited | union | 284453.1 | 255317.8 | -10.2% |

All twelve query medians improved in both runs. The second run measured
-43.0% for a parsed miss and -10.0% for edited union. Both had regressed
at M5. Scalar and self queries avoid ranking the edited tree. The extreme
gains depend on the number of siblings. The axis walk looks for the next
sibling only when needed and checks for retained references on descent.

### Validation

DTD validation used four alternating process pairs. Each timed batch
validated a pre-parsed tree three times after a diagnostic preflight.
All 32 medians fell, by 7.7% to 66.2%, across both owners, plain and
prefixed names and eight declaration patterns. Plain names included
the following cases.

| Attributes per element | Elements | Borrowed | Owned |
|---|---:|---:|---:|
| 6 optional | 5,000 | -64.1% | -58.9% |
| 8 required | 4,000 | -21.2% | -7.7% |
| 1 required of 128 | 200 | -64.9% | -59.6% |
| 1,024 required | 20 | -22.6% | -24.2% |

Against M5, all 30 XSD medians fell by 10.4% to 54.4%. These cover ten
schemas or inputs on prebuilt borrowed and owned trees and on streams
including parsing. Six alternating pairs each used five batches. A separate
allocator probe counted successful allocation and reallocation calls and
the peak increase in live requested bytes. Both fell on every case.
The following examples use the borrowed tree.

| XSD case | M5 calls | M6 calls | Peak bytes M5 → M6 | Time |
|---|---:|---:|---:|---:|
| Empty child elements | 3,607 | 7 | 1,746 → 1,414 | -47.3% |
| One attribute | 10,807 | 3,607 | 2,002 → 1,706 | -36.8% |
| Identity key | 9,782 | 7,532 | 169,986 → 169,930 | -15.6% |
| 1,024 attributes then 1,200 small elements | 4,819 | 1,216 | 91,590 → 83,302 | -37.4% |

Two additional occurrence models used sixteen alternating pairs. A short
sequence dropped from 1,500 to 1,269 ns. A deeper model over 60 children
rose from 953 to 961 µs (+0.9%). The configuration vector can retain its
largest capacity until the element closes.

### Construction, serialization and string input

Ten alternating pairs of eight batches timed appends to a fresh editable
root. Bare elements took 1.5% less time and four ordinary attributes took
2.1% less. One declaration and two attributes took 0.8% more. With 64
ordinary attributes the cost fell from 19.37 to 14.68 µs (-24.2%).
Each duplicate probe now pays for the first comparison at the same time.
The number of comparisons is still quadratic and subject to the namespace
work limit. Setup, checks and destruction are outside this clock.

In four alternating pairs, saving a subtree with 4,096 children inheriting
a prefix fell from 436 to 352 µs borrowed and 484 to 402 µs owned. The
driver checks equal output before timing `save::to_vec` including disposal.
Whole-document changes ranged from -3.1% for borrowed flat to +1.5% for
owned kept values. Wide saves changed by -0.3% borrowed and +0.1% owned.

The `harness/peers` driver uses a different observation loop. Its `--str`
option adds `Reader::from_str` on the same prevalidated input. Each process
runs twelve rounds. Conversion from arbitrary bytes is outside the clock.

| Input | Original bytes | New bytes | New string | String vs original |
|---|---:|---:|---:|---:|
| Text, 500,013 bytes | 64.53 µs | 62.84 µs | 47.47 µs | -26.4% |
| Unicode names | 1,001.12 µs | 867.82 µs | 738.13 µs | -26.3% |
| Mixed | 263.85 µs | 260.16 µs | 257.43 µs | -2.4% |
| Deep | 5.33 µs | 5.32 µs | 5.27 µs | -1.2% |

### Storage and code size

On this target `OwnedRecord` shrank from 200 to 184 bytes. The borrowed
record kept its size. In four alternating pairs with one iteration each,
macOS `/usr/bin/time -l` measured peak resident bytes on 250,000 empty
children at 53,821,440 → 49,807,360 owned and about 29.4 MB borrowed.
For 50,000 repetitions of `<p>&x;</p>`, with x expanding to `<a>t</a>`
under `NOENT`, borrowed RSS fell from 27.5 to 26.3 MB and owned RSS from
33.5 to 31.1 MB.

Whole-process retired instructions fell in 47 of 85 cases over two pairs.
The largest increase was 1.86% on deep owned XML. The separate 250,000-child
borrowed case rose 2.50%. Counters include startup, traversal and disposal.

M6 removed 454 net lines under `src/`, leaving 337 fewer lines than
`eaa832b3e` by `git diff --numstat`, including documentation. With identical
drivers, Mach-O `__TEXT` grew 16 KiB for parsing and was unchanged for the
tree, save and construction drivers. These segments include alignment
and driver code.

## Matched DOM and streaming parsing

The `parse_bench` example and external `harness/tooling/libxml2_parse_bench.c` helper
implement the [matched parsing contract](archive/plans/matched-parse-baseline.md).
They measure fresh borrowing/owned DOMs, memory readers, SAX push input and
buffered pull input with complete logical-value observations. DOM traversal
has its own clock; streaming observes values during parsing. Both include
destruction separately. Neither includes process startup or fixture loading.

Compile the C helper against the [pinned oracle](oracle.md), then build both
Rust examples with `cargo build --release --example parse_bench --example
parse_benchmark`. Invoke the driver with prebuilt executable paths:

```sh
target/release/examples/parse_benchmark \
  --libxml2-helper /path/to/libxml2-parse-bench \
  --yaxml-helper "$PWD/target/release/examples/parse_bench" \
  --fixture namespaces --mode push --iterations 20 --samples 7 --chunk-size 8192
```

Fixtures are `tiny`, `flat`, `text`, `attributes`, `namespaces`, `normalized`,
`unicode`, `deep` and `mixed`, plus the DOCTYPE family `dtd-decl`, `dtd-refs`,
`dtd-nested`, `dtd-attrs` and `dtd` run under the helpers' `dtd` profile (see
[DTD-heavy parsing](#dtd-heavy-parsing-2026-10-20-dtd-fixture-family)). Select
`--input PATH` instead of `--fixture` for external UTF-8, XML 1.0, DTD-free
bytes, or DOCTYPE bytes with `--profile dtd`. Modes are `dom`, `owned`, `reader`,
`push` and `buffered`; `owned` compares to the reference DOM. The driver checks
engine/version identity, requested work, six semantic counters and the digest
against both the pair and preflight before publishing a retained pair. It
alternates order and fails on diagnostics, invalid rows, incomplete work,
observation drift or input changes. The literal transcript test separately
anchors counters and digest; differential agreement alone is insufficient.

The reference DOM owns strings where the borrowing DOM can retain input slices.
`xmlReaderForMemory` copies the supplied input, while Rust's slice reader
borrows it. Buffered input caps each C read callback at the chosen chunk size;
the Rust caller uses that capacity for its `BufReader`. Their internal buffering
and event fragmentation differ. Finite default parser policies also differ.
These are explicit lifecycle comparisons for inputs accepted by both sides.

The handshake deliberately permits debug helpers for functional testing. Before
publishing performance, use an immutable release checkpoint and record exact
source/binary/input hashes, build flags, reference build and host. Confirm
identities again after all samples. A successful protocol exchange alone is
neither optimized-build evidence nor a performance result. Broader size/chunk
series, failure costs, latency, allocations and memory remain required.
The [first matched parsing validation](archive/validation-parse-baseline.md) records
65 workloads with raw phase distributions and substantial remaining gaps.

`cargo bench --bench parse` retains the pre-pull DOM parse/destruction, owned
parse/destruction, slice events and 8 KiB push workloads; its `dtd` fixture
expands an internal-subset entity and applies attribute defaults and
normalization in every element, so the DTD path is measured too. Set
`YAXML_BENCH_ITERATIONS` to fix their batch size. Record this runner before and
after the shared-stream refactor with identical fixture bytes and settings.

### Shared scanners and owned builders (2026-12-22)

This pass removes 397 lines under `src` relative to the shared tree loop
below. The release parser benchmark's `__text` section shrank 5.1% on the
M1 Max. A trial using a single output representation lost 4.7% in borrowed
DOM throughput and 7.2% in owned DOM throughput across 16 inputs. The two
destinations still share parsing and keep their own attribute storage.

Each cell divides the reference time by the revised time. The 130 cases
cover 26 inputs in five modes using the same three-way rotation as below.

| Geometric mean | Reader | Borrowed DOM | Owned DOM | Push | Buffered |
|---|---:|---:|---:|---:|---:|
| 26 inputs vs preceding | 0.999× | 0.988× | 1.003× | 1.003× | 1.002× |
| 26 inputs vs `6deb8d371` | 1.110× | 1.437× | 1.350× | 1.136× | 1.082× |
| Original eight vs preceding | 1.000× | 1.000× | 0.990× | 1.003× | 1.002× |

In 24 alternating pairs, mixed Reader and push reached 1.038× and 1.008×
against the preceding build. Five losses repeated against that build.
Borrowed DOM reached 0.878× on namespaces and 0.936× on drawing.svg,
owned DOM 0.958× on DocBook, push 0.963× on api-meta and buffered input
0.954× on mixed. The api-meta push result also trailed `6deb8d371` at
0.971× in the three-way comparison. Allocation counts and peak requested
bytes were unchanged in 42 checks covering both trees and the writer.

In the separate peer workload, Reader won 34 of 36 mixed pairs against
quick-xml 0.42.0 NsReader (1.029×). Document won all 36 pairs on api-meta
(1.180× against roxmltree 0.21.3) and averaged 1.219× over five SVGs.
Local samples and reproduction scripts are in
`harness/results/consolidate-6deb8d371/`.

### Shared tree loop and reference scanning (2026-12-22)

The two DOMs now use one tree loop per destination before and after a DOCTYPE.
Both follow existing parent links on close. They preserve the UTF-8 guarantee
of a string input and still check XML characters. The owned builder stores
comments, CDATA and processing instructions directly. See the
[scanner and accounting rules](design.md#one-parser-with-several-consumers).

**Peer comparison.** The [peer runner](../harness/README.md#compare-borrowed-trees-and-streaming-readers)
used three processes with 12 alternating batches each on an Apple M1 Max
with Rust 1.97.0. Ratios divide each peer's median by yaxml's median.
The grouped rows are geometric means.

| Input | Reader vs quick-xml 0.42.0 NsReader | Document vs roxmltree 0.21.3 |
|---|---:|---:|
| Mixed | 1.016× | 1.670× |
| api-meta | 1.212× | 1.176× |
| apache_pb.svg | 2.204× | 1.200× |
| Five SVGs | 2.043× | 1.221× |
| Original eight real files | 1.472× | 1.290× |

Both yaxml APIs had lower medians on all 13 inputs. On mixed content,
Reader took 258.0 µs against 262.1 µs and won 29 of 36 pairs. The individual
process ratios were 1.023×, 1.014× and 1.005×. This is a narrow lead on the
namespace-aware workload. The preceding build's run had a larger margin.
Document won all 36 pairs on api-meta. The closest tree result among the
SVGs was drawing.svg at 1.058×.

**Changes within yaxml.** The preceding build is the streaming revision
in the next section. The three-way comparison rotates the six orderings
of the original, preceding and revised binaries. It uses the same inputs,
8 KiB chunks, logical observations and destruction costs as that section.
The parser harness passes bytes to the DOMs. The peer comparison calls
`Document::parse` with a string.

| Workload and reference | Reader | Borrowed DOM | Owned DOM | Push | Buffered |
|---|---:|---:|---:|---:|---:|
| Original eight vs `6deb8d371` | 1.127× | 1.636× | 1.489× | 1.137× | 1.106× |
| Original eight vs preceding | 0.998× | 1.033× | 1.035× | 1.008× | 1.015× |
| api-meta vs preceding | 0.984× | 1.023× | 1.050× | 0.983× | 1.005× |
| Five SVGs vs preceding | 0.988× | 1.002× | 1.016× | 1.003× | 1.003× |
| Mixed vs `6deb8d371` | 1.228× | 1.753× | 1.497× | 1.452× | 1.063× |
| Mixed vs preceding | 0.932× | 1.033× | 1.112× | 1.017× | 1.021× |

**Repeat measurements.** All 60 real-file medians beat `6deb8d371`.
The initial push losses against that commit were long text and DTD
attributes. In 24 alternating pairs they reached 1.004× (14 wins)
and 1.002× (13 wins). Declarations reached 1.001× (13 wins). Treat
all three as ties. Push on DTD references and nested entities reached
1.153× and 1.321× respectively, winning all 24 pairs each. Long text
through the buffered reader was still close at 0.998× (15 wins).

A separate 24-pair run compared the preceding streaming revision with
the current build. The following ratios use that revision as the reference.

| Workload | API | Speedup | Revised wins |
|---|---|---:|---:|
| api-meta | Borrowed DOM | 1.021× | 22/24 |
| api-meta | Owned DOM | 1.051× | 24/24 |
| apache_pb.svg | Borrowed DOM | 1.004× | 14/24 |
| apache_pb.svg | Push | 0.990× | 5/24 |
| Tiny | Borrowed DOM | 0.928× | 0/24 |
| Deep | Owned DOM | 0.847× | 0/24 |
| Deep | Push | 0.927× | 0/24 |
| Namespaces | Owned DOM | 0.931× | 0/24 |
| Mixed | Reader | 0.924× | 0/24 |
| DTD attributes | Buffered | 1.004× | 19/24 |

In particular, the mixed Reader regression held across all 24 pairs
when observing every logical value. Its median rose from 384.1 to
415.7 µs. The peer benchmark above has a different consumer and uses
quick-xml as the reference.

All 65 matched comparisons against libxml2 2.15.4 passed their logical
observation preflights. Over ten alternating samples of two parses each,
yaxml had lower medians in 64. Buffered api-meta measured 0.987×.

Across the original eight files, geometric mean retired instructions fell
0.4% for Reader, 2.2% for borrowed DOM, 6.6% for owned DOM, 0.9% for push and
2.0% for buffered compared with the preceding build. These macOS `time -l`
counts include logical observation. On mixed content, owned DOM retired
17.6% fewer instructions.

**Reference recovery.** Each search for a semicolon now starts beyond
the previous search result. The probe parses one root containing a run
of bare ampersands with `RECOVER`. It checks the final position and
100 retained errors. These are medians per document over 12 alternating
pairs of five parses in release builds without default features.

| Ampersands | Preceding | Revised | Speedup |
|---:|---:|---:|---:|
| 4,096 | 0.412 ms | 0.294 ms | 1.405× |
| 16,384 | 3.075 ms | 1.170 ms | 2.628× |
| 65,536 | 33.375 ms | 4.685 ms | 7.123× |

**Allocation and output.** A counting allocator wrapped the system
allocator in debug builds without default features. Three repetitions
agreed on each of 12 real files, mixed and long text. The owned DOM made
one fewer allocation on each. Borrowed DOM allocation counts were
unchanged. Writing a prebuilt borrowed DOM to `std::io::sink()` took
one to five fewer allocation or reallocation calls on each real file.
On the 500,000-byte text run, peak additional bytes requested by Writer
fell from 501,536 to 1,600. The sink and source tree are outside that count.

On the counting sink, the writer was 1.282–1.305× as fast as the
preceding build on the four workloads combining comments, CDATA and
processing instructions. The four text workloads improved by 1.050–1.092×.
The smallest ratio was 0.987× on the owned namespace workload at a
1,024-byte payload setting. All 20 writer medians beat `6deb8d371`.

**Correctness.** All 9,810 required XML conformance pairs passed. The
catalog still lists 12 known gaps and 611 unscored cases per API.
Fuzz-seed replay and structural comparisons reported no disagreements.
The differential drivers matched the original revision on 426,307 cases.
Another 82,944 Reader traces matched the preceding build on combinations
of references, malformed input, recovery and entity substitution.

### Streaming with and without a DTD (2026-12-22)

On the mixed-content fixture, `Reader` took **254.5 µs** per document
against **261.1 µs** for quick-xml 0.42.0 `NsReader`. The ratio rose from
0.801× in the preceding run to **1.026×**. Reader won 35 of 36 pairs.
The three process-level median ratios were 1.024×, 1.022× and 1.025×.
The fixture repeats text, CDATA, an entity reference, a comment, a
processing instruction and an empty element. This small lead applies
to the namespace-aware event workload and this machine.

The [peer runner](../harness/README.md#compare-borrowed-trees-and-streaming-readers)
used the same versions, release settings, checks and three runs of 12
alternating batches described below. Ratios divide the peer median by
the yaxml median. The two grouped rows are geometric means.

| Input | Reader vs NsReader | Document vs roxmltree 0.21.3 |
|---|---:|---:|
| Mixed | 1.026× | 1.643× |
| api-meta | 1.254× | 1.147× |
| apache_pb.svg | 2.271× | 1.176× |
| Five SVGs | 2.099× | 1.191× |
| Original eight real files | 1.476× | 1.235× |

Both APIs had lower medians on all 13 inputs. Document won 35 of 36
pairs on api-meta and 177 of 180 across the five SVGs. The closest
DOM comparison was drawing.svg at 1.028× with 33 of 36 wins.

The [shared scanner](design.md#one-parser-with-several-consumers) now
handles common comments, CDATA and processing instructions directly.
Push commits the decoder and tokenizer positions once per contiguous
window. The DTD controller uses the same scanner for eligible physical
tokens and advances replacement frames directly during push callbacks.
Replay now finishes with the last recorded event. Across the eight real
files, instructions retired including logical observation fell by 16.5%
for Reader, 24.5% for borrowed DOM, 18.3% for owned DOM, 15.7% for push
and 11.0% for buffered compared with `6deb8d371`.

**Within yaxml**, `parse_bench` observes all logical values. This extra
work gives different absolute times from the peer runner. The previous
build is the shared token resolution revision in the next section.
Each case rotates all six orderings of the three binaries. Real files
use 12 rounds per file, mixed uses 24 and the other synthetic inputs use
six. Push and buffered input use 8 KiB chunks.

| Workload and reference | Reader | Borrowed DOM | Owned DOM | Push | Buffered |
|---|---:|---:|---:|---:|---:|
| Original eight vs `6deb8d371` | 1.126× | 1.572× | 1.429× | 1.122× | 1.085× |
| Original eight vs previous | 0.983× | 0.989× | 0.975× | 1.027× | 1.005× |
| Mixed vs `6deb8d371` | 1.325× | 1.689× | 1.357× | 1.422× | 1.043× |
| Mixed vs previous | 1.173× | 1.395× | 1.209× | 1.255× | 1.011× |

All 60 real-file medians beat `6deb8d371`. Relative to the previous build,
push improved on average but lost 2.3% throughput on collada-xsd and
1.4% on apache_pb.svg. Reader and both DOMs lost ground on average
across the original eight. The largest real-file loss was borrowed DOM on
collada-xsd at 0.919×. All 20 writer workloads beat `6deb8d371`, with
ratios from 1.023× to 3.485×.

**Push retest against `6deb8d371`.** The initial run favored the new
build on 24 of 26 inputs. A separate run repeated cases below 1.03×
and the two previously slower entity workloads. It used 24 alternating
pairs with twice the byte target, capped at 5,000 documents per batch.

| Input | Original µs | Revised µs | Speedup | Revised wins |
|---|---:|---:|---:|---:|
| DTD references | 3,579.2 | 3,140.4 | 1.140× | 24/24 |
| Nested entities | 5,569.3 | 4,326.9 | 1.287× | 23/24 |
| DTD attributes | 2,151.7 | 2,099.7 | 1.025× | 17/24 |
| DTD declarations | 1,864.5 | 1,863.9 | 1.000× | 10/24 |
| Long text | 732.5 | 731.7 | 1.001× | 13/24 |
| Tiny | 0.630 | 0.620 | 1.017× | 20/24 |

The initial losses were tiny and DTD declarations. The retest leaves
declarations and long text effectively tied. Two owned DOM measurements
also warranted retesting. Long text reached 0.993× and DTD declarations
reached 0.999×. These measurements do not establish a lead on every input.

The earlier namespace and direct tree build was especially fast on
compact tags. In 24 alternating pairs against that build, push still
trailed on packages (0.951×), flat (0.979×) and api-meta (0.985×).
Deep nesting reached 1.030×, apache_pb.svg 1.152× and mixed 1.367×.

All 65 matched libxml2 2.15.4 comparisons passed the logical observation
preflight. Over ten alternating samples of two parses each, yaxml had
lower medians in 64. Buffered api-meta measured 0.976×. Input ownership
and validation differ between APIs as described above.

### Shared token resolution, SVG and mixed content (2026-12-22)

The [standalone comparison runner](../harness/README.md#compare-borrowed-trees-and-streaming-readers)
measured the following results on an Apple M1 Max with rustc 1.97.0,
default features, thin LTO and one codegen unit. Each speedup divides
the other library's median by yaxml's median. DOM times include drop.

| Input | Document, µs | roxmltree 0.21.3, µs | DOM speedup | Reader vs quick-xml 0.42.0 NsReader |
|---|---:|---:|---:|---:|
| api-meta | 9,061.5 | 9,865.3 | 1.089× | 1.210× |
| apache_pb.svg | 289.9 | 333.6 | 1.151× | 2.269× |
| 3d-plot.svg | 470.6 | 571.6 | 1.214× | 1.945× |
| boxplot.svg | 83.4 | 110.1 | 1.320× | 2.096× |
| surface_series_xoy.svg | 462.1 | 564.5 | 1.222× | 1.906× |
| drawing.svg | 25.8 | 26.4 | 1.025× | 2.345× |
| mixed | 422.2 | 483.9 | 1.146× | 0.801× |

Across [the eight original real files](#other-parsers-on-real-documents-2026-12-21-0cd0f87da),
Document averaged 1.240× roxmltree's speed and Reader averaged 1.505×
NsReader's, with lower median times for yaxml on every file. The corresponding
geometric means across the five SVGs were 1.182× and 2.105×. The added
files are three Plotters examples and macOS BiometricKitUI's drawing.svg.
The smallest margin was on drawing.svg. NsReader led on synthetic mixed
content, which interleaves text, CDATA, references, comments, processing
instructions and empty elements.

Each of three processes ran one warmup and 12 measured batches in
alternating order per API. The batch size was 1,500,000 divided by file
size, rounded down and clamped to 2–2,000. Document won all 36 pairs
on api-meta and 179 of 180 across the SVGs. The runner checks element
and attribute counts across readers. For the trees it also compares
expanded element names, ordinary attributes and concatenated text.
These checks run before timing. The APIs differ in validation and DTD
handling. These local results apply to the tested workloads and versions.

The [shared transition](design.md#one-parser-with-several-consumers) accepts
line breaks between attributes and handles unprefixed empty tags without
building an attribute table. Counting likely text nodes before construction
saved one more borrowed DOM allocation or reallocation on each original
file. Peak live requested bytes fell from 31,709,146 to 28,683,890 on
api-meta and from 1,722,848 to 1,296,240 on mixed content versus the
preceding build. On apache_pb.svg the owned tree made three more allocation
calls and used 640 more peak bytes. The allocation method is described below.

**Comparison across yaxml revisions.** These are separate `parse_bench`
runs with the full observation contract. The previous build is the
namespace and direct tree implementation in the next section. The first
three rows are geometric means. Timings include destruction and exclude
the separately measured DOM walk.

| Workload and reference | Reader | Borrowed DOM | Owned DOM | Push | Buffered |
|---|---:|---:|---:|---:|---:|
| Original eight vs 6deb8d371 | 1.149× | 1.589× | 1.483× | 1.096× | 1.082× |
| Original eight vs previous | 1.014× | 1.073× | 1.092× | 0.966× | 0.997× |
| Five SVGs vs 6deb8d371 | 1.210× | 1.775× | 1.577× | 1.184× | 1.066× |
| apache_pb.svg vs previous | 1.149× | 1.494× | 1.405× | 1.139× | 1.031× |
| api-meta vs previous | 0.978× | 1.107× | 1.084× | 0.981× | 0.989× |
| Mixed vs 6deb8d371 | 1.126× | 1.209× | 1.127× | 1.134× | 1.046× |
| Mixed vs previous | 1.156× | 1.096× | 1.074× | 1.075× | 1.081× |

The procedure below rotates all six execution orders. This run used
12 rounds per real input, 24 for mixed content and six for each other
synthetic fixture. All five APIs won every mixed-content round against
both builds. All 60 real-file medians improved over 6deb8d371.
Relative to the previous build 31 improved. Push parsing lost ground on
compact tags, particularly packages (0.892×) and synthetic deep nesting
(0.862×). Reducing each attribute name length to one byte recovered
some push speed but cost most of the api-meta DOM gain. The retained
scanner keeps three 16-bit offsets per attribute. All 20 checked writer
workloads beat 6deb8d371, ranging from 1.04× to 3.45×. The slowest
relative to the preceding build was 0.95×.

Across the original eight files, instructions retired including logical
observation fell by 17.3% for Reader, 23.1% for borrowed DOM, 19.0% for
owned DOM, 13.4% for push and 11.1% for buffered versus 6deb8d371.
On the long-text fixture, counting every adjacent byte pair initially
cost about 20% in borrowed DOM time. Skipping runs without delimiters
put it within 1% of the original in a separate 24-pair run with 35
documents per batch.

Nine of the 70 synthetic medians fell below the original. In 24
alternating pairs per case with twice the byte target, capped at 5,000
iterations, seven finished within 0.5% of the original. The two
consistent losses were DTD push parsing. `dtd-refs` took 2.4% longer
and `dtd-nested` took 1.7% longer, losing every pair in both cases.
These inputs exercise the entity controller outside the ordinary
contiguous token loop.

All 65 matched comparisons against libxml2 2.15.4 passed the logical
observation preflight. Over ten alternating samples of two parses each,
yaxml had lower median times in 64 cases. Buffered api-meta was the
exception at 0.971×. Borrowed DOM on apache_pb.svg reached 4.043×.
The input ownership and lifecycle differences above apply.

### Namespace scopes, direct tree construction and buffered input (2026-12-22)

These runs used an Apple M1 Max with rustc 1.97.0, default features,
release builds, thin LTO and one codegen unit. The eight real inputs are
listed under
[Other parsers on real documents](#other-parsers-on-real-documents-2026-12-21-0cd0f87da).
The intermediate build is the contiguous implementation measured below.
Ratios above 1 favor the revised code. Each column is a geometric mean
of per-file ratios.

| Comparison | Reader | Borrowed DOM | Owned DOM | Push | Buffered |
|---|---:|---:|---:|---:|---:|
| Elapsed vs 6deb8d371 | 1.135× | 1.475× | 1.351× | 1.134× | 1.087× |
| Elapsed vs intermediate | 1.050× | 1.298× | 1.226× | 1.052× | 1.064× |
| Instructions vs 6deb8d371 | -17.6% | -21.5% | -16.9% | -16.2% | -11.6% |
| Elapsed vs 6deb8d371, 14 synthetic fixtures | 1.073× | 1.229× | 1.151× | 1.059× | 1.058× |

Trees consume complete tokens directly. The borrowed tree uses its
parent links and writes attributes in place. The owned tree reuses a
scratch list and stores values in source order. Namespace scopes track
the active default declaration, and the checked writer borrows URIs
during validation. Buffered reads skip empty polls when the decoder and
tokenizer both need more input. The [design](design.md) describes when
each shortcut returns to the general parser.

All 40 real-file medians improved over the original. Three fell less
than 1% below the intermediate build (docbook-rng Reader and push, SVG
buffered). Owned DOM on api-meta improved from 0.96× in the earlier
run to 1.52× the original speed. On the synthetic namespace fixture
the borrowed and owned DOMs reached 1.58× and 1.39×. The namespace
writer with 4,096 siblings improved from 0.98× to 1.37× and 1.36×,
using 24% and 23% fewer instructions. All 20 writer medians improved
over the original. Some lost ground to the intermediate build, up to
4% on short text.

With one-byte buffers, text reached 1.34×, DTD attributes 1.51× and
sdef 1.66× the original speed. The buffer sweep used eight alternating
pairs at 1, 32 and 8,192 bytes, with two parses for one-byte reads and
12 for the other sizes. Counts and digests agreed at all three sizes.

Eight of 70 synthetic parser medians were below the original. Repeating
those cases with 24 alternating pairs and twice the byte target left
two consistent regressions. Mixed content took 2.3% longer in Reader
and 3.3% longer in buffered mode, losing all 24 pairs in both modes.
The other six medians were within 0.7% of the original. Instruction
counts also rose in some cases, including 2.4% on 128-attribute push
and 1.5% on owned DOM with nested DTD entities. Searching for the first
delimiter candidate with a separate vector scan and forcing the existing
search inline both made mixed content slower. Screening comments for
hyphens and CR together saved instructions but did not recover the
buffered loss. The final build keeps the existing delimiter search.

**Memory and code size.** A separate counting allocator wrapped the
system allocator for three repetitions per file in debug builds without
default features. Borrowed DOM made one to three fewer allocation or
reallocation calls on each real input. On api-meta it went from 15 to
12. Owned DOM made zero to two additional calls and used 256 to 904
additional peak live bytes. These are requested heap sizes excluding
the input. The release `parse_bench` executable grew from 1,801,776 to
2,045,200 bytes, including the benchmark code.

**Comparison with other parsers.** Reader averaged 1.46× the speed of
quick-xml 0.42.0 NsReader, ahead on all eight files. Borrowed DOM
averaged 1.13× roxmltree 0.21.3, ahead on six files and behind on
api-meta (0.91×) and SVG (0.77×).
The reader comparison consumes every element, resolves names and
attributes, checks duplicate attributes and reads normalized values,
text, CDATA and references. The DOM comparison times construction and
drop, with DTDs allowed in roxmltree. Each input was already in memory.
Each of three processes ran one warmup and nine alternating batches per
API, with 1,500,000 divided by file size, rounded down and clamped to
2–2,000 parses per batch. The two readers agreed on element and
attribute counts, and roxmltree agreed on element counts. API guarantees
and validation work differ. Only the separate libxml2 comparison checks
the complete logical observations across libraries.

All 40 matched libxml2 2.15.4 comparisons passed. With ten alternating
samples of two iterations, the geometric mean ratios vs libxml2 were
1.93× for Reader, 2.66× for borrowed DOM, 1.96× for owned DOM, 1.34×
for push and 1.37× for buffered. Buffered api-meta was close at 0.99×.
The lifecycle differences at the start of this section apply.

**Method.** Build the three revisions and use the commands in the next
section. Rotate through all six execution orders twice per real input
and once per synthetic fixture. Use 8 KiB chunks and cap the iteration
count at 5,000. Divide median time per document for the reference by
that for the revised version, including drop and excluding the separate
DOM walk. Require identical counters and digests across revisions.
The counting sink uses 12 rounds per writer workload with identical
byte, write and flush counts. Use the instruction-count procedure below.
Results are local to this shared machine. Small differences can be noise.

### Contiguous tokens and checked output (baseline `6deb8d371`)

Change in retired instructions on an Apple M1 Max, rustc 1.97.0, default
features, release, thin LTO, one codegen unit. Negative means fewer
instructions. Each parse includes logical observation and destruction.
The eight inputs are the files named in the next section, with their
original declarations and DOCTYPEs. Each column compares the same API
before and after the change.

| Input | Reader | Borrowed DOM | Owned DOM | Push | Buffered |
|---|---:|---:|---:|---:|---:|
| api-meta | -3.8% | -3.2% | -2.8% | -3.4% | -1.4% |
| collada-xsd | -7.5% | -6.1% | -6.2% | -8.2% | -4.4% |
| docbook-rng | -14.8% | -14.1% | -11.9% | -15.4% | -2.6% |
| doxy-code | -18.9% | -15.5% | -13.2% | -15.4% | -1.6% |
| doxy-index | -21.0% | -18.2% | -15.5% | -18.1% | -5.2% |
| packages | -17.7% | -14.1% | -11.8% | -14.4% | -1.2% |
| sdef | -4.8% | -4.6% | -3.8% | -3.7% | -2.2% |
| svg | -4.2% | -4.0% | -3.2% | -1.7% | -4.2% |
| **Geometric mean** | **-11.9%** | **-10.1%** | **-8.7%** | **-10.2%** | **-2.9%** |

The elapsed-time comparison on those inputs gave geometric mean speedups
of 1.09× for Reader, 1.13× for borrowed DOM, 1.10× for owned DOM, 1.07×
for push and 1.02× for buffered. The largest gain was 1.29× for borrowed
DOM on doxy-index. The largest slowdown was 0.96× for owned DOM on
api-meta. These are local results on a shared machine. Small differences
can be noise. All five modes agreed on the logical observations with the
baseline and with the pinned libxml2 benchmark helper.

The biggest savings came from returning complete tokens directly to the
reader or push callback. An initial implementation carried eight pairs of
string slices through the hot loop. Replacing those with pairs of 16-bit
end offsets let the scanner keep the same information in 32 bytes. The
general grammar also uses the ordinary attribute scanner, so a tag with
more than eight attributes can still benefit. Wide tags and namespaces
remain mixed. The synthetic 128-attribute push case used 1.5% more
instructions and the namespace reader case used 1.1% more.

The checked `Writer` can apply parser transitions directly for simple
elements and text. In the counting sink benchmark, flat elements used
53% fewer instructions on the borrowed tree and 51% fewer on the owned
tree. Text used 39% fewer and normalized values 57% fewer on both.
The namespace fixture used about 1% more. It still reparses each tag.
Elapsed speedups for borrowed and owned trees were 2.24× and 2.18× on
flat elements, 2.42× and 2.41× on normalized values and 0.98× on both
namespace cases. At 1,024 bytes of plain text per element, the writer
reached 3.48× and 3.62×.
These measurements cover `Writer` only. `save` and `TextWriter` have
different output contracts.

To repeat, build both revisions in separate checkouts with
`cargo build --release --example parse_bench --bench serialize` in
`harness/`. Run the binaries directly under macOS `/usr/bin/time -l`.
Take the smaller instruction count of two runs at each iteration count,
then subtract the shorter batch from the longer to remove startup costs.
For `target/release/examples/parse_bench MODE FILE ITERATIONS 8192`, use
3 and 9 iterations (1 and 3 for api-meta). For the `serialize` executable
in `target/release/deps/`, use 4 and 12 iterations, one shape and tree per
process, with `YAXML_SERIALIZE_SINK=counting`, `YAXML_SERIALIZE_SIBLINGS=4096`
and the default 32-byte payload. Instruction counts are specific to the
compiler, architecture and workloads. They do not predict elapsed time
on other machines.

For elapsed time, alternate revision order across nine pairs of fresh
processes and divide the original median by the revised median. Sum
`parse_ns` and `drop_ns` per document, leaving separate DOM traversal
out. Use `max(3, floor(3000000 / file_bytes))` iterations for these
eight inputs. For the counting sink use 12 iterations at 4,096 siblings
or 4 iterations at 512 siblings for the larger payload. Verify byte,
write and flush counts. To check the same inputs against libxml2, pass
`--profile dtd` to `parse_benchmark` for api-meta and sdef.

### Other parsers on real documents (2026-12-21, `0cd0f87da`)

quick-xml 0.42.0, roxmltree 0.21.3 and libxml2 2.15.4 (static, `-O2`)
against yaxml in one throwaway driver: instructions per input byte
(difference of 2 and 6 parses) and MB/s (best of 30, parse plus drop; M1
Max at load 7-10). `quick-ns` is `NsReader` with every attribute split,
duplicate-checked, resolved and unescaped, the nearest match to `Reader`;
quick-xml still does not check characters or names. pugixml not measured.

| Document | Reader | quick-ns | libxml2 reader | DOM | roxmltree | libxml2 DOM |
|---|---:|---:|---:|---:|---:|---:|
| api-meta | 71.9 / 215 | 62.6 / 254 | 107.5 / 152 | 78.3 / 177 | 47.3 / 389 | 141.5 / 119 |
| collada-xsd | 45.7 / 323 | 37.9 / 352 | 73.9 / 186 | 50.5 / 285 | 45.9 / 355 | 95.1 / 161 |
| docbook-rng | 82.6 / 192 | 53.7 / 272 | 93.5 / 144 | 84.4 / 186 | 97.2 / 175 | 125.3 / 122 |
| doxy-code | 47.9 / 342 | 40.7 / 378 | 77.8 / 187 | 59.7 / 243 | 52.0 / 344 | 98.1 / 158 |
| doxy-index | 45.6 / 343 | 44.3 / 382 | 80.2 / 195 | 48.9 / 345 | 38.3 / 499 | 94.6 / 183 |
| packages | 54.6 / 267 | 42.4 / 396 | 84.5 / 185 | 70.9 / 207 | 56.1 / 320 | 107.8 / 156 |
| sdef | 63.1 / 243 | 52.1 / 278 | 101.9 / 141 | 61.6 / 237 | 58.8 / 293 | 131.3 / 120 |
| svg | 26.5 / 615 | 37.0 / 457 | 65.1 / 235 | 27.1 / 576 | 22.7 / 818 | 75.1 / 218 |

Geometric means: Reader is 0.88x quick-ns's speed and 1.70x libxml2's
reader; Document is 0.72x roxmltree's and 1.73x libxml2's tree.

Start tags repeat: "shape" is the element name plus its attribute names, in
order; the last column is the hit rate of 64 direct-mapped slots.

| Document | Attributes/tag | Shapes | Repeated | 64 slots |
|---|---:|---:|---:|---:|
| api-meta | 1.57 | 14 | 99.98% | 91.28% |
| collada-xsd | 1.05 | 53 | 99.07% | 95.98% |
| docbook-rng | 0.76 | 16 | 99.74% | 96.26% |
| doxy-code | 0.60 | 46 | 99.46% | 94.19% |
| doxy-index | 1.00 | 4 | 99.98% | 99.98% |
| packages | 0.17 | 23 | 99.84% | 99.04% |
| sdef | 2.68 | 17 | 99.28% | 96.94% |
| svg | 3.56 | 27 | 97.85% | 97.69% |

Documents: Matter.bridgesupport, COLLADASchema.xsd, AppleScriptKit.sdef and
apache_pb.svg from macOS; docbook.rng, comps_0.xml and the Doxygen
index.xml and parser_8c.xml from the libxml2 2.15.4 source.

#### Tag-shape cache (rejected, same day)

Idea (Mison, Li et al., VLDB 2017): remember the bytes between a tag's
values (` name='`) in 64 slots, and let a tag that repeats them skip the
name scan, prefix split, special-name checks and duplicate check. Bar: 15%
fewer instructions on the documents above. Instructions per document, best
prototype against `0cd0f87da` (attrs12 and mixed are synthetic):

| Document | Reader | DOM | Push (8 KiB) | Owned |
|---|---:|---:|---:|---:|
| api-meta | -2.50% | -2.14% | -2.00% | -2.08% |
| collada-xsd | +0.25% | -0.17% | +1.96% | +0.06% |
| docbook-rng | -1.84% | -0.18% | +3.10% | -1.85% |
| doxy-code | -2.57% | -2.07% | -1.42% | -1.72% |
| doxy-index | -3.75% | -3.74% | +0.94% | -3.24% |
| packages | +3.54% | +1.80% | +2.73% | +2.47% |
| sdef | -3.97% | -4.72% | -3.40% | -3.75% |
| svg | -13.83% | -13.90% | -4.20% | -11.71% |
| **Geometric mean** | -3.20% | -3.25% | -0.32% | -2.81% |
| attrs12 | -37.65% | -37.39% | -32.10% | -29.76% |
| mixed | +2.36% | +1.72% | +1.58% | +1.62% |

Shapes do repeat, but real tags have few, short attributes (0.17 to 3.56 a
tag): finding and comparing a shape costs about what the scan it replaces
does. Only attribute-heavy input gains. A first version was slower on three
documents (api-meta, packages, svg): its slot used the attribute count, which only the
slice reader's DTD-free path has, and tags with prefixed or unusually
spaced attributes were relearned every time. The table is the version with
both fixed; it was not run through the test suite.

#### Smaller borrowed-DOM nodes (same day)

`Record` keeps its links, subtree end and input span in 32 bits; a first
child is not stored (preorder: it follows its parent). Origins that are no
32-bit input span (entity content, mixed text, everything in an input past
4 GiB) go to a side table, so no input size limit was added; a node index
past 32 bits is `LimitExceeded(Events)`. The public API is unchanged. A
smaller layout was measured and rejected: 56-byte records with repeated
names stored once and `kind()` built on every call.

Baseline `0cd0f87da`; peak RSS in MB, best parse of 75 in ms (M1 Max):

| Document | Peak before | Peak after | roxmltree | Parse before | after | Instructions |
|---|---:|---:|---:|---:|---:|---:|
| api-meta | 48.19 | 35.08 | 27.82 | 20.96 | 19.68 | -0.38% |
| collada-xsd | 8.04 | 6.16 | 4.95 | 1.41 | 1.41 | +3.40% |
| docbook-rng | 7.85 | 6.05 | 5.00 | 1.44 | 1.44 | +2.08% |
| doxy-code | 7.73 | 7.77 | 6.11 | 1.98 | 1.73 | -1.71% |
| doxy-index | 11.57 | 8.96 | 7.32 | 3.43 | 3.66 | +5.83% |
| packages | 11.04 | 7.90 | 6.21 | 3.04 | 2.52 | -4.34% |
| sdef | 4.80 | 4.29 | 3.56 | 0.84 | 0.84 | +2.68% |
| svg | 3.88 | 3.57 | 3.11 | 0.46 | 0.46 | +3.93% |

Geometric means against the baseline (tree walk = names, text and attribute
counts by recursion; XPath = `count(//*[@name])`), instructions:

| Layout | Peak | Parse speed | Parse | Walk | Save | XPath |
|---|---:|---:|---:|---:|---:|---:|
| Kept | -18.40% | 1.04x | +1.39% | +4.11% | +0.26% | +1.97% |
| 56 bytes | -29.43% | 1.07x | +1.53% | +29.62% | +3.83% | +15.21% |

User time of the walk on four documents: kept 8-13% less, 56 bytes
14-27% more. (The 56-byte peak and speed are from its first version,
before its links were reworked for reads.) The kept layout parses at 0.75x
roxmltree's speed, as before: node size is not that gap.

#### Content after a DOCTYPE (same day)

A DOCTYPE moves everything after it to the DTD content path. On six real
documents, adding a DOCTYPE that declares nothing cost 17-29%
instructions. `plain_token` (src/dtd_controller/content.rs) now reads the
tokens that need nothing from the DTD as the plain loop does: a tag or
text with no `&`, start tags only while no attribute list is declared and
not under `RECOVER`. Everything else, every failed scan and every token
over a ceiling goes to `scan` as before. Push also reuses each delivered
attribute list, as the DTD-free stream already did.

Baseline `3a67889cd`; instructions per document (12 runs less 4), geometric
means of api-meta, sdef, collada-xsd, doxy-index, packages, docbook-rng:

| Surface | With a DOCTYPE | Its extra cost before | after |
|---|---:|---:|---:|
| Reader | -13.69% | 21.72% | 5.04% |
| Borrowed DOM | -11.68% | 20.42% | 6.20% |
| Owned DOM | -10.14% | 17.27% | 5.36% |
| Push | -20.32% | 29.29% | 2.90% |

Best parse of 25 in ms (M1 Max), before / after / without the DOCTYPE:

| Surface | api-meta | packages | docbook-rng |
|---|---:|---:|---:|
| Reader | 17.43 / 14.78 / 13.14 | 2.96 / 2.27 / 1.99 | 1.68 / 1.42 / 1.30 |
| Borrowed DOM | 19.96 / 17.82 / 16.72 | 3.43 / 2.79 / 2.53 | 1.76 / 1.56 / 1.44 |
| Owned DOM | 22.26 / 20.14 / 18.55 | 4.64 / 4.08 / 3.83 | 2.08 / 1.89 / 1.75 |
| Push | 14.44 / 11.45 / 11.91 | 2.29 / 1.85 / 2.01 | 1.67 / 1.40 / 1.08 |

DTD-free documents are unchanged; the `dtd*` fixtures move by
-2% to +0.3% (push `dtd-attrs` -10%). Documents that declare attribute lists gain on text and
end tags only. tests/internal/plain_tokens.rs compares events, origins and
errors with the path on and off at every ceiling, for every frontend. One
difference: a malformed tag with an `&` outside its values, at a
`max_owned_bytes` too small to copy the tag's values, can report the syntax
error where it reported the limit (it fails either way).

### Allocation reuse, duplicate checks, event copies (2026-12-21, from `237f28771`)

Instructions per document (difference of N- and 2N-document runs, minimum
of 3, `/usr/bin/time -l`) of a parse-only driver linked against
`237f28771` and this change; rustc 1.97.0, thin LTO, 1 CGU; Apple M1 Max at
load average 8-50, so cycles are quoted only where measured back to back.
Instruction counts were the deciding signal: every change is plain Rust
with no target-specific code (checked to build for x86_64-unknown-linux-gnu).
`attrs12` is 4,000 SVG-like `<path>` tags with 12 attributes each.

Changes, all on paths shared by several frontends:

- **Attribute lists returned to the slice reader.** Streams already gave a
  delivered event's list back (`ParserState::recycle_attributes`); the
  slice `Reader` did not, so the owned DOM and SAX, which copy the
  attributes out, allocated and freed one list per element.
  `Reader::recycle(&mut event)` hands the emptied list back.
- **Duplicate-attribute check for 9..=128 attributes.** It allocated two
  `Vec`s and sorted `(key, local, namespace)` tuples per tag. A stack
  open-addressing table of `u8` indices (load <= 1/2, a multiplicative hash
  of the namespace ID and the whole local name, 8 bytes a step) finds the
  same result. The table is bounded, so an unkeyed hash's worst case stays
  bounded (at most 128·127/2 comparisons). Pairwise comparison still wins
  at 6 attributes (+4.6% / +6.8% with the table) and loses at 12 (+4.6% /
  +6.4%), so `SMALL_ATTRIBUTES` stays 8. Above 128, sorting as before.
- **Namespace bindings in streams.** Under `copies_names` each `xmlns` copied
  its prefix and URI into fresh strings (the "left for namespaces" item of
  the small-chunk series). `bind` now copies into strings kept from
  unwound bindings (at most 32, each at most 256 bytes), charging
  `max_owned_bytes` exactly as `Budget::copy` did, so limit acceptance is
  unchanged.
- **Namespace URI check.** `uri::has_scheme` (libxml2's `xmlParseURISafe`
  warning check on every declaration) now runs over one 256-entry class
  table, and the parser remembers the last URI (up to 64 bytes) and its
  result. Both live in a lazily boxed `Declarations`: 56 bytes inline in
  `ParserState` cost the tiny reader 1.4%.
- **Event rewraps in the stream.** In `drive_chunk` (8 KiB push),
  `parse_valid`'s `map_err` and the caller's `?` (`Try::branch`) each copied
  the 88-byte `Result<Option<Event>>`, partly through overlapping
  misaligned 4-byte loads of a just-stored value. One reload was 117 of the
  158 `drive_chunk` samples, about 16% of push mixed. `match` removes both
  copies: push mixed -4.3% instructions, -6% cycles (median of 5, back to
  back). `drive_tokens` (small chunks) had the same `?`.
- **Attribute lists sized once from the tag's end scan.** The slice reader
  finds a start tag's end with `tag_close` (`memchr3` to a quote, `memchr`
  to its partner) before parsing it, so it already passes every quoted
  value. `tag_close_counting` returns that count with the end, and
  `ParserState::expect_attributes` sizes a fresh list for it (exact, capped
  at `EXPECTED_ATTRIBUTES` = 64). A list grown 4 -> 8 -> 16 had cost a
  12-attribute tag two `realloc`s and copies of 80-byte attributes: an
  exact lldb trace of one such tag went from 10,435 to 8,019 instructions,
  2,257 of them allocator work. The borrowed DOM keeps the list, so it also
  keeps no slack: peak RSS attrs12 9.13 -> 7.68 MB (-16%), flat 5.19 ->
  4.21 MB (-19%). This is the measured form of the rejected "reserve per
  `=`" below: that count was a second scan, this one is free. Streams
  recycle their lists, so they need no count.
- **`name_hash` without a loop.** The first and last 8 bytes of the local
  name (fixed-size loads; names under 8 bytes fold bytewise) instead of an
  8-byte-step fold over the whole name: attrs12 reader -2.8%, push -3.5%. A
  variable-length `copy_from_slice` into a zeroed word was +4..+8% (it
  calls `memcpy`).

Combined, against `237f28771`, 20 documents (tiny: 200,000):

| Fixture | DOM | Owned | Reader | Push 8 KiB | Buffered 8 KiB |
|---|---:|---:|---:|---:|---:|
| tiny | -0.12% | -0.05% | +0.13% | -1.62% | noise |
| flat | +0.38% | -11.35% | +0.15% | -0.54% | +0.40% |
| attributes (128/tag) | -15.95% | -15.19% | -16.86% | -15.06% | -13.69% |
| attrs12 | -28.39% | -27.37% | -29.61% | -17.16% | -13.36% |
| namespaces | -2.24% | -5.55% | -0.34% | -13.22% | -9.79% |
| normalized | -0.35% | -7.04% | +0.17% | -1.54% | +0.52% |
| unicode | -0.23% | -6.27% | +1.52% | -0.60% | +0.15% |
| mixed | +1.42% | +0.51% | +1.40% | -3.03% | +0.67% |

The tiny column is against the previous step of this change (the last two
items), at 200,000 documents. Reader unicode's +1.5% is unexplained: exact
traces of single tags of that fixture, allocator included, are 2,953
instructions without the sizing and 2,868 with it, so neither the tag path
nor the allocator accounts for it. Mixed (no attributes) is within
the spread of repeated runs (+0.23..+1.4%).

Small chunks: push namespaces/7 -9.99%, mixed/7 -1.20%, normalized/7
-1.08%, buffered mixed/7 +0.08%. NOENT DTD rows: dom dtd-attrs -0.40%,
push dtd -0.37%, owned dtd-refs +0.77% (within its run-to-run spread).
Owned tiny's +1.18% (about 110 instructions) is the one recycle per
23-byte document.

Measured and not kept:

| Change | Result |
|---|---|
| Borrowed DOM keeps exact-size lists (reader reuses its scratch list, the DOM gets an exact copy) | 160,000 two-attribute elements: peak RSS 115.6 -> 89.8 MB (-22%), but DOM instructions +1.7..+2.5%, tiny +9% |
| The same copy moved element by element instead of `append` | flat +5.4% |
| Fresh lists reserve exactly one slot | flat -2.9%, RSS -19%, but namespaces +13% (regrowth 1 -> 4) |
| Fresh lists reserve one slot per `=` left in the tag (capped at 16) | attributes +6.5%, namespaces +2.8% (a second scan; the kept count comes free from `tag_close`) |
| `tag_close` over 64-byte blocks of a quote/`>` bitmask (`[u8; 64]` compare flags folded 8 at a time by a multiply: about 1.2 instructions a byte with SSE2, AVX2 or NEON; safe Rust has no movemask) | attributes -2.5%, flat +1.7%, others ±0.6%: values in real tags are short, so `memchr` calls already skip them; a structural index pays off only for long tags |
| Hash table from 5 attributes / pairwise up to 12 | +4.6..+6.8% (see above) |

#### One attribute store per borrowed document

`dom::NodeKind::Element` held an `Element` with its own `Vec`: one
allocation per element with attributes. `Document` now keeps every
attribute in one `Vec` in document order; a record holds its `u32` range,
and the reader gets its emptied list back, so elements allocate nothing.
This is a breaking API change: `NodeKind::Element` carries the `Name`,
`Node::attributes()` is unchanged, and `Node::element()` returns a borrowed
`Element` (what `Writer` events take) without copying.

Against the previous step (counted sizing), and all of this change against
`237f28771`; DOM instructions per document, then peak RSS:

| Fixture | Store alone | Total | RSS `237f28771` | RSS sizing | RSS store |
|---|---:|---:|---:|---:|---:|
| tiny | +2.24% | +2.09% | | | |
| flat | -9.70% | -9.54% | 5.14 MB | 4.21 MB | 4.21 MB |
| attributes (128/tag) | -0.58% | -15.81% | 4.10 MB | 3.98 MB | 3.93 MB |
| attrs3 | -7.65% | -6.91% | 6.54 MB | 6.19 MB | 6.13 MB |
| attrs6 | -6.06% | -22.04% | 7.67 MB | 6.82 MB | 6.65 MB |
| attrs12 | -3.30% | -30.80% | 9.11 MB | 7.68 MB | 7.45 MB |
| namespaces | -3.93% | -6.45% | 5.28 MB | 4.73 MB | 4.77 MB |
| normalized | -6.57% | -6.26% | 5.39 MB | 4.46 MB | 4.46 MB |
| unicode | -5.96% | -6.79% | 5.28 MB | 4.39 MB | 4.41 MB |
| mixed | +1.27% | +0.58% | 6.13 MB | 6.21 MB | 6.23 MB |
| text | noise | noise | 2.70 MB | 2.75 MB | 2.77 MB |

160,000 two-attribute elements: 115.54 -> 89.74 -> 89.55 MB. The memory
came from the sizing; the store's gain is instructions.

- The store must be reserved up front. Grown by doubling, it held the old
  and new buffers at once: attrs12 9.50 MB, attrs6 8.70 MB.
- The reserve is the `=` count, taken in one pass with the `<` count that
  sizes the nodes (`escape::count_pair`), at most one per five input bytes
  (` a=''`). One `memchr2` loop over both cost mixed +2.7%; `u8` counters
  summed per 64-byte block cost text +18%; per-lane `u8` counters summed
  every 255 blocks cost nothing measurable.
- When the first list already holds the counted attributes it becomes the
  store; allocating one anyway cost tiny +9%.

Not attempted, with reasons:

- `str` boundary checks on every token slice (`is_char_boundary`, about 5%
  of DOM mixed/unicode samples) and `from_utf8` per buffered token: with
  `forbid(unsafe_code)` they are the only safe ways to get a `&str`.
- The DOM record size (`NodeKind` is public and inline in every record).

### Safe SIMD kernels (2026-10-26, from `bdb4788e0`)

`#![forbid(unsafe_code)]` rules out `core::arch` intrinsics: calling a
`#[target_feature]` intrinsic needs `unsafe` even with NEON enabled, and
`std::simd` is nightly-only. What is left is plain Rust that LLVM
vectorizes. A fixed block from `as_chunks::<N>()` folded with a bool
`any | test(b)` compiles to NEON compares, `orr` and one `umaxv`. Byte
masks built with `wrapping_neg` and plain-Rust movemask emulation (about
60 instructions per 16-byte mask) don't vectorize well.

Equivalence: a digest tool linked against `bdb4788e0` and this tree hashes
1,884,742 outputs:

- inputs: 17,040 synthetic files with special bytes at block edges in text,
  attributes, comments, CDATA and the prolog; the benchmark fixtures; the
  fuzz corpus; `tests/fixtures`; XMLTS;
- flags: 0, RECOVER, NOENT, NOENT|DTDATTR, NOBLANKS, RECOVER|NOENT;
- surfaces:
  - DOM and owned `save::to_vec` plus `errors()`, and owned saves in UTF-8,
    ISO-8859-1, UTF-16 and US-ASCII, each with and without FORMAT;
  - slice-reader events with `position()`;
  - push at chunk sizes 1, 7 and 64 KiB, with origins;
  - a buffered reader at capacity 13;
  - `encode_entities` (Xml, Ascii, Html) and `encode_special_chars`.

Every output is byte-identical. Planted screen bugs give 52,235 diffs
(`invalid_char`) and 92 diffs (a `\r` dropped from the save screen), so the
inputs reach the block paths.

- `escape::invalid_char` (every token; whole slice-reader input). Text
  shorter than 16 bytes still uses the table. Longer text is screened in
  128-byte blocks, then 64-byte blocks, for C0 controls and `EF`. A hit is
  re-checked with a branch-free test for `EF BF BE/BF` over three shifted
  views of the block, because `EF` alone is common (U+F000..U+FFFF, CJK
  punctuation). Only a confirmed block is searched.
- `escape::find_byte` (shared by `save::Out::text` and `save::escape_into`):
  - Runs under 16 bytes, and a marked first byte, use the exact test.
  - Longer runs are screened in 16-byte blocks by a superset test, and a
    block that passes is searched exactly.
  - `Out::text` gets exact `SPECIAL` tables from the same `const fn` as its
    screen.
  - A run of non-ASCII characters is written by the out-of-line
    `Out::encoded` in one loop, instead of one `chars().next()` per
    character.
  - `char_reference` is inlined, so hex references divide by a constant 16.

Parse, instructions (min of 3):

| Workload | Instructions |
|---|---:|
| dom cjk (576 KB, CJK text) | -41.70% |
| push cjk | -40.49% |
| reader text | -6.43% |
| push text | -6.36% |
| dom text | -5.55% |
| svg, unicode, mixed, push svg/7, buffered svg, owned attributes, tiny | within ±0.24% |

Save and escape (owned document parsed once, `to_vec` repeated; `save` =
default options, which escape non-ASCII as `&#x..;` when no encoding is
declared; `save_utf8` = UTF-8 output):

| Workload | Instructions | Cycles |
|---|---:|---:|
| save text | -79.43% | -66.26% |
| save cjk | -34.85% | -33.54% |
| save unicode | -11.70% | -14.36% |
| save_utf8 cjk | -58.33% | -50.54% |
| save svg | +0.21% | -1.45% |
| save attributes | +0.26% | +0.77% |
| save mixed (1–3 byte texts) | +1.62% | +0.28% |
| save tiny | -0.33% | -2.85% |
| `encode_entities` text | -77.66% | -68.35% |
| `encode_entities` attributes | -73.47% | -62.91% |
| `encode_entities` svg | -19.43% | -20.92% |
| `encode_entities` Ascii cjk | -37.51% | -33.93% |
| `encode_entities` Html mixed | -5.57% | -5.00% |
| `encode_entities` tiny | -3.88% | -5.13% |

Measured and dropped:

- SWAR movemask for `tokenizer::tag_close`: 2.5× slower than `memchr`.
- A cheap superset screen for `invalid_char` without the `EF BF` re-check:
  pretty-printed documents have a newline or `EF` in most 64-byte blocks
  (svg 51%, dtd 98-100%).
- A `find_byte` block loop written as `filter` + `find_map`, or as a `for`
  loop with a running offset: `position` over the blocks is 5 points better
  on save text.
- A screen-only first check, which looked up the first byte twice
  (cjk +8.6%).
- The non-ASCII run inlined into `Out::text`: cjk -37%, but text, svg and
  attributes +2%.
- `find_byte` for the attribute arm of `needs_normalization` (one pass
  instead of `memchr3` + `memchr`): attributes, svg, namespaces and tiny
  -0.03..-0.33% instructions. Too small to keep.

`from_utf8` can't be skipped or fused with the screen: it is the only safe
way to get a `&str`.

### Start tags and node links (2026-10-22, from `10757c81c`)

Instruction counts (`instructions retired` from `/usr/bin/time -l`, min of
3) of a parse-only driver linked against `10757c81c` and this change, same
fixtures, identical output; rustc 1.97.0, thin LTO, 1 CGU. The host ran at a
load average near 29, so cycles are not reported. Changes:

- `TagScanner::scan_name` is one table pass: `NAME_BYTES` gives `:` the
  START and CONTINUE classes, so validity is one AND of classes and the
  QName split uses the last colon seen in the pass.
- The duplicate-attribute check takes a single attribute without comparing,
  and up to `SMALL_ATTRIBUTES` attributes by `(namespace ID, local name)`
  pairs. `resolve_attribute` skips resolution for unprefixed names other
  than `xmlns`. Two or more attributes go to the out-of-line
  `resolve_attributes`: with the pair array inline in `start_element`,
  attribute-free documents paid for it (reader mixed +1.24%, bisected;
  out of line -0.64%, svg/attributes unchanged).
- `dom::NodeId` stores index + 1 in a `NonZeroUsize`, so each of a record's
  four `Option<NodeId>` links is one word (32 B less per record).
  `OwnedNodeId` keeps its raw slot, so `from_parts` still accepts any slot.

| Workload | Instructions |
|---|---:|
| dom svg | -5.86% |
| dom attributes | -4.64% |
| dom flat | -2.06% |
| dom tiny | -1.08% |
| dom mixed | -0.82% |
| dom namespaces | -0.56% |
| dom unicode | -0.32% |
| owned svg | -4.39% |
| owned flat | -1.07% |
| owned namespaces | -0.37% |
| owned tiny | -0.38% |
| reader svg | -6.32% |
| reader flat | -1.95% |
| reader namespaces | -0.69% |
| push svg/65536 | -5.48% |
| push namespaces/7 | -1.17% |
| push flat/7 | -1.05% |

Peak RSS of a DOM parse of the 2.5 MB SVG fixture drops from 40.98 to
38.42 MB (-6.2%).

Measured and rejected (don't retry):

| Change | Result |
|---|---|
| Reserve attributes from a count of `=` in the tag | svg +1% (the first growth already reserves 4) |
| 256-entry class table in `short_value` | attributes +1.1% |
| Computing `local` eagerly in the duplicate check, or the pair array without the single-attribute case | flat +0.9% |
| Duplicate check for 2+ attributes inline in `start_element` | reader mixed +1.0% (no attributes) |
| Out-of-line colon split (memchr / scalar) | namespaces +0.9% / +1.4% |
| `&raw[value_start..][..length]` value slice | worse than `&raw[value_start..cursor]` |
| Owned nodes reserved from a full `<` count (as `Document` does) | owned svg -7.1%, but text +8.6%, mixed +1.5%, svg peak RSS +34% |

The owned builder keeps its sampled estimate (two nodes per `<` in the
first 16 KiB, scaled to the input) but no longer caps it at 4096 nodes,
only at `max_events`: owned svg -3.20%, mixed -3.01%, flat -1.33%,
namespaces -1.07%, text and tiny within 0.13%; svg peak RSS 116 -> 72 MB
(-38%; regrowth held old and new buffers at once), mixed -23%, flat -10%.
Unlike the full count, the sample keeps the scan off text-heavy input.

`publish_replacement` and `publish_physical` are `inline(always)`, as PGO
inlines them: NOENT DOM dtd-nested -2.15%, dtd-refs -2.60%, dtd -0.22%; no
other row moved by more than 0.4%. Making `reserve_frame` `inline(always)`
on top of that changed nothing. `ContentControllerCore::next_stable` checks
its pending entity marker before taking it (an empty `Option::take` still
moved the slot for every token): NOENT dtd-nested dom -1.65%, owned -1.58%,
reader -2.17%, dtd-refs dom -1.41%. The same guard in `acknowledge`
(streamed path) moved nothing.

Profile-guided optimization (driver build only, `-Cprofile-generate` /
`-Cprofile-use` on rustc 1.97.0, merged with the Command Line Tools'
`llvm-profdata`):

| Training set | Rows trained on | Held-out rows |
|---|---|---|
| Every row measured here | -3% (dom mixed) to -28% (buffered dtd-nested); dom svg -12.5%, push svg -25.6%, dom dtd -15.8% | — |
| attributes, unicode, normalized, dtd-attrs only | — | dom/push/reader -5..-11%; owned svg +5.9%, push dtd-refs +4.7%, dom mixed +3.1% |

PGO pays only when training covers every surface a build serves. Surfaces
it never saw get worse. That suits the binaries this repo builds
(`yaxmllint`, `yaxml-capi`, `yaxml-py`), not the library crate, which
downstream users compile themselves. Most of its gain is block layout and
hot/cold splitting, which source attributes can't express.

`./pgo.sh` builds the PGO `yaxmllint` (harness/target/pgo/use/release):
it trains on every fixture under 12 option sets (default, `--stream`,
`--noent`, `--noent --stream`, `--dtdattr`, `--loaddtd --valid`,
`--noblanks`, `--recover`, `--html`, `--c14n`, `--xpath`, `--format`), 20
documents a run, and prints each run's instructions against the plain
release build. Results, 2026-10-22, the trained runs themselves:

| Fixtures | Instructions |
|---|---|
| dtd family (5 fixtures x 12 sets) | -13% to -27% |
| flat, mixed, namespaces, normalized, unicode | -11% to -27% (`--format`/`--noblanks` most) |
| attributes | -6% to -19% (`--html`) |
| deep (900 B) | -3% to -30% (`--format`) |
| tiny (23 B, process-start dominated) | -1.3% to +0.3% |
| text (500 KB of character data, memchr-bound) | +1% to +8% (`--c14n` worst), -5% under `--html` |

DTD rows: the NOENT dtd-nested DOM gap (about 2x libxml2's instructions)
is per-reference replay. Every reference rescans its cached `Piece`s
through the tag scanner, with the work, frame and catalog ledgers per
token. libxml2 parses an entity once and copies its node list. Copying in
the DOM would mean rewriting each copy's origins (invocation and
reference), re-merging text at the boundaries, and charging every ledger
exactly as replay does. Buffered dtd-nested spreads its cost over the
session layers (prepare 14%, lend 9%, `lend_current` 7%, drive 7%+7%).
The scratch copy of each replacement token (2.5%) is forced by the
catalog borrow that publication takes. Merged-text and node growth in
NOENT DOMs (malloc about 8%) charge `max_owned_bytes` (text) or follow
expansion the `<` hint can't see.

Not attempted, with reasons:

- Pre-sizing the owned pool. Pool growth charges `max_owned_bytes`
  cumulatively, so another reservation schedule changes which documents
  pass near the limit.
- Removing the copies in `ParserState::bind`. Its charges feed the same
  ledger.
- Removing the per-element attribute `Vec` (malloc is about 11% of DOM svg).
  The public `Attributes::Owned(Vec)` layout fixes it.
- An end-tag compare-first path. `end_element` already compares against
  the open name before rescanning.

Buffered pull, three structural costs per event (64 KiB `BufReader`,
instructions; cycles moved the same way or more):

1. Stack probes. `StreamingSession::start_dtd` and the subset-to-content
   handover (`DtdSession::start_content`) were inlined into
   `prepare_inner`, which every buffered event calls. Their controller
   moves gave it an 18 KiB frame, probed page by page on each call.
   Out of line, the frame is 480 B. `Reader::read_session` had the same
   problem through `Reader::start_content`. Buffered DTD rows -3% to -5%;
   reader and DOM DTD rows -0.4% to -0.6%.
2. Event rewrapping. `lend_plain` moved its event through
   `and_then`/`ok_or_else`/`map_err`/`?`, and each layout change was an
   88 B copy, partly through misaligned 4-byte stores that stall store
   forwarding. A `match` and inlined `parse_event` (plain), `lend_current`
   and `lend` (DTD) cut those copies. Plain rows -1% to -5%; DTD rows
   -3% to -4%.
3. Unscreened copies. A buffered token must be copied out of
   `fill_buf`, because `position()` equals the bytes consumed from the
   source after every event. `adopt` copied it with `append_slice`, which
   leaves it unscreened, so `validate` ran `invalid_char` on every token.
   Tokens of 16 bytes or fewer are now copied and screened in one pass
   (`screened_push`, the small-run path's loop). mixed -7.8%, flat -4.4%;
   a 32 B threshold moved normalized -1.3% but namespaces +0.7% and
   text +0.6%.

Together, `buffered` against the start of the series:

| Fixture | 64 KiB | 7 B |
|---|---:|---:|
| mixed | -12.78% | -4.13% |
| flat | -7.99% | -3.07% |
| normalized | -5.81% | -2.20% |
| unicode | -4.53% | -1.90% |
| deep | -2.80% | -1.23% |
| namespaces | -2.72% | -1.59% |
| tiny | -1.71% | -1.67% |
| attributes, text | -0.1% to +0.4% | -0.2% |
| dtd-nested (NOENT) | -7.65% | -7.65% |
| dtd-refs (NOENT) | -7.35% | — |
| dtd (NOENT) | -6.07% | — |
| dtd-attrs (NOENT) | -4.19% | — |

DOM, owned, reader and push rows stayed within ±0.4%. Push tiny is +0.1%
at 100k documents, and its 20k-document runs drift ±0.7% with binary
layout.

#### Entity references after a DOCTYPE (same day)

Per-unit instructions (difference of 20- and 40-iteration runs, 20,000
units each, NOENT; the helper's dom/reader modes) on micro-fixtures:

| Unit | libxml2 dom | yaxml dom | libxml2 reader | yaxml reader |
|---|---:|---:|---:|---:|
| `<p>zz</p>`, no DOCTYPE | 2704 | 1762 | 2726 | 1441 |
| `<p>zz</p>` after a DOCTYPE | 2712 | 2441 | 2729 | 2092 |
| `<p>&z;</p>`, `z` = `zz` | 3379 | 3465 | 3287 | 3116 |
| `<p>&z;</p>`, `z` = `<q/>` | 3419 | 3772 | 3987 | 3382 |

So a single reference costs about 900-1000 units over the inline text,
spread over the entity frames, ledgers and publication layers with no
function above 8% self. `dtd-nested`'s remaining DOM gap is libxml2
copying an entity's parsed nodes on every later reference
(`xmlDocCopyNode`) where yaxml replays the cached pieces. Of a replayed
token, the parser's publication (`start_element`, `end_element`, name
scans, normalization checks) is about 7% of the DOM parse; the per-token
ledger calls (work, expansion, amplification, depth) are the rest. A
DOM-side subtree copy was first estimated to save at most 7-10%; recorded
expansions (below) replace the whole replay machinery instead, at the
event level.

Two small changes (`read_session` handles only the content phase, with the
DOCTYPE phase in a cold `read_declarations`; a resolved nested reference
no longer copies its spelling into `scratch` unless it keeps a reference
node), instructions:

| Fixture (NOENT) | DOM | Owned | Reader |
|---|---:|---:|---:|
| dtd-nested | -2.36% | -2.38% | -3.08% |
| dtd-refs | -0.63% | -0.58% | -0.75% |
| dtd | -0.46% | -0.42% | -0.50% |
| dtd-attrs | -0.29% | -0.26% | -0.36% |

DTD-free DOM and reader rows did not move (±0.16%).

#### Recorded expansions (same day)

Deleting every ledger call from the replay path saved only 2-7%
(instructions), so a single headroom counter could not pay on its own:
the cost is the replay machinery (pieces, frames, origins, publication).
Parsing `dtd-nested` with every `&x;` written out inline costs 46.29M
instructions per document against 101.12M with references (libxml2
49.97M).

src/dtd_controller/content/template.rs records the events an eligible
top-level reference publishes from stable input under NOENT, with their
origins and owned charges and what the expansion charged to every ledger,
and replays them at later references of the same entity. A replay first
checks that every ledger has room for the whole expansion. Within one
reference every counter only grows, so when the totals fit no check
inside could have failed, and the ledgers are charged at once. When they
don't fit, the reference is expanded as before, so the failing ledger,
error and offset stay the same. Owned bytes are charged per replayed event,
as the expansion charges them. Origins are renumbered from the new
reference and invocation. Expansions that depend on context are always
expanded: prefixed names (other than `xml`), namespace declarations,
instructions, references resolved by name, kept forms, errors or warnings.
A template is used only when the in-scope default namespace is identical,
including whether it is owned. Each recording is capped at 16 KiB, and all
recordings together at 1 MiB.

| Fixture (NOENT) | DOM | Owned | Reader |
|---|---:|---:|---:|
| dtd-nested | -37.19% (cycles -27.02%) | -37.45% (-26.09%) | -49.26% (-33.40%) |
| dtd-refs | -16.69% (-13.81%) | — | -21.02% (-17.36%) |
| dtd | -16.40% | -21.34% (-22.61%) | — |
| dtd-attrs, dtd-decl | -0.04%, -0.22% | — | — |

DOM `dtd-nested` is now 63.5M instructions per document (libxml2
49.97M, inline 46.29M). Without NOENT, the DTD rows gain 0.15-0.63%
instructions with cycles flat, and DTD-free rows stay within ±0.08%. An
inline guard in front of an out-of-line `reuse` body was worse
(+1.1-1.9%). tests/internal/templates.rs compares templates on and off
(the test-only `TEMPLATES` switch) on the reader and both DOMs: events,
origins, errors and saved output, for every value of each ceiling up to
256 below its threshold. Deliberately breaking any remaining precheck,
the owned charges, origin rebasing or invocation numbering fails it.

### Small-chunk push (2026-10-20, `37f104e` → `5cc5929`)

Ratios are **libxml2 median / yaxml median** of parse plus destruction per
document, main (`37f104e`) → this series (`5cc5929`), with the min–max of
the per-pair ratios after. Method as in the sixth series: release
`parse_bench` of both revisions and the static libxml2 2.15.4 helper under
`parse_benchmark`, both revisions back to back per workload, 9 alternating
pairs per 8 KiB row and 21 per small-chunk row; rustc 1.97.0. Apple M1 Max
shared with other jobs (load average 4-30 during the matrix, up to 100 while
tuning). Repeated runs of one binary move a row by about ±2%, so changes
under 3% on rows this series did not touch are noise. yaxml leads in **65
of 65** workloads (the DTD family is [below](#dtd-heavy-parsing-2026-10-20-dtd-fixture-family));
`mixed` push/7 goes from 0.93 to **1.09** and `namespaces` push/7 from
0.95 to **1.05**. Every small-chunk row is 2-18% faster; no 8 KiB row moved
beyond noise.

| Fixture | DOM | Owned | Reader | Push | Buffered |
| --- | ---: | ---: | ---: | ---: | ---: |
| tiny | 3.61 → **3.55** (3.48–3.65) | 2.19 → **2.22** (2.12–2.29) | 4.15 → **4.12** (4.06–4.25) | 1.50 → **1.62** (1.52–1.66) | 2.19 → **2.26** (2.23–2.31) |
| flat | 1.32 → **1.33** (1.31–1.35) | 1.18 → **1.17** (1.15–1.18) | 1.43 → **1.42** (1.41–1.45) | 1.03 → **1.02** (1.01–1.05) | 1.06 → **1.08** (1.06–1.09) |
| text | 2.94 → **2.92** (2.87–2.98) | 2.48 → **2.47** (2.40–2.59) | 1.29 → **1.29** (1.13–1.31) | 1.14 → **1.13** (1.12–1.15) | 1.28 → **1.27** (1.24–1.29) |
| attributes | 2.09 → **2.09** (2.03–2.13) | 1.79 → **1.79** (1.77–1.82) | 1.40 → **1.41** (1.40–1.42) | 1.08 → **1.09** (1.02–1.09) | 1.40 → **1.39** (1.38–1.41) |
| namespaces | 1.56 → **1.56** (1.54–2.16) | 1.33 → **1.32** (1.31–1.33) | 1.88 → **1.88** (1.87–1.91) | 1.10 → **1.10** (1.09–1.11) | 1.42 → **1.43** (1.42–1.44) |
| normalized | 1.59 → **1.57** (1.54–1.59) | 1.47 → **1.46** (1.44–1.51) | 1.75 → **1.73** (1.70–1.75) | 1.20 → **1.21** (1.20–1.23) | 1.48 → **1.49** (1.46–1.53) |
| unicode | 1.34 → **1.34** (1.33–1.37) | 1.18 → **1.16** (1.14–1.19) | 1.62 → **1.61** (1.60–1.63) | 1.01 → **1.01** (1.00–1.03) | 1.26 → **1.27** (1.26–1.28) |
| deep | 1.18 → **1.20** (1.16–1.26) | 1.11 → **1.10** (1.08–1.15) | 1.95 → **1.93** (1.90–2.08) | 1.05 → **1.06** (1.04–1.37) | 1.27 → **1.33** (1.31–1.41) |
| mixed | 2.18 → **2.17** (2.15–2.22) | 1.81 → **1.81** (1.75–1.87) | 2.69 → **2.73** (2.67–2.84) | 1.28 → **1.28** (1.25–1.38) | 1.75 → **1.72** (1.70–1.74) |
| dtd-decl | 1.25 → **1.27** (1.27–1.29) | 1.24 → **1.27** (1.24–1.39) | 1.38 → **1.42** (1.39–1.46) | 1.23 → **1.25** (1.23–1.28) | 1.25 → **1.27** (1.24–1.30) |
| dtd-refs | 0.55 → **0.55** (0.54–0.55) | 0.60 → **0.60** (0.60–0.61) | 0.79 → **0.79** (0.78–0.83) | 0.92 → **0.92** (0.90–0.93) | 0.40 → **0.42** (0.42–0.44) |
| dtd-nested | 0.36 → **0.36** (0.35–0.36) | 0.37 → **0.37** (0.37–0.38) | 0.66 → **0.66** (0.66–0.67) | 1.29 → **1.29** (1.28–1.33) | 0.39 → **0.41** (0.41–0.41) |
| dtd-attrs | 1.20 → **1.21** (1.19–1.22) | 1.07 → **1.08** (1.06–1.70) | 1.26 → **1.26** (1.21–1.27) | 0.88 → **0.87** (0.86–0.88) | 0.89 → **0.92** (0.91–1.20) |
| dtd | 0.59 → **0.59** (0.58–0.59) | 0.58 → **0.57** (0.55–0.57) | 0.76 → **0.75** (0.74–0.76) | 0.77 → **0.76** (0.76–0.77) | 0.50 → **0.53** (0.52–0.53) |

| Small chunks | Push 1 | Push 7 | Buffered 1 | Buffered 7 |
| --- | ---: | ---: | ---: | ---: |
| tiny | 1.80 → **1.92** (1.57–2.03) | 1.45 → **1.55** (1.46–1.61) | 2.68 → **2.72** (2.44–2.85) | 2.17 → **2.29** (2.20–2.41) |
| text | 1.02 → **1.14** (1.10–1.17) | 1.03 → **1.22** (1.21–1.29) | 2.24 → **2.34** (2.31–2.39) | 1.68 → **1.87** (1.85–1.88) |
| namespaces | 1.03 → **1.13** (1.12–1.14) | 0.95 → **1.05** (1.03–1.07) | 1.99 → **2.03** (2.00–2.07) | 1.53 → **1.67** (1.66–1.70) |
| normalized | 1.12 → **1.25** (1.23–1.27) | 0.99 → **1.15** (1.13–1.17) | 2.29 → **2.34** (2.28–2.38) | 1.68 → **1.83** (1.79–1.86) |
| mixed | 1.07 → **1.23** (1.21–1.26) | 0.93 → **1.09** (1.06–1.13) | 2.53 → **2.62** (2.57–2.67) | 1.80 → **1.99** (1.97–2.05) |

Retired instructions and cycles per document (millions; instructions are
the minimum, cycles the median, of the difference of N- and 2N-document
runs, `/usr/bin/time -l`, three runs; `tiny` in thousands):

| Workload | libxml2 | main | this series | main cycles | cycles |
| --- | ---: | ---: | ---: | ---: | ---: |
| tiny push 1 | 23.46k | 14.23k | 13.35k | 2.86k | 2.61k |
| tiny push 7 | 15.38k | 10.36k | 9.96k | 2.29k | 2.21k |
| text push 1 | 124.48 | 131.09 | 118.09 | 20.06 | 17.77 |
| text push 7 | 27.12 | 27.39 | 25.11 | 5.97 | 5.12 |
| namespaces push 1 | 82.07 | 81.63 | 75.13 | 15.18 | 13.75 |
| namespaces push 7 | 40.94 | 42.69 | 39.23 | 9.11 | 8.21 |
| normalized push 1 | 63.72 | 63.86 | 57.77 | 10.74 | 9.64 |
| normalized push 7 | 27.26 | 29.17 | 26.38 | 5.79 | 4.94 |
| mixed push 1 | 38.52 | 36.69 | 32.93 | 6.38 | 5.59 |
| mixed push 7 | 14.80 | 16.48 | 14.50 | 3.14 | 2.71 |

Instructions did not predict time on this path: the M1's CPU counters
(`xctrace` CPU Counters, "CPU Bottlenecks") show about 25% of `mixed`
push/7 cycles lost to instruction delivery, and several changes that
removed instructions were slower (below). Stalls were found from the
leaf addresses of an `xctrace` Time Profiler run of a throwaway example
feeding 7-byte chunks, symbolized with `atos -i` (inline chains) and read
against `otool -tv`; exact per-feed instruction traces came from lldb
single-stepping, as before. Root causes:

- **One append per scan.** The tokenizer appended each lexical step's run
  separately, so a 7-byte chunk crossing a markup prefix or a quote paid two
  or three appends. It now scans all steps first and appends
  `input[..cursor]` once per call (`classify` already reads the token as
  buffer followed by input).
- **A copy call per append.** Each run went through `extend_from_slice`,
  that is libsystem `memmove`, about 45 instructions plus a far call for
  seven bytes. Runs of up to 8 bytes are appended through `Vec::extend` of
  a mapped iterator, which also ORs each byte's `escape::suspect` class
  into `Tokenizer::screened`; a token built only from such runs skips
  `invalid_char`, which was about 5% of `mixed` and `namespaces` push/7
  cycles. Longer runs (and adopted tokens) clear the flag, so they are
  screened whole as before; `str::from_utf8` stays per token.
- **A store-forwarding stall.** `ready: Option<(TokenKind, TokenSpan)>`
  was built through misaligned 16-byte stack copies that the following load
  only partly overlapped; that one instruction was 7% of `mixed` push/7
  samples. The kind and the span are now separate fields.
- **Vector state for other encodings.** `SourceEncoding::source_length`
  inlined into the token loop hoisted NEON constants into every call's
  prologue (eight extra saved registers); the non-UTF-8 width is now out
  of line (`mixed` push/7 -4% instructions).
- **Frame size.** `validate` was a call per token and is now inlined
  (-3% instructions); the DTD session loop of `StreamingSession::drive`
  (only reached after a DOCTYPE) is out of line, so the plain stream's
  delivery frame saves fewer registers (-4% cycles on push/7).

Tried and rejected, by cycles: `inline(always)` on `advance_inner` (-1.3%
instructions, +4% time), `memchr` wrappers out of line, scalar loops for
haystacks under 16 bytes (mixed within noise), `drive_chunk` out of line
(+2% cycles on push/7, -2% on 8 KiB push), the scan state kept in a local
across steps, a one-pass scan of short tag rests, and copying short runs
with `extend(iter().copied())` (it becomes `memcpy` again).

Remaining: `namespaces` push is bounded by work shared with 8 KiB chunks
(push/8192 is 1.10): each `xmlns` binding copies its prefix and URI
(`ParserState::bind` under `copying_names`), two or three `malloc`/`free`
pairs per element, about 8% of `namespaces` push instructions; reusing the
binding strings' capacity would raise every `namespaces` push row.

### Current matched results (2026-10-19, sixth series)

Ratios are **libxml2 median / yaxml median** of parse plus destruction per
document: the fifth-series merge (`4a99833`, rustc 1.95) → main (`7b2fb0f`,
rustc 1.97.0 as pinned by rust-toolchain.toml), with the min–max of the
per-pair ratios after. Since the fifth series main gained DOM editing and
copies, structured diagnostics, streaming save and `TextWriter`, the public
DTD model (`valid::Dtd` owns entity storage), TextReader `NOBLANKS`, reset
and the boxed lent storage. Method as before: 9 alternating pairs per
workload with both revisions back to back; every small-chunk row, `flat`,
`unicode`, `deep`, `normalized`, `mixed` and `tiny` DOM/reader were repeated
with 21 pairs (`mixed` buffered/1 and `namespaces`/`normalized` DOM a third
time), which the table shows. Apple M1 Max shared with other jobs (load
average 9-28). yaxml leads in **63 of 65** workloads; the losses are the
known `namespaces` push/7 (**0.98**) and `mixed` push/7 (**0.94**). No row
lost more than 2% against the fifth series; `normalized` DOM and owned are
1.8% slower in both runs while retiring 1.7% and 0.8% fewer instructions.

| Fixture | DOM | Owned | Reader | Push | Buffered |
| --- | ---: | ---: | ---: | ---: | ---: |
| tiny | 3.48 → **3.69** (3.50–3.91) | 2.21 → **2.38** (2.33–2.47) | 3.99 → **4.23** (4.09–4.38) | 1.52 → **1.54** (1.46–1.62) | 2.21 → **2.23** (2.19–2.27) |
| flat | 1.34 → **1.33** (1.30–1.37) | 1.18 → **1.18** (1.16–1.20) | 1.42 → **1.41** (1.32–1.65) | 1.04 → **1.03** (1.01–1.06) | 1.05 → **1.04** (1.01–1.08) |
| text | 2.95 → **2.96** (2.89–3.02) | 2.56 → **2.56** (2.40–2.88) | 1.28 → **1.29** (1.26–1.30) | 1.13 → **1.16** (1.08–1.77) | 1.28 → **1.26** (1.09–1.30) |
| attributes | 2.10 → **2.09** (1.69–3.84) | 1.65 → **1.69** (1.60–1.75) | 1.41 → **1.42** (1.28–1.47) | 1.05 → **1.05** (1.04–1.06) | 1.38 → **1.39** (1.08–1.95) |
| namespaces | 1.57 → **1.56** (1.52–1.61) | 1.31 → **1.32** (1.30–1.35) | 1.89 → **1.88** (1.25–1.90) | 1.09 → **1.11** (1.08–1.12) | 1.42 → **1.42** (1.40–1.43) |
| normalized | 1.64 → **1.61** (1.57–1.63) | 1.51 → **1.49** (0.93–1.53) | 1.77 → **1.75** (1.72–1.81) | 1.22 → **1.21** (1.19–1.38) | 1.48 → **1.48** (1.45–1.53) |
| unicode | 1.34 → **1.33** (1.26–1.35) | 1.18 → **1.17** (1.14–1.30) | 1.62 → **1.61** (1.56–1.78) | 1.02 → **1.02** (0.98–1.04) | 1.26 → **1.25** (1.24–1.27) |
| deep | 1.16 → **1.16** (1.06–1.29) | 1.06 → **1.08** (1.06–1.11) | 1.80 → **1.79** (1.74–2.01) | 1.06 → **1.08** (0.99–1.09) | 1.26 → **1.26** (1.23–1.41) |
| mixed | 2.21 → **2.22** (2.14–2.29) | 1.79 → **1.83** (1.72–1.89) | 2.67 → **2.65** (2.61–2.70) | 1.27 → **1.26** (1.25–1.43) | 1.69 → **1.68** (1.56–1.71) |

| Small chunks | Push 1 | Push 7 | Buffered 1 | Buffered 7 |
| --- | ---: | ---: | ---: | ---: |
| tiny | 1.91 → **1.93** (1.86–2.04) | 1.48 → **1.48** (1.04–1.56) | 2.69 → **2.74** (2.42–2.85) | 2.18 → **2.23** (2.07–2.29) |
| text | 1.22 → **1.25** (1.23–1.27) | 1.12 → **1.15** (1.08–1.17) | 2.23 → **2.24** (2.21–2.27) | 1.66 → **1.66** (1.64–1.74) |
| namespaces | 1.13 → **1.15** (1.08–1.16) | 0.97 → **0.98** (0.95–0.99) | 1.99 → **2.00** (1.97–2.03) | 1.51 → **1.52** (1.50–1.54) |
| normalized | 1.27 → **1.30** (1.28–1.31) | 1.05 → **1.06** (1.04–1.07) | 2.27 → **2.31** (2.26–2.35) | 1.67 → **1.68** (1.65–1.70) |
| mixed | 1.19 → **1.23** (1.15–1.28) | 0.93 → **0.94** (0.87–0.97) | 2.37 → **2.44** (2.40–2.55) | 1.78 → **1.79** (1.59–2.83) |

Compiler and code effects are separated by instruction counts (per
document, difference of N- and 2N-document runs, minimum of 3) of both
revisions built with both compilers (`cargo +1.95.0 ... --ignore-rust-version`
for main). Code changes moved no workload by more than +0.9% at a fixed
compiler; 1.97 retires 1-2.5% fewer instructions than 1.95 on slice-reader,
DOM and buffered/1 rows and up to +0.9% more on `attributes` push. The
`tiny` reader drop is the boxed lent storage (`141e20b`). Timing shows no
compiler regression at this load: the matrix is within noise of the fifth
series everywhere except the `tiny` DOM, owned and reader rows, 6-8% faster (boxing).

| Workload | 4a99 1.95 | 4a99 1.97 | main 1.95 | main 1.97 | code (1.97) | compiler (main) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| tiny reader 8192 | 6.21k | 6.17k | 5.95k | 5.83k | -5.56% | -1.95% |
| tiny owned 8192 | 12.16k | 11.85k | 11.86k | 11.68k | -1.39% | -1.49% |
| flat dom 8192 | 14.29M | 13.97M | 14.25M | 13.97M | -0.00% | -1.97% |
| flat push 8192 | 11.16M | 11.12M | 11.18M | 11.14M | +0.13% | -0.36% |
| attributes push 8192 | 16.70M | 16.85M | 16.76M | 16.90M | +0.29% | +0.88% |
| namespaces reader 8192 | 23.98M | 23.59M | 23.63M | 23.42M | -0.72% | -0.88% |
| normalized dom 8192 | 22.21M | 21.83M | 22.07M | 21.83M | +0.01% | -1.09% |
| deep reader 8192 | 189.35k | 184.18k | 188.26k | 183.84k | -0.18% | -2.35% |
| mixed reader 8192 | 7.90M | 7.76M | 7.91M | 7.76M | -0.06% | -1.92% |
| mixed push 8192 | 7.49M | 7.54M | 7.56M | 7.58M | +0.53% | +0.23% |
| comments reader 8192 | 4.59M | 4.50M | 4.58M | 4.46M | -0.72% | -2.55% |
| cdata dom 8192 | 5.26M | 5.08M | 5.21M | 5.10M | +0.41% | -2.22% |
| text buffered 1 | 126.18M | 123.14M | 125.59M | 122.66M | -0.39% | -2.33% |
| mixed push 7 | 15.83M | 15.79M | 15.86M | 15.82M | +0.17% | -0.24% |
| namespaces push 7 | 41.48M | 41.15M | 41.39M | 41.16M | +0.00% | -0.57% |
| normalized push 7 | 28.13M | 28.08M | 28.13M | 28.09M | +0.03% | -0.14% |

DOM paths outside the matrix (`dombench`, a throwaway example; instructions
per iteration, same method), fifth series → main → this series, all rustc
1.97. `decl` is 2,000 internal general entities and `<r/>`; `many` adds a
reference to each; `dtd` is the `cargo bench --bench parse` fixture; save
is `save::to_vec` of an owned document (now through `to_writer`'s
32 KiB-chunked sink); XPath runs on an owned document.

| Workload | 4a99833 | main | after |
| --- | ---: | ---: | ---: |
| owned parse, decl | 27.65M | 30.58M (+10.6%) | 27.58M (-0.3%) |
| DOM parse, decl | 27.62M | 30.53M (+10.5%) | 27.58M (-0.1%) |
| owned parse, many | 74.28M | 77.12M (+3.8%) | 74.17M (-0.2%) |
| owned parse, dtd | 300.07M | 300.49M (+0.1%) | 300.68M (+0.2%) |
| DOM parse, dtd | 289.46M | 290.28M (+0.3%) | 290.37M (+0.3%) |
| save flat / mixed / namespaces | 6.85M / 5.73M / 9.84M | +0.3% / -0.7% / +0.9% | — |
| save dtd (kept entity refs) | 20.69M | -0.5% | — |
| XPath `count(//item[@a='value'])` flat | 18.67M | 0.0% | — |
| XPath `count(//p:item/q:leaf)` namespaces | 9.07M | 0.0% | — |

Root cause of the one regression: both DOM builders cloned the catalog's
`Dtd` into the document. Once `valid::Dtd` owned all declaration storage,
that clone copied every entity's name and value and rebuilt the `general`,
`parameter` and `declared` tables, about 1,500 instructions per entity.
The builders now move the finished catalog's `Dtd` out
(`Reader::take_dtd`, `StreamingSession::take_dtd`), and entity insertion
skips the lookups that `apply`'s duplicate check already excludes.

Remaining: DTD documents are far from libxml2. `xmllint --noout` (startup
subtracted) retires about 100M instructions on the `dtd` fixture against
yaxml's 300M owned, and about 10M against 27.6M for 2,000 entity
declarations. Samples spread over the entity-expansion machinery
(`TextCoordinator::drive`, `Tokenizer::advance_content` on replacement
text, `ContentControllerCore::take_event`/`enter_general`), allocation, and
SipHash (about 8%, the `valid::Dtd` and attribute-declaration tables); each
reference re-tokenizes its replacement text where libxml2 copies the
entity's cached node list. No single hot spot; closing it is a design
change, not a tuning pass (done in [DTD-heavy parsing](#dtd-heavy-parsing-2026-10-20-dtd-fixture-family)). `mixed` push/7 retires 6.7% more instructions
than libxml2 (15.82M against 14.82M) for the reasons in the fifth series;
no new lead.

### DTD-heavy parsing (2026-10-20, `dtd` fixture family)

Five DOCTYPE fixtures joined the matrix (`harness/examples/support/parse_benchmark.rs`):
`dtd-decl` (2,000 general entities and 1,000 element/ATTLIST pairs, `<r/>`),
`dtd-refs` (5,000 paragraphs with three internal references each, one with
markup, one with a character reference), `dtd-nested` (5,000 references to
an entity nesting two levels of markup and text references), `dtd-attrs`
(20 ATTLISTs with four CDATA defaults, NMTOKENS normalization and an ID,
5,000 elements) and `dtd`, the `cargo bench --bench parse` document. Both
helpers run them under the `dtd` profile: DOCTYPE accepted and entities
substituted (`NOENT`), so every mode observes the same expanded content. The
libxml2 push mode keeps the SAX2 DTD handlers; neither side's tree applies
defaulted attributes without `DTDATTR`, and the observers ignore them.
`--profile dtd` selects the profile for `--input`.

Instructions per document (difference of N- and 2N-document runs, minimum
of 3, chunk 8192) for libxml2, main (`3b00e38` with this harness) and
after (`6c9b4d3`, main merged); ratio is libxml2/yaxml.

| Fixture | Mode | libxml2 | main | after | ratio | change |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| dtd-decl | dom | 21.97M | 56.21M | 26.13M | 0.39 → **0.84** | -53.51% |
| dtd-decl | owned | 21.97M | 56.08M | 25.92M | 0.39 → **0.85** | -53.77% |
| dtd-decl | reader | 23.59M | 55.85M | 26.10M | 0.42 → **0.90** | -53.27% |
| dtd-decl | push | 23.97M | 59.00M | 29.55M | 0.41 → **0.81** | -49.92% |
| dtd-decl | buffered | 24.04M | 59.00M | 29.61M | 0.41 → **0.81** | -49.82% |
| dtd-refs | dom | 53.77M | 143.29M | 77.12M | 0.38 → **0.70** | -46.18% |
| dtd-refs | owned | 53.77M | 143.42M | 74.72M | 0.37 → **0.72** | -47.90% |
| dtd-refs | reader | 49.56M | 129.52M | 60.78M | 0.38 → **0.82** | -53.07% |
| dtd-refs | push | 51.87M | 148.87M | 54.49M | 0.35 → **0.95** | -63.40% |
| dtd-refs | buffered | 49.64M | 168.97M | 118.18M | 0.29 → **0.42** | -30.06% |
| dtd-nested | dom | 49.93M | 237.10M | 109.96M | 0.21 → **0.45** | -53.62% |
| dtd-nested | owned | 49.93M | 245.83M | 110.36M | 0.20 → **0.45** | -55.11% |
| dtd-nested | reader | 55.77M | 222.16M | 86.23M | 0.25 → **0.65** | -61.18% |
| dtd-nested | push | 106.24M | 239.46M | 83.06M | 0.44 → **1.28** | -65.31% |
| dtd-nested | buffered | 56.00M | 257.50M | 141.42M | 0.22 → **0.40** | -45.08% |
| dtd-attrs | dom | 50.40M | 84.90M | 38.51M | 0.59 → **1.31** | -54.64% |
| dtd-attrs | owned | 50.40M | 92.56M | 46.08M | 0.54 → **1.09** | -50.22% |
| dtd-attrs | reader | 40.90M | 77.44M | 30.95M | 0.53 → **1.32** | -60.04% |
| dtd-attrs | push | 25.21M | 83.35M | 29.68M | 0.30 → **0.85** | -64.40% |
| dtd-attrs | buffered | 40.74M | 89.12M | 49.01M | 0.46 → **0.83** | -45.01% |
| dtd | dom | 120.01M | 283.54M | 160.38M | 0.42 → **0.75** | -43.44% |
| dtd | owned | 120.01M | 296.41M | 173.88M | 0.40 → **0.69** | -41.34% |
| dtd | reader | 108.70M | 267.08M | 143.40M | 0.41 → **0.76** | -46.31% |
| dtd | push | 87.99M | 292.89M | 113.80M | 0.30 → **0.77** | -61.15% |
| dtd | buffered | 108.88M | 319.60M | 207.96M | 0.34 → **0.52** | -34.93% |

Timing with the matched driver (9 alternating pairs, 20 documents per
sample, chunk 8192, parse + observe + destruction; ratio of medians
libxml2/yaxml with the per-pair min–max), main → after, same host
(Apple M1 Max, other jobs running):

| Fixture | DOM | Owned | Reader | Push | Buffered |
| --- | ---: | ---: | ---: | ---: | ---: |
| dtd-decl | 0.61 → **1.26** (1.25-1.27) | 0.61 → **1.25** (1.23-1.26) | 0.68 → **1.39** (1.35-1.42) | 0.65 → **1.25** (1.20-1.34) | 0.65 → **1.26** (1.19-1.27) |
| dtd-refs | 0.36 → **0.61** (0.61-0.62) | 0.38 → **0.66** (0.64-0.67) | 0.37 → **0.74** (0.74-0.75) | 0.32 → **0.92** (0.90-0.94) | 0.28 → **0.40** (0.40-0.40) |
| dtd-nested | 0.23 → **0.44** (0.43-0.44) | 0.22 → **0.45** (0.44-0.46) | 0.26 → **0.61** (0.60-0.64) | 0.41 → **1.34** (1.32-1.36) | 0.21 → **0.40** (0.39-0.41) |
| dtd-attrs | 0.53 → **1.16** (1.15-1.20) | 0.50 → **1.07** (1.05-1.08) | 0.50 → **1.27** (1.26-1.29) | 0.32 → **0.88** (0.87-0.89) | 0.45 → **0.88** (0.87-0.95) |
| dtd | 0.38 → **0.66** (0.65-0.66) | 0.37 → **0.64** (0.63-0.64) | 0.37 → **0.72** (0.71-0.74) | 0.27 → **0.78** (0.78-0.80) | 0.31 → **0.50** (0.50-0.52) |

DTD-free rows did not move: `attributes`, `namespaces`, `flat` and `mixed`
in DOM, reader, push and buffered modes stay within ±1.6% instructions of
main (largest: `attributes` DOM/reader +1.5%, the one start-tag path now
also serving DTD tags).

Root causes, in order of weight:

1. A second, copying token pipeline. Every content token after a DOCTYPE
   and every token of every entity expansion was re-tokenized into owned
   storage (`tokenizer/local.rs`, `process_dtd_*_owned`), then published
   through owned events. Stable input (slices, the DOMs) and replacement
   text are now scanned in place by `content::scan`; push reads plain UTF-8
   chunks in place as the DTD-free stream does; replacement tokens go
   through the physical token path with a `replacement` flag (its markup
   errors stop the parse where physical input recovers).
2. Per-reference rescanning. Each reference re-tokenized its entity's
   replacement text. The text is now scanned once into cached pieces
   (charged to catalog storage); every reference still charges its whole
   expansion to the amplification and expansion ledgers, so
   `max_entity_amplification`, `max_entity_expansion_bytes` and the
   per-use cost asserted by `tests/amplification.rs` are unchanged.
3. A separate DTD start-tag path (`RawTag` → `PreparedTag` → pending
   namespaces → publish) with its own name copies and hash sets. DTD tags
   now share `start_element` with a `TagDeclarations` view: one element
   declaration lookup per tag, unchanged attribute values borrowed,
   duplicate checks linear only below 8 attributes.
4. Hashing. Entity and element lookups went through SipHash per reference
   and per tag. `Recent<T>` puts a 64-slot direct-mapped cache in front of
   the SipHash maps; ATTLISTs are searched up to 8 attributes and indexed
   beyond; the declared map keeps only unbound names.

Security of the hashing change: std's keyed SipHash (`RandomState`) stays
the backing store; no unkeyed hash map was introduced and no dependency
added. `Recent` slots are chosen by an unkeyed hash, so an attacker can
choose names that collide, but a collision only evicts a slot: the lookup
then falls back to the keyed table, so the worst case is the cost before
this change plus one slot comparison of at most 15 bytes. Linear searches
are bounded by constants (8 ATTLIST entries, 8 attributes per tag before
hashing; specified-attribute bookkeeping past 64 declarations is sorted
and binary-searched). A tag now charges copied defaults as the element's
precomputed total less its specified attributes, instead of walking every
declaration twice: `adversarial_scaling default_attrs` (1,000 defaults,
`<a/>` repeated, 4 MiB) went from 2.5 s to 0.07–0.11 s with charges
unchanged (`tests/amplification.rs` `only_unspecified_defaults_are_charged`
passes on main too). Every other adversarial family keeps its slope (DOM
and reader, 1 and 4 MiB); `ids`, `entity_refs`, `many_entities`,
`mixed_valid` and `req_attrs` are 1.5–3.8x faster. One got slower:
`pe_chain` (1.4 M `%p;` references to a comment in the internal subset)
retires 5.5% more instructions (5.47G → 5.78G at 4 MiB, 0.28 → 0.31 s),
spread over the DTD scanner's run handling with no single hot spot.

By time yaxml leads in 9 of 25 rows (all of `dtd-decl`, `dtd-attrs` DOM,
owned and reader, `dtd-nested` push) against none before; by instructions in
4. `dtd-decl` runs faster than libxml2 while retiring more instructions
(libxml2's declaration phase is allocation-bound).

Remaining gaps: `buffered` (0.40–0.88) pays the session's per-event
lend/prepare/drive layering; lending from `fill_buf` would break the
contract that `position()` equals consumed source bytes and gained under
2% when tried. DOM and owned `dtd-nested` (0.44–0.45) and `dtd-refs` (0.61–0.72)
pay the builders on top of the reader and still re-parse each reference
where libxml2 copies the entity's cached node list. Push `dtd-attrs`
(0.85–0.88) is libxml2's cheapest mode (SAX without a tree: 25M instructions
against 50M for its DOM); not profiled further. The declaration phase
(`dtd-decl`, 0.81–0.90 by instructions) still allocates per declaration.

### Fifth series (2026-10-19, `840662a` → `11608692`)

Ratios are **libxml2 median / yaxml median** of parse plus destruction per
document, main after recovery round two (`840662a`) → the fifth series
(`11608692`), with the min–max of the per-pair ratios after. Method as in
the fourth series: release `parse_bench` of both revisions and the static
libxml2 2.15.4 helper under `parse_benchmark`, 9 alternating pairs per
workload with both revisions back to back; every small-chunk row, `flat`,
`unicode`, `deep` and `normalized`, `tiny` reader and the noisier `mixed`
rows were repeated with 21 pairs, which the table shows. Apple M1 Max shared
with other jobs (load average 10-30, so single-pair spreads are wide).
yaxml leads in **63 of 65** workloads (61 before). Instruction counts below
are per document (difference of N- and 2N-document runs, minimum of 3).

| Fixture | DOM | Owned | Reader | Push | Buffered |
| --- | ---: | ---: | ---: | ---: | ---: |
| tiny | 3.62 → **3.43** (3.35–3.60) | 2.27 → **2.17** (2.10–2.28) | 4.09 → **3.73** (3.59–3.85) | 1.49 → **1.50** (1.39–1.52) | 2.19 → **2.13** (2.06–2.20) |
| flat | 1.30 → **1.33** (1.32–1.37) | 1.14 → **1.17** (1.15–1.19) | 1.36 → **1.42** (1.39–1.46) | 0.99 → **1.02** (0.72–1.14) | 1.03 → **1.03** (1.02–1.04) |
| text | 2.96 → **2.95** (2.88–2.99) | 2.58 → **2.59** (2.51–2.67) | 1.29 → **1.28** (1.27–1.29) | 1.14 → **1.14** (1.14–1.14) | 1.27 → **1.27** (1.26–1.28) |
| attributes | 2.10 → **2.10** (2.08–2.24) | 1.75 → **1.72** (1.63–1.76) | 1.41 → **1.41** (1.38–1.44) | 1.05 → **1.08** (1.07–1.09) | 1.38 → **1.38** (1.36–1.39) |
| namespaces | 1.59 → **1.60** (1.57–1.65) | 1.32 → **1.34** (1.32–1.35) | 1.92 → **1.91** (1.85–1.96) | 1.09 → **1.12** (1.10–1.16) | 1.44 → **1.44** (1.42–1.46) |
| normalized | 1.61 → **1.62** (1.58–1.68) | 1.47 → **1.54** (1.43–1.60) | 1.76 → **1.79** (1.69–1.84) | 1.11 → **1.21** (1.16–1.26) | 1.40 → **1.46** (1.42–1.50) |
| unicode | 1.39 → **1.40** (1.33–1.53) | 1.20 → **1.21** (1.20–1.27) | 1.65 → **1.65** (1.64–1.74) | 1.02 → **1.05** (1.00–1.10) | 1.27 → **1.27** (1.20–1.34) |
| deep | 1.19 → **1.15** (1.06–1.22) | 1.03 → **1.06** (1.00–1.13) | 1.90 → **1.72** (1.62–1.87) | 1.03 → **1.05** (0.98–1.12) | 1.22 → **1.21** (1.15–1.28) |
| mixed | 1.94 → **2.20** (2.16–2.26) | 1.62 → **1.80** (1.76–1.90) | 2.39 → **2.63** (2.61–2.66) | 1.09 → **1.23** (1.16–1.30) | 1.55 → **1.64** (1.62–1.75) |

| Small chunks | Push 1 | Push 7 | Buffered 1 | Buffered 7 |
| --- | ---: | ---: | ---: | ---: |
| tiny | 1.90 → **1.89** (1.35–2.26) | 1.45 → **1.56** (1.03–2.18) | 2.64 → **2.30** (1.87–2.93) | 2.36 → **2.09** (1.14–2.47) |
| text | 1.20 → **1.19** (0.75–1.39) | 1.17 → **1.18** (1.09–1.26) | 2.23 → **2.20** (1.92–2.32) | 1.66 → **1.66** (1.64–1.68) |
| namespaces | 1.12 → **1.19** (0.96–1.92) | 0.96 → **0.99** (0.85–1.08) | 1.98 → **1.95** (1.92–1.99) | 1.55 → **1.54** (1.52–1.57) |
| normalized | 1.22 → **1.26** (1.19–1.27) | 0.99 → **1.06** (1.03–1.09) | 2.16 → **2.17** (2.16–2.19) | 1.59 → **1.65** (1.63–1.68) |
| mixed | 1.17 → **1.21** (1.17–1.28) | 0.89 → **0.92** (0.91–0.97) | 2.24 → **2.27** (2.22–2.33) | 1.67 → **1.73** (1.69–1.81) |

Retired instructions per document (millions), libxml2, main before recovery
round two (`c4c34a7`), main after it (`840662a`) and this series. `comments`
and `cdata` are synthetic: `<r>` and 4,000 comments or CDATA sections of
about 30 bytes, each followed by a newline.

| Workload | libxml2 | before recovery | main | after |
| --- | ---: | ---: | ---: | ---: |
| comments reader | 13.43 | 4.68 | 5.32 | 4.70 |
| comments DOM | 12.22 | 5.78 | 6.46 | 5.65 |
| cdata reader | 23.28 | 4.34 | 4.99 | 4.36 |
| cdata DOM | 19.32 | 5.44 | 6.13 | 5.35 |
| mixed reader | 20.75 | 8.02 | 8.62 | 8.06 |
| mixed DOM | 20.99 | 10.13 | 10.69 | 9.97 |
| flat push 8192 | 11.13 | 11.66 | 11.63 | 11.38 |
| unicode push 8192 | 22.13 | 23.11 | 23.09 | 22.68 |
| deep push 8192 | 0.18 | 0.20 | 0.20 | 0.21 |
| normalized push 8192 | 19.10 | 19.70 | 18.59 | 16.99 |
| mixed push 8192 | 9.48 | 8.79 | 8.67 | 7.69 |
| mixed push 7 | 14.82 | 17.49 | 17.43 | 16.09 |
| namespaces push 7 | 41.08 | 41.50 | 41.56 | 41.12 |
| normalized push 7 | 27.27 | 31.30 | 30.24 | 28.50 |
| comments push 7 | 14.45 | 15.67 | 15.71 | 15.04 |

Root causes, from exact per-call instruction traces (method below):

- **Recovery checks in strict code.** Recovery round two added per-token
  checks to the slice reader and the shared token parser (undeclared
  references, rewinds, character repair). Their branches were cheap; the
  cost (comment-only reader +13%, CDATA +15%, mixed +7%) was codegen: a
  cold call kept `normalized`'s arguments in callee-saved registers, the
  rewind kept `start` and the input live across `process_token`, and
  `delimited_body` fell out of line, so its prefix and suffix checks became
  `memcmp` calls (the "unexplained" comment-only cost, about 18 of the 80
  instructions per event). Cold helpers alone did not help: LLVM spilled
  elsewhere. The slice reader now dispatches once per event on
  `ParserState::rereads` to a `REREADS` instantiation of its token loop and
  of `read_token`, so strict reading and the streaming, DTD and writer
  frontends compile without any recovery check; the no-change normalization
  scan is inlined at each value and the changing path is out of line.
- **By-value delivery.** `PushParser` callbacks now take `&Event`: the
  event is built once and lent, the attribute list stays owned by the parser
  instead of being rebuilt as a borrowed one, and `lend_event` is inlined
  into each delivery loop (`flat` push -2.2%). `SourceOrigin` stays a 56-byte
  `Copy` value; it costs nothing when the callback ignores it.
- **An allocation per normalized value.** Streaming normalized text, comment,
  CDATA, PI and attribute values into a `String` each, freed after the
  callback; malloc and free were about 35% of `normalized` push. While events
  are lent the values share one reused buffer (normalization never lengthens
  a value, so it stays within the token size) and are lent from it, and
  normalization appends through a local buffer (`normalized` push -8.6%,
  `mixed` push -11%).
- **Short-token character screen.** `invalid_char` folded even 8-byte
  tokens as a 64-byte block; tokens under 16 bytes now use a table scan
  (`mixed` push/7 -1.9%).

Tried and rejected: tail-calling the repair path from `normalized` (+8
instructions per value), the table scan up to 64 bytes (2.3x slower at 40
bytes) and a SWAR byte screen.

Remaining losses are push/7. `mixed` (0.92) retires 8.6% more instructions
than libxml2: per 7-byte chunk about 285 in the tokenizer carry path
(`advance_inner`, `step`, `extend`, prefix classification) and about 100
validating each completed token (`str::from_utf8`, which safe code cannot
skip, plus the character screen). `namespaces` push/7 (0.99) is at parity
in instructions. Two slice-reader rows lost time without retiring more
instructions: `tiny` reader (4.09 → 3.73, +4.5% instructions, about 40 ns
per document) and `deep` reader (1.90 → 1.72, +1.8%); both appear with the
`&Event` and value-lending commit (`dd6bf1b`), which grew `ParserState` from
448 to 496 bytes. The `tiny` loss was that size: each slice-reader
construction moves the state (a 1.2 KB `Reader` is copied through
`configured` and the caller's `Result`), and boxing the lent-value storage
on first use (456 bytes) gives `tiny` reader 4.5% fewer instructions and
10% less time than main, 4% less than before the series (21 pairs). A
24-byte `Vec` in its place (472 bytes) recovered the time too but cost
push 0.3-1.4% instructions through the extra indirection. `deep` reader
stays about 3% slower than before the series while retiring 0.7% fewer
instructions; it is code layout, not size.

### Fourth series (2026-10-19, `2a0e872` → `45c756e`)

Ratios are **libxml2 median / yaxml median** of parse plus destruction per
document (above 1 favors yaxml), before → after the fourth optimization
series (`2a0e872` → `45c756e`, which includes a merge of main), with the
min–max of the per-pair ratios after. Method:
release `parse_bench` of each revision and the static libxml2 2.15.4 helper
under `parse_benchmark`, one calibration targeting 50 ms batches, 9
alternating pairs per workload with both revisions back to back; the
noisiest rows (`flat`, `unicode`, `deep` push, `deep` owned and every
1/7-byte push) were repeated with 21 pairs, which the table shows. Apple M1
Max shared with other jobs (load average 5-30). yaxml leads in **61 of 65**
workloads (58 for the baseline in the same runs). Retired instructions per
document (difference of N- and 2N-document runs) rose by at most 1.2% on
any workload; small-chunk buffered input fell 10-20%.

| Fixture | DOM | Owned | Reader | Push | Buffered |
| --- | ---: | ---: | ---: | ---: | ---: |
| tiny | 3.86 → **3.91** (3.70–4.03) | 2.43 → **2.40** (2.33–2.46) | 4.36 → **4.34** (4.31–4.40) | 1.47 → **1.51** (1.46–1.57) | 2.19 → **2.19** (2.13–2.31) |
| flat | 1.40 → **1.34** (1.31–1.37) | 1.19 → **1.22** (1.11–1.50) | 1.39 → **1.38** (1.37–1.55) | 0.89 → **0.95** (0.95–0.97) | 1.10 → **1.03** (0.82–1.12) |
| text | 2.90 → **2.83** (2.82–3.05) | 2.50 → **2.53** (1.33–3.35) | 1.29 → **1.29** (1.27–1.30) | 1.14 → **1.14** (1.11–1.15) | 1.27 → **1.27** (1.26–1.28) |
| attributes | 2.08 → **2.10** (2.05–2.12) | 1.74 → **1.72** (1.70–1.73) | 1.41 → **1.42** (1.38–1.43) | 1.06 → **1.06** (1.05–1.07) | 1.36 → **1.38** (1.37–1.39) |
| namespaces | 1.62 → **1.63** (1.53–1.64) | 1.32 → **1.31** (1.29–1.33) | 1.91 → **1.93** (1.90–1.99) | 1.08 → **1.09** (1.08–1.10) | 1.42 → **1.45** (1.44–1.49) |
| normalized | 1.60 → **1.59** (1.56–1.65) | 1.47 → **1.48** (1.41–1.73) | 1.73 → **1.71** (1.56–1.78) | 1.04 → **1.08** (1.06–1.26) | 1.35 → **1.39** (1.36–1.40) |
| unicode | 1.38 → **1.39** (1.37–1.54) | 1.22 → **1.23** (1.21–1.26) | 1.65 → **1.67** (1.64–1.70) | 0.99 → **1.02** (1.01–1.04) | 1.27 → **1.28** (1.25–1.28) |
| deep | 1.18 → **1.20** (1.19–1.24) | 1.01 → **1.01** (0.98–1.04) | 1.81 → **1.83** (1.78–1.88) | 0.98 → **1.04** (0.99–1.06) | 1.20 → **1.23** (1.21–1.26) |
| mixed | 2.13 → **2.13** (2.08–2.17) | 1.71 → **1.79** (1.67–1.83) | 2.64 → **2.64** (2.60–2.68) | 1.05 → **1.08** (1.07–1.24) | 1.52 → **1.56** (1.55–1.59) |

| Small chunks | Push 1 | Push 7 | Buffered 1 | Buffered 7 |
| --- | ---: | ---: | ---: | ---: |
| tiny | 1.78 → **1.89** (1.81–2.00) | 1.39 → **1.42** (1.36–1.50) | 2.48 → **2.62** (2.58–2.68) | 2.12 → **2.10** (2.02–2.16) |
| text | 1.02 → **1.19** (1.18–1.20) | 0.97 → **1.19** (1.16–1.21) | 1.76 → **2.24** (2.23–2.25) | 1.43 → **1.67** (1.65–1.70) |
| namespaces | 1.03 → **1.12** (1.07–1.13) | 0.92 → **0.98** (0.92–1.03) | 1.74 → **1.97** (1.95–2.00) | 1.40 → **1.54** (1.53–1.56) |
| normalized | 1.08 → **1.20** (1.18–1.21) | 0.90 → **0.97** (0.95–1.00) | 1.86 → **2.16** (2.14–2.18) | 1.47 → **1.57** (1.55–1.61) |
| mixed | 1.02 → **1.18** (1.15–1.21) | 0.79 → **0.89** (0.87–0.91) | 1.95 → **2.27** (2.24–3.19) | 1.50 → **1.71** (1.67–2.26) |

Retired instructions per document (millions) for the rows that lost before:

| Workload | libxml2 | before | after |
| --- | ---: | ---: | ---: |
| flat push 8192 | 11.15 | 11.94 | 11.61 |
| unicode push 8192 | 22.07 | 23.37 | 23.07 |
| deep push 8192 | 0.18 | 0.21 | 0.20 |
| mixed push 7 | 14.84 | 20.28 | 17.53 |
| namespaces push 7 | 41.16 | 44.50 | 41.58 |
| normalized push 7 | 27.10 | 33.90 | 31.36 |
| text push 7 | 27.13 | 29.36 | 24.44 |

Root causes, found with exact per-call instruction traces: a throwaway
example calls `PushParser::feed` from an `#[inline(never)]` function, lldb
single-steps 20-40 of those calls, and `atos -i` attributes every retired
instruction through its inline chain.

- **Call boundaries per chunk.** `Stream::advance` and `Tokenizer::advance`
  were out-of-line calls, entered once or twice per small chunk, with
  prologues saving most callee-saved registers. Inlining them removed 5% of
  `mixed` and 9% of `text` push/7 instructions.
- **Byte-wise prefix classification.** A markup prefix still took one
  tokenizer step and one buffer append per byte (nine for `<![CDATA[`). It
  now classifies every available byte in one step (`mixed` push/7 -4%).
- **Checked appends.** Every token run went through the out-of-line growth
  path even with spare capacity. Runs within capacity now append directly
  (`text` push/7 -8%, `mixed`, `namespaces`, `normalized` push/7 -3 to -5%).
- **Duplicate state in `PushParser`.** It kept its own sticky failure,
  finished flag and input count next to the session's identical ones and
  checked both per feed. The session now owns all three (about 1%).
- **Event copies.** `deliver` and `parse_valid` were out of line, so the
  88-byte `Event` was copied across them; inlining them removed 3% of `flat`
  and 4% of `deep` push instructions.

Tried and rejected, by the same counts: parsing complete tokens in place in
chunk remainders under 32 bytes (+6% on push/7: short tails rarely hold a
whole token, so the extra scan is wasted), scalar loops instead of `memchr`
on short haystacks (+2%), and `#[inline(always)]` on `process_token` (-2%
instructions but +6-11% cycles on `flat` and `mixed` push).

Event delivery timing is unchanged: every event is still delivered in the
feed call that supplies its last byte.

Remaining losses are all push. `flat` (0.95) spends about 50 instructions
per event in `deliver` copying and rebuilding the by-value `Event` and
`SourceOrigin` (88 and 56 bytes) and about 15 dropping it after the
callback; libxml2 passes pointers. Removing that needs a delivery shape
that does not move events, which the public callback signature fixes.
`mixed` push/7 (0.89) still retires 18% more instructions than libxml2:
per 7-byte chunk about 400 in the tokenizer carry path, 90 validating the
completed token (`from_utf8` plus the XML-character screen on 5-10 bytes)
and 70 in shared text normalization. `namespaces` and `normalized` push/7
(0.97) are within 3% on time but `normalized` retires 16% more
instructions, mostly attribute and text normalization shared with every
mode.

### Third series (2026-10-19, `44531bc` → `53f3f19`)

Root causes found by sampling (`xctrace` Time Profiler with line tables,
attributed through inline chains) and instruction counts:

- **Byte-wise delimiter states.** The incremental tokenizer classified markup
  prefixes and comment/CDATA/PI terminators one byte per call, so a token cut by
  a small chunk paid a call per delimiter byte. It now takes one memchr-driven
  step per lexical state, carrying only the trailing marker run (`mixed` push/7
  -9% instructions). Short inputs no longer attempt whole-token adoption that
  the scan then repeated, and plain UTF-8 bypasses the decoder closure.
- **Per-call substring searchers.** `memmem::find` built a searcher for every
  comment, CDATA, PI and `]]>` check; a memchr-led search is 6-7% fewer
  instructions on `mixed` in every mode.
- **Per-name URI copies.** Streaming events copied each namespaced name's URI
  into a fresh `String` (a malloc/free pair per element and attribute, about a
  tenth of `unicode` and `namespaces` push). Events now lend the parser's
  retained URIs for the delivery borrow.
- **Regrowth and empty lookups.** Element stacks doubled from four entries on
  every fresh parser, and unprefixed names searched an empty binding stack
  (`deep` push -6% instructions).

## Buffered pull observations

`cargo bench --bench pull` runs tiny elements, attributes, text, lexical payloads,
normalization and namespace scopes in UTF-8 and both UTF-16 orders. Source bytes
are constructed before timing. Each sample creates a fresh reader over a caller
`BufReader<Cursor<_>>`, consumes every event to EOF and destroys the reader inside
the timed batch. It observes names, namespace fields, attributes and payload
slices without formatting them. Exact source-range handling is extra yaxml work.

Output records encoded bytes, siblings, buffer capacity, iterations, event count,
observed logical byte lengths, elapsed nanoseconds, summed first-event latency
and summed parser-consumed bytes when that first event returns. Divide summed
latency/consumption by iterations. First-event latency includes source/reader
construction. Parser consumption excludes bytes the caller's BufReader prefetched.
Every throughput sample asserts that parsing reached the complete input length.
The timer includes the per-iteration first-event measurement overhead; do not
compare its throughput directly with an uninstrumented runner.

The default release matrix uses sibling counts 1/256/4096 and capacities
1/2/3/7/64/8192/65536. Its batch size targets roughly one MiB, capped at 50
iterations. Debug smoke uses counts 1/16 and one iteration. Each of the following
environment variables selects a single value instead of its matrix axis:

| Variable | Values |
| --- | --- |
| `YAXML_PULL_FIXTURE` | `tiny`, `attributes`, `text`, `lexical`, `normalized`, `namespaces` |
| `YAXML_PULL_SIBLINGS` | Positive sibling count |
| `YAXML_PULL_CAPACITY` | Positive source-buffer capacity |
| `YAXML_PULL_ENCODING` | `utf8`, `utf16le`, `utf16be` |
| `YAXML_PULL_ITERATIONS` | Positive batch size |
| `YAXML_PULL_PAYLOAD_BYTES` | Text/comment/CDATA/PI payload length, default 16 |

Select all axes for one sample per fresh process when collecting resident-memory
series. Record the exact executable path from Cargo's build output; do not time
Cargo compilation. A fixed token size, depth and live namespace scope should
produce a retained-state plateau as sibling count grows. Public observables
cannot identify tokenizer capacity or live namespace/structural entries: that
acceptance gate requires the private retained-state tests or a documented
fresh-process memory series. Caller buffer, input Vec, allocator caches and
process baseline contribute to RSS and must be distinguished. The cumulative
owned-string budget is not a measurement of live memory.

The default matrix has short tokens. Select a larger `YAXML_PULL_PAYLOAD_BYTES`
with one sibling for token-size series; the lexical fixture applies that length
to each comment, CDATA and PI payload. The runner records `status=rejected` and
the error if a finite policy ceiling stops a sample, omitting its throughput.
Namespace URI/depth/attribute axes remain separate experiments. Do not silently
drop a rejected sample or call an unconsumed input a throughput measurement.

## Complete-document serialization

`cargo bench --bench serialize` measures `Writer::write_document` and
`write_owned_document` on trees constructed before timing. Each iteration
constructs a fresh writer and sink, writes the complete document, performs its
final flush and destroys the writer/sink inside the timed batch. Parsing and tree
destruction are excluded. The counter sink observes every output slice without
retaining it; the buffered sink wraps the same counter in an 8 KiB `BufWriter`.
Each successful iteration verifies confirmed output bytes and one underlying
flush. Output reports shape, tree form, sink, source bytes, siblings, depth,
iterations, total output bytes, underlying writes/flushes, elapsed nanoseconds
and output MiB/s. Buffering changes sink-call overhead; neither sink measures
filesystem or network performance.

The release matrix uses sibling counts 1/256/4096, both tree forms and both sink
forms. Debug smoke uses 1/16 and one iteration. Default batches target about one
MiB of source input, capped at 100 iterations. These selectors reduce an axis to
one value for controlled series:

| Variable | Values |
| --- | --- |
| `YAXML_SERIALIZE_SHAPE` | `flat`, `text`, `normalized`, `lexical`, `namespaces` |
| `YAXML_SERIALIZE_TREE` | `borrowed`, `owned` |
| `YAXML_SERIALIZE_SINK` | `counting`, `buffered` |
| `YAXML_SERIALIZE_SIBLINGS` | Positive sibling count |
| `YAXML_SERIALIZE_DEPTH` | Positive enclosing element depth, default 1 |
| `YAXML_SERIALIZE_ATTRIBUTES` | Attributes per namespace fixture child, default 1 |
| `YAXML_SERIALIZE_PAYLOAD_BYTES` | Text/comment/CDATA/PI payload length, default 32 |
| `YAXML_SERIALIZE_URI_BYTES` | Namespace URI suffix length, default 16 |
| `YAXML_SERIALIZE_ITERATIONS` | Positive batch size |

Use independent sibling, depth, attribute, URI and token-length series. Writer
and parse depth/attribute ceilings follow requested dimensions; other finite
budgets remain defaults. Rejected samples report `status=rejected` or
`status=parse_rejected` and an error, without throughput. Do not drop these
samples. UTF-16 output is outside this API; owning UTF-16 input conversion is
tested separately and would occur before the serialization clock.

For RSS measurements select a single tree/sink/shape and run the built binary in
a fresh process. The selected tree and its source input remain live outside the
clock. Their memory, the sink buffer, allocator caches and process baseline
contribute to RSS; a whole-process reading does not isolate serializer scratch.
Private traversal/allocation tests remain necessary to establish stackless
traversal and reusable metadata capacity. The cumulative string quota does not
measure live retained bytes. No memory or speed improvement is established by
this runner alone.

A fair libxml2 2.15.4 serialization comparison needs a separately built
`xmlSaveDoc` harness with trees prepared outside timing, matched UTF-8 output,
declaration/empty-element/formatting policy, counting or equivalently buffered
callback sinks, final flush, context construction/destruction and output-byte
verification. Namespace repair and richer libxml2 output options change the work.
Validate semantic equivalence separately and report unavoidable differences;
do not compare this batch timer with whole-process xmllint startup. The pinned
[save implementation](https://github.com/GNOME/libxml2/blob/v2.15.4/xmlsave.c)
defines the reference lifecycle. No matched libxml2 timing harness is supplied.

## Owned-value editing

`cargo bench --bench mutation` reparses a fresh owned tree for each iteration,
because edits consume cumulative capacity. Fixture generation and UTF-8/UTF-16
encoding are outside all clocks. It reports separate times for parse/handle
setup, Editor construction and edits, final value checks plus serialization/
complete reparse/checksum, and destruction. The edit clock includes selector
dispatch and handle selection. Documents and validation buffers are destroyed
after that clock. No document clone or parse is hidden in edit throughput.

Six cases cover repeated/distributed leaf updates, first/middle/last attribute
lookup and alternating large/short values. Release defaults use widths 1/256,
depths 1/64, 32 attributes, five fresh documents and 10,000 operations each;
debug smoke uses widths 1/16, depths 1/4, four attributes, one document and 32
operations. Both matrices cover UTF-8/UTF-16LE/UTF-16BE construction: 72 rows.
Encoding conversion affects setup; the editable strings are always UTF-8.

| Variable | Values |
| --- | --- |
| `YAXML_MUTATION_CASE` | `same_leaf`, `many_leaves`, `attribute_first`, `attribute_middle`, `attribute_last`, `growth_shrink` |
| `YAXML_MUTATION_ENCODING` | `utf8`, `utf16le`, `utf16be` |
| `YAXML_MUTATION_WIDTH`, `YAXML_MUTATION_DEPTH` | One positive size instead of that matrix axis |
| `YAXML_MUTATION_ATTRIBUTES` | Positive attribute count for lookup cases |
| `YAXML_MUTATION_ITERATIONS`, `YAXML_MUTATION_OPERATIONS` | Positive fresh-document and per-document operation counts |
| `YAXML_MUTATION_PAYLOAD_BYTES` | Ordinary/short value bytes, default 32; zero is allowed |
| `YAXML_MUTATION_GROWTH_BYTES` | Large value bytes, default 1,024; at least the short size for growth/shrink |
| `YAXML_MUTATION_MAX_VALUE_BYTES`, `YAXML_MUTATION_MAX_OWNED_BYTES` | `EditLimits` ceilings, including zero for rejection studies |

Rows record dimensions, ceilings, requested/completed operations, phase times,
serialized bytes and an FNV checksum. A rejected edit stops that iteration,
records its error, and validates the successful prefix. Its elapsed time
includes the rejected attempt while throughput counts successful operations;
do not compare such a row as complete-work throughput. Input parse rejection is
reported separately. Serialization/reparse must pass: their depth and attribute
ceilings follow the dimensions, but other byte/token budgets remain defaults.
Oversized custom workloads can therefore terminate during validation.

Use independently varied attribute-count, width, depth and payload series, with
fixed operations and repeated alternating runs. These are yaxml measurements;
no matched libxml2 editing harness, allocation profile or memory advantage is
established. Final milestone results belong in the
[mutation validation report](archive/validation-owned-mutation.md).

## Owned structural editing

`cargo bench --bench structural_mutation` measures fresh leaf insertion,
permanent subtree removal and tombstone-heavy churn. Fixture generation and
UTF-8/UTF-16 transport encoding occur before all clocks. Each row separately
reports parse/handle setup, structural edit calls, complete live traversal,
counting-sink serialization, semantic validation plus serialization/reparse,
and owned-document destruction. Traversal touches public kinds, provenance,
names, values and attributes; churn appends and removes one fresh Text node per
unit so the final live tree stays small while permanent slots accumulate.

The cases are `append_text`, `append_cdata`, `append_comment`, `append_pi`,
`remove_first`, `remove_middle`, `remove_last`, `remove_deep` and `churn`.
Removal selection is prepared outside the edit clock. Shallow removals delete
complete sibling subtrees beneath a depth-selected parent; deep removal deletes
nested branches. Every final state checks live/stale handles, stable fresh IDs,
logical kinds and values, exact live traversal counts, serialization byte
counts and a complete reparse.

| Variable | Meaning |
| --- | --- |
| `YAXML_STRUCTURE_CASE`, `YAXML_STRUCTURE_ENCODING` | Select one case or UTF-8/UTF-16LE/UTF-16BE input |
| `YAXML_STRUCTURE_WIDTH`, `YAXML_STRUCTURE_DEPTH` | Select one positive sibling/ancestor or branch-depth dimension |
| `YAXML_STRUCTURE_PAYLOAD_BYTES` | Select one nonnegative payload size |
| `YAXML_STRUCTURE_ITERATIONS`, `YAXML_STRUCTURE_OPERATIONS` | Fresh documents and edit units per document |
| `YAXML_STRUCTURE_TRAVERSAL_PASSES`, `YAXML_STRUCTURE_SERIALIZATION_PASSES` | Repeated post-edit public-view and counting-sink passes |
| `YAXML_STRUCTURE_MAX_VALUE_BYTES`, `YAXML_STRUCTURE_MAX_OWNED_BYTES`, `YAXML_STRUCTURE_MAX_CREATED_NODES` | Public edit ceilings, including deliberate rejection studies |

Debug defaults keep the all-target smoke execution bounded at width/depth four,
payloads zero/eight, one document and four units. Release defaults cover widths
16/256, depths 1/64, payloads 32/1,024, all three encodings, five documents and
1,000 units; select rows for repeated measurements rather than averaging that
entire matrix. Output uses `key=value` fields with schema version, requested and
completed edit calls, completed units, created/removed/live node counts,
expected permanent slots, traversal visits, serialized bytes, sink calls,
limits, phase nanoseconds, disposition and checksum.

Each row also emits the exact final-output FNV hash and a `reference_model` for
the matched libxml2 lifecycle. `YAXML_STRUCTURE_EXPORT` writes one framed
comparison request after all timers; export requires explicit case, encoding,
width, depth and payload selectors. The request contains the original encoded
input, payload, dimensions, pass counts and exact final UTF-8 bytes. It contains
no Rust pointers or private arena state.

### Matched libxml2 structural run

`harness/tooling/libxml2_structure_bench.c` is compiled separately and never linked by
Cargo. Build it against the pinned static libxml2 2.15.4 archive:

```console
cc -std=c11 -O3 -DNDEBUG -Wall -Wextra -Werror -pedantic \
  -I/private/tmp/yaxml-oracle-21504/build \
  -I/private/tmp/yaxml-oracle-21504/libxml2-2.15.4/include \
  tooling/libxml2_structure_bench.c \
  /private/tmp/yaxml-oracle-21504/build/libxml2.a -lm -pthread -ldl \
  -o /private/tmp/yaxml-libxml2-structure-bench
```

The safe-Rust driver performs an unrecorded version/fixture preflight, then
alternates two prebuilt executables under the same deadline/output ceiling and
validates every pair before printing it. First run
`cargo bench --bench structural_mutation --no-run --offline --locked` and use
the executable path printed by Cargo:

```console
cargo run --release --offline --locked --example structure_benchmark -- \
  --libxml2-helper /private/tmp/yaxml-libxml2-structure-bench \
  --yaxml-helper /absolute/path/to/structural_mutation-HASH \
  --samples 7 --case churn --encoding utf8 \
  --width 16 --depth 64 --payload-bytes 32 \
  --iterations 5 --operations 1000 \
  --traversal-passes 16 --serialization-passes 4
```

Both implementations parse fresh documents and use the same original bytes,
payload, iteration count and edit-unit count. Setup includes parsing, parent
selection and removal-order bookkeeping. The edit clock includes fresh C node
construction plus `xmlAddChild`; removal and churn include both
`xmlUnlinkNode` and `xmlFreeNode`. Target selection and removed-subtree counting
occur before that clock. C's whole-document initial node-count check occurs
outside every clock, avoiding traversal work where Rust has an O(1) arena
length. Traversal, serialization, exact-byte validation and document
destruction have separate clocks. The driver requires each row to match the
requested dimensions and deterministic operation/node counts, then requires
matching byte, hash and common live-traversal accounting across the pair.

libxml2 coalesces adjacent Text nodes and may free the pointer supplied to
`xmlAddChild`. The C helper never reads that pointer again, records the merged
count and traverses the returned survivor. The driver permits and prominently
reports only this live-node-count difference. Empty PI data is an intentional
lexical difference (`<?bench ?>` versus `<?bench?>`) and the matched driver
rejects that configuration; other empty leaf payloads remain exact checks.

libxml2 frees removed records immediately. yaxml retains tombstone slots for
stable handles and counts cumulative owned bytes and created nodes against
public quotas. libxml2 has neither those quotas nor yaxml source provenance;
caller arrays and target-order work are excluded from edit time on both sides.
The current Rust edit clock starts before allocating its live/stale validation
vectors and includes their pushes; the C edit clock uses scalar counters and
has no equivalent allocation. The C `xmlSave` path also buffers internally,
while the Rust `Writer` calls the counting sink directly, so sink-call counts
and serialization times include different buffering policies. These differences
must accompany results. Common traversal observes node kind, qualified-name and
namespace lengths, direct payload length/first byte and attributes. Rust also
observes source provenance ranges, for which libxml2 has no matching retained
representation. The C helper places C11 compiler fences around each traversal
pass and folds pass checksums without even-pass cancellation, keeping those
observations in the timed loop under optimization. A matched row establishes
its measured lifecycle only; it does not isolate the internal algorithm or
establish a blanket speed or memory win.

## Comparability and reporting

For published measurements retain the revision, production/fixture hashes,
compiler and optimization flags, CPU/OS, allocator, source/buffer ownership,
limits, warm-up policy, batch calibration and all repeated samples. Alternate
before/after or library order; report median and spread per workload. A combined
average must not conceal a slower workload. First-event latency and full-input
throughput answer different questions.

A libxml2 2.15.4 comparison needs a separately built callback-I/O harness with
matched source chunks, semantic options, payload retrieval and fresh-context
lifecycle. Its common observable work is logical names, namespaces, attributes
and values; validate yaxml's exact ranges independently. Libxml2 memory-reader
input copying and xmllint's repeated-context/partial-payload timing loops are
different workloads. No matched external harness or comparative result is added
by this runner. [Pinned reader](https://github.com/GNOME/libxml2/blob/v2.15.4/xmlreader.c)
and [xmllint](https://github.com/GNOME/libxml2/blob/v2.15.4/xmllint.c) define those
reference paths.

## DTD validation

`cargo bench --bench valid` times `Document::validate` (`tree`), reading a
document's `BufferedReader` events (`events`) and reading them through a
`valid::StreamValidator` (`stream`) on two fixtures: `flat` (10,000 items
with element, mixed and `EMPTY` content, `ID`/`IDREF`, enumerated and
`NMTOKENS` attributes, 1.4 MB) and `deep` (200 nested `(r?)` elements).
`YAXML_BENCH_ITERATIONS`, `YAXML_BENCH_FIXTURE` and `YAXML_BENCH_MODE` fix
the run for `/usr/bin/time -l` instruction counts (per iteration = run with N
iterations minus run with 0, divided by N; 20 iterations for `flat`, 2,000
for `deep`). Moving the tree pass onto the event engine (2026-10-19) took
`tree` from 235.17M to 173.20M retired instructions per `flat` iteration
(-26.35%) and from 300,930 to 191,452 per `deep` iteration (-36.38%): no
attribute vectors per element, and each child is stepped through its
parent's automaton during the one walk instead of a second walk per element. `stream` costs 14.72% (`flat`) and 13.58%
(`deep`) over `events`.
