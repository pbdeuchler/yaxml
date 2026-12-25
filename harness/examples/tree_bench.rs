#![forbid(unsafe_code)]
use std::{hint::black_box, time::Instant};
use yaxml::{
    EditLimits, OwnedDocument,
    xpath::{Context, Value, XPath},
};
// Each output row gives the state, operation, iterations and total nanoseconds.
// Parsing, edits and XPath compilation are outside the timed loop.
fn measure<R>(state: &str, name: &str, run: impl Fn() -> R) {
    let mut iters = 1usize;
    let batch = |iters| {
        let start = Instant::now();
        for _ in 0..iters {
            black_box(run());
        }
        start.elapsed().as_nanos()
    };
    while batch(iters) < 2_000_000 {
        iters *= 2;
    }
    for _ in 0..7 {
        println!("{state}\t{name}\t{iters}\t{}", batch(iters));
    }
}

fn main() {
    for (state, body) in [("input", "<a>x</a>"), ("replacement", "&e;")] {
        let xml = format!(
            "<!DOCTYPE r [<!ENTITY e '<a>x</a>'>]><r>{}</r>",
            body.repeat(5000)
        );
        let tree = yaxml::Document::parse(&xml).unwrap();
        let walk = || {
            black_box(&tree)
                .nodes()
                .filter(|n| n.origin().input_range().is_some())
                .count()
        };
        assert_eq!(walk(), if state == "input" { 10003 } else { 5003 });
        measure(state, "origin", walk);
    }
    let n = 10000;
    let mut doc = OwnedDocument::parse(&format!("<r><a/>{}<b/></r>", "<i/>".repeat(n))).unwrap();
    let a = doc.root_element().first_child().unwrap().id();
    let b = doc.root_element().last_child().unwrap().id();
    let ctx = Context::new();
    for state in ["parsed", "edited"] {
        if state == "edited" {
            doc.edit(EditLimits::default())
                .unwrap()
                .insert_before(a, b)
                .unwrap();
        }
        let first = if state == "edited" { b } else { a };
        for (name, expr, expected) in [
            ("scalar", "1+1", Value::Number(2.0)),
            ("self", "self::a", Value::NodeSet(vec![a.into()])),
            ("head", "/r/*[1]", Value::NodeSet(vec![first.into()])),
            ("absent", "count(//missing)", Value::Number(0.0)),
            ("many", "count(//i)", Value::Number(n as f64)),
            (
                "union",
                "/r/a | /r/b",
                Value::NodeSet(if state == "edited" {
                    vec![b.into(), a.into()]
                } else {
                    vec![a.into(), b.into()]
                }),
            ),
        ] {
            let xp = XPath::compile(expr).unwrap();
            let run = || {
                black_box(&xp)
                    .evaluate(black_box(&doc), black_box(a), black_box(&ctx))
                    .unwrap()
            };
            assert_eq!(run(), expected);
            measure(state, name, run);
        }
    }
}
