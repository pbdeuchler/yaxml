# harness

Benchmarks, libxml2 2.15.4 differential tests and the W3C XML Test Suite run
for yaxml. It is its own Cargo workspace (path dependency `..`), so `cargo
test` at the repository root never builds it. Run it through the root
scripts (`./setup.sh`, `./oracle.sh`, `./bench.sh`); the
[root README](../README.md#benchmarks-differentials-and-fuzzing) has the
prerequisites and commands. Fuzzing is in [`../fuzz`](../fuzz/README.md).

- `tests/`: differential tests (`*_oracle.rs`, `xsd_suite.rs`) and tests of the
  tools below. Without the oracle environment `cargo test` here skips or
  ignores the differentials. The C helpers they drive are
  `tooling/libxml2_*.c`; `../oracle.sh` compiles them and passes their paths
  in `YAXML_*_HELPER` variables.
- `examples/`: the conformance runner (`xml_conformance`), benchmark drivers
  (`parse_benchmark`, `structure_benchmark`, `adversarial_scaling`,
  `reset_bench`), oracle programs and `fuzz_replay`.
- `benches/`: yaxml-only throughput benchmarks (`cargo bench`).
- `peers/`: standalone comparisons with quick-xml and roxmltree.
  Its own workspace keeps those dependencies out of the oracle build.
- `lib.sh`: locations and helpers shared by the root scripts.

Build output goes to `harness/target/` and results to `harness/results/`.

## Compare borrowed trees and streaming readers

From `harness/`, pass trusted UTF-8 XML files with predefined or numeric
references. The runner exits on unsupported input or a failed preflight.

```sh
mkdir -p results
cargo run --release --locked --manifest-path peers/Cargo.toml -- \
  /path/to/file.xml /path/to/drawing.svg > results/peers.tsv
```

The runner checks element and attribute counts across readers. It also
compares the DOMs' expanded element names in document order, ordinary
attribute names and values, and concatenated text. Namespace declarations
are excluded from the attribute comparison. These checks cover less than
the matched libxml2 comparison in [the benchmark notes](../docs/benchmarks.md).

Each file gets a warmup and 12 timed rounds with alternating order. The
readers resolve names and consume attribute values and text. Tree times
include parse and drop. Neither time includes file loading or preflight.
The summary on stderr divides the other library's median by yaxml's
median. Ratios above one favor yaxml. Stdout records each batch in TSV.
The separate build output is in `peers/target/`.
