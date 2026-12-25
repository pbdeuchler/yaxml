//! In-memory reader and borrowed DOM comparisons on trusted UTF-8 fixtures.
//! Keep correctness checks and file loading outside the timed batches.

use quick_xml::{NsReader, events::Event as Q};
use std::{hint::black_box as keep, time::Instant};
use yaxml::Event as Y;

fn quick(s: &str) -> (usize, usize) {
    let mut r = NsReader::from_str(s);
    let mut count = (0, 0);
    loop {
        let (uri, e) = r.read_resolved_event().unwrap();
        keep(uri);
        match e {
            Q::Start(e) | Q::Empty(e) => {
                count.0 += 1;
                keep(e.local_name());
                for a in e.attributes() {
                    let a = a.unwrap();
                    let name = r.resolver().resolve_attribute(a.key);
                    keep(name);
                    count.1 += 1;
                    keep(
                        a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                            .unwrap(),
                    );
                }
            }
            Q::Text(e) => {
                keep(e.xml10_content());
            }
            Q::GeneralRef(e) => {
                keep(
                    e.resolve_char_ref()
                        .unwrap()
                        .or_else(|| {
                            quick_xml::escape::resolve_predefined_entity(&e.xml10_content())
                                .and_then(|s| s.chars().next())
                        })
                        .unwrap(),
                );
            }
            Q::CData(e) => {
                keep(e.xml10_content());
            }
            Q::Eof => break,
            _ => {}
        }
    }
    count
}

fn yax(mut r: yaxml::Reader<'_>) -> (usize, usize) {
    let mut count = (0, 0);
    while let Some(e) = r.read_event().unwrap() {
        match e {
            Y::Start(e) | Y::Empty(e) => {
                keep(e.name.namespace());
                keep(e.name.local());
                count.0 += 1;
                for a in &e.attributes {
                    count.1 += 1;
                    keep(a.name.namespace());
                    keep(a.name.local());
                    keep(&a.value);
                }
            }
            Y::End(name) => {
                keep(name.namespace());
            }
            Y::Text(t) | Y::Cdata(t) => {
                keep(&t);
            }
            _ => {}
        }
    }
    assert!(
        r.errors()
            .iter()
            .all(|e| matches!(e.kind, yaxml::ErrorKind::Warning(_)))
    );
    count
}

fn rox(s: &str) -> roxmltree::Document<'_> {
    roxmltree::Document::parse_with_options(
        s,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .unwrap()
}

fn preflight(s: &str) {
    let counts = yax(yaxml::Reader::new(s.as_bytes()).unwrap());
    assert_eq!(yax(yaxml::Reader::from_str(s).unwrap()), counts);
    assert_eq!(quick(s), counts, "reader element and attribute counts");
    let doc = yaxml::Document::parse(s).unwrap();
    let reference = rox(s);
    let mut expected = reference.descendants().filter(|node| node.is_element());
    let mut seen = (0, 0);
    for node in doc.nodes() {
        let Some(name) = node.name() else { continue };
        let other = expected.next().expect("extra element");
        let tag = other.tag_name();
        // roxmltree can expose an undeclared default namespace as Some("").
        assert_eq!(
            (name.namespace(), name.local()),
            (tag.namespace().filter(|uri| !uri.is_empty()), tag.name())
        );
        seen.0 += 1;
        seen.1 += node.attributes().len();
        // roxmltree stores declarations separately.
        let attributes = node
            .attributes()
            .iter()
            .filter(|a| a.name.namespace() != Some("http://www.w3.org/2000/xmlns/"))
            .map(|a| (a.name.namespace(), a.name.local(), a.value.as_ref()));
        assert!(
            attributes.eq(other
                .attributes()
                .map(|a| (a.namespace(), a.name(), a.value()))),
            "attribute mismatch at element {}",
            seen.0
        );
    }
    assert!(expected.next().is_none(), "missing element");
    assert_eq!(seen, counts);
    let text = reference
        .descendants()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text());
    assert!(
        doc.root()
            .text_chunks()
            .flat_map(str::bytes)
            .eq(text.flat_map(str::bytes)),
        "tree text differs"
    );
}

const ROUNDS: usize = 12;
#[derive(Clone, Copy, Debug)]
enum Api {
    Reader,
    ReaderStr,
    NsReader,
    Document,
    Roxmltree,
}

fn measure(api: Api, input: &str, iterations: usize) -> u128 {
    let start = Instant::now();
    for _ in 0..iterations {
        let s = keep(input);
        match api {
            Api::Reader => {
                keep(yax(yaxml::Reader::new(s.as_bytes()).unwrap()));
            }
            Api::ReaderStr => {
                keep(yax(yaxml::Reader::from_str(s).unwrap()));
            }
            Api::NsReader => {
                keep(quick(s));
            }
            Api::Document => {
                keep(yaxml::Document::parse(s).unwrap());
            }
            Api::Roxmltree => {
                keep(rox(s));
            }
        }
    }
    start.elapsed().as_nanos()
}

fn main() {
    use Api::*;
    let mut paths = std::env::args().skip(1).peekable();
    let source = if paths.next_if(|arg| arg == "--str").is_some() {
        ReaderStr
    } else {
        Reader
    };
    if paths.len() == 0 {
        eprintln!("Usage: yaxml-peers [--str] FILE.xml [FILE.svg ...]");
        std::process::exit(2);
    }
    println!("input\tapi\tround\titerations\telapsed_ns");
    for path in paths {
        let input = std::fs::read_to_string(&path).unwrap();
        eprintln!("Checking {path}");
        preflight(&input);
        let iterations = (1_500_000 / input.len()).clamp(2, 2000);
        let mut samples = [[0; ROUNDS]; 4];
        let apis = [source, NsReader, Document, Roxmltree];
        let mut order = [0, 1, 2, 3];
        for round in 0..=ROUNDS {
            for index in order {
                let api = apis[index];
                let ns = measure(api, &input, iterations);
                if round > 0 {
                    samples[index][round - 1] = ns;
                    println!("{path}\t{api:?}\t{round}\t{iterations}\t{ns}");
                }
            }
            order.reverse();
        }
        let [reader, quick, dom, rox] = samples.map(|mut row| {
            row.sort_unstable();
            (row[ROUNDS / 2 - 1] + row[ROUNDS / 2]) as f64 / 2.0
        });
        eprintln!(
            "{source:?} vs NsReader {:.3}×   Document vs roxmltree {:.3}×",
            quick / reader,
            rox / dom
        );
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn preflight_checks_mixed_content_and_shadowed_names() {
        super::preflight(
            "<svg xmlns='urn:svg' xmlns:p='urn:p'>a&amp;b<![CDATA[c]]><g xmlns='' p:x='&lt;'/><p:r xmlns:p='urn:other'/>d</svg>",
        );
    }
}
