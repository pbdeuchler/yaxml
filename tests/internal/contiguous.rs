//! The general parser is the oracle for contiguous tokens, including
//! observable state on an error. Splitting the push input forces
//! incremental lexing at the cut.

use super::*;
use crate::PushParser;
use std::ops::ControlFlow;

fn compare(input: &str, limits: Limits) {
    compare_flags(input, limits, 0);
}

fn compare_flags(input: &str, limits: Limits, flags: u32) {
    let make = || {
        Reader::with_options(
            input.as_bytes(),
            ParseOptions::new(flags).with_limits(limits),
        )
        .unwrap()
    };
    let (mut actual, mut general) = (make(), make());
    loop {
        let expected = general.read_general();
        let result = actual.read_event();
        assert_eq!(result, expected, "{input:?} {limits:?}");
        assert_eq!(actual.position(), general.position(), "{input:?}");
        assert_eq!(actual.event_origin(), general.event_origin(), "{input:?}");
        assert_eq!(actual.errors(), general.errors(), "{input:?}");
        assert_eq!(
            actual.owned_budget().remaining_owned(),
            general.owned_budget().remaining_owned(),
            "{input:?}"
        );
        if !matches!(result, Ok(Some(_))) {
            assert_eq!(actual.read_event(), general.read_event());
            break;
        }
    }
}

#[test]
fn contiguous_tokens_match_general_parser_at_every_limit() {
    for input in [
        "<r a='' b=\"x'y\" c='é>😊'>plain<item/>more</r>",
        "<r a='x&#13;y' b='&lt;' c='x\ty\r\nz'>t&amp;u\r\n</r>",
        "<r xmlns='urn:x&amp;y'><a><b xmlns=''><c/></b><d/></a></r>",
        "<p:r xmlns:p='urn:r'><r xml:space='x'>x</r></p:r>",
        "<r xmlns:é='urn:x&amp;y'><é:名><é:b/></é:名></r>",
        "<r><unbound:e/></r>",
        "<r><unbound:e></unbound:e></r>",
        "<r><a x='1' x='2'/></r>",
        "<r><a b='x&amp;y' c='&bad;'/></r>",
        "<r>bad &unknown;</r>",
        "<r>x&amp;]]></r>",
        "<r>ab<c a='&amp;<'/></r>",
        "<r>ab</r><second/>",
        "<r><bad a='x' b='é",
        "<r>ab</wrong>",
        "<r><é:名 xmlns:é='urn:x'>a</é:名></r>",
        "<r a='1' b='2' c='3' d='4' e='5' f='6' g='7' h='&amp;'/>",
        "<r a='1' b='2' c='3' d='4' e='5' f='6' g='7' h='8' i='9'/>",
    ] {
        let limits = Limits::DEFAULT;
        compare(input, limits);
        for n in 0..=input.len() {
            compare(input, limits.max_token_bytes(n));
            compare(input, limits.max_owned_bytes(n));
        }
        for n in 0..=9 {
            compare(input, limits.max_events(n));
            compare(input, limits.max_depth(n));
            compare(input, limits.max_attributes(n));
        }
    }
}

#[test]
fn delimiter_positions_and_truncation_match_general_parser() {
    for pad in (0..=65).chain([127, 128, 254, 255, 256, 257, 65521, 65522, 65523, 65535]) {
        let run = "x".repeat(pad);
        for tail in ["", "é", "\r\n", "]]>", "&amp;", "&#0;", "'"] {
            let doc = format!("<r a='{run}{tail}'>{run}{tail}</r>");
            compare(&doc, Limits::DEFAULT);
        }
    }
    for byte in 0x20u8..=0x7f {
        let c = char::from(byte);
        for input in [
            format!("<{c}n/>"),
            format!("<n{c} a{c}='x'/>"),
            format!("<n a='{c}' b=\"{c}\">{c}</n>"),
        ] {
            compare(&input, Limits::DEFAULT);
        }
    }
}

fn pushed(input: &str, limits: Limits, split: usize) -> String {
    let mut parser = PushParser::with_options(ParseOptions::default().with_limits(limits)).unwrap();
    let mut out = String::new();
    let mut emit = |event: &Event<'_>, origin: SourceOrigin| {
        out += &format!("{event:?} {origin:?}\n");
        ControlFlow::<()>::Continue(())
    };
    let bytes = input.as_bytes();
    let result = [&bytes[..split], &bytes[split..]]
        .into_iter()
        .try_for_each(|chunk| parser.feed(chunk, &mut emit).map(drop))
        .and_then(|()| parser.finish(emit).map(drop));
    format!(
        "{out}{result:?} {} {:?}",
        parser.position(),
        parser.errors()
    )
}

fn compare_splits(doc: &str, limits: Limits) {
    let expected = pushed(doc, limits, 0);
    for split in 1..=doc.len() {
        assert_eq!(
            pushed(doc, limits, split),
            expected,
            "{doc} {limits:?} at {split}"
        );
    }
}

#[test]
fn contiguous_and_split_push_agree_on_lookahead_scope_and_lent_values() {
    for doc in [
        "<r xmlns='urn:a'><item a='é&amp;' b='&#10;'>x&amp;y</item><q xmlns='urn:q'/><item a='v'>z</item></r>",
        "<root>a<![CDATA[b]]>&amp;c<!-- note --><?go data?><e/>d</root>",
        "<root>é<!-- x-y --><?go \r\n z?><![CDATA[]]x]]>ε</root>",
        "<root><?pi?>a<!--unterminated--x--><?go?></root>",
        "<root><item a='x' a='y'>unexpected duplicate attribute</item></root>",
        "<root><item a='x&amp;' b='a\tb'>invalid &ref;</item></root>",
        "<root><item a='x&amp;' b='a\tb'>before ]]> after</item></root>",
    ] {
        for limits in [
            Limits::DEFAULT,
            Limits::DEFAULT.max_token_bytes(15),
            Limits::DEFAULT.max_events(3),
            Limits::DEFAULT.max_depth(1),
            Limits::DEFAULT.max_attributes(1),
            Limits::DEFAULT.max_owned_bytes(10),
        ] {
            compare_splits(doc, limits);
        }
    }
}

#[test]
fn namespace_shadowing_matches_general_resolution_across_index_thresholds() {
    let bindings: String = (0..22).map(|i| format!(" xmlns:p{i}='urn:{i}'")).collect();
    for input in [
        format!(
            "<r xmlns='urn:a'><s xmlns='urn:b'{bindings}><t xmlns=''><p20:i/></t><u/></s><v/></r>"
        ),
        format!(
            "<r{bindings} xmlns='urn:x&amp;y'><s xmlns='urn:x&amp;y' xmlns:p2='urn:1' p2:a='x' p1:a='y'/><p2:t/></r>"
        ),
        "<r xmlns='urn:x&amp;y'><a k='1' k='2'/></r>".into(),
        "<r xmlns:p='urn:x'><p:a xmlns:p='urn:y' xmlns:q='urn:y' p:x='a' q:x='b'/><p:b/></r>"
            .into(),
        "<r><a xmlns:xml='urn:wrong' xmlns:p='' xmlns='urn:ok'/><b/></r>".into(),
    ] {
        for flags in [0, crate::options::NSCLEAN, crate::options::PEDANTIC] {
            for bytes in [0, 6, 7, 10, 11, 13, 18, 20, 100, usize::MAX] {
                let options =
                    || ParseOptions::new(flags).with_limits(Limits::DEFAULT.max_owned_bytes(bytes));
                let mut actual = Reader::with_options(input.as_bytes(), options()).unwrap();
                let mut expected = Reader::with_options(input.as_bytes(), options()).unwrap();
                loop {
                    let event = actual.read_event();
                    assert_eq!(event, expected.read_general(), "{input} {flags} {bytes}");
                    assert_eq!(actual.position(), expected.position());
                    assert_eq!(actual.event_origin(), expected.event_origin());
                    assert_eq!(actual.errors(), expected.errors());
                    assert_eq!(
                        actual.owned_budget().remaining_owned(),
                        expected.owned_budget().remaining_owned()
                    );
                    if !matches!(event, Ok(Some(_))) {
                        break;
                    }
                }
            }
        }
    }
}

#[test]
fn indented_attributes_preserve_offsets_namespaces_and_budget_errors() {
    for separator in [" ", "\t", "\r", "\n   ", "\r\n  \t"] {
        let doc = format!(
            "<svg xmlns='urn:svg'><path{separator}id='p'\nx:d='M0 0&amp;'  xmlns:x='urn:x'\tstyle='x\ty'{separator}/><g{separator}></g></svg>"
        );
        for n in 0..=doc.len() {
            compare(&doc, Limits::DEFAULT.max_token_bytes(n));
            compare(&doc, Limits::DEFAULT.max_owned_bytes(n));
        }
        compare_splits(&doc, Limits::DEFAULT);
    }
}

#[test]
fn wide_fields_match_general_parser_across_inline_boundary() {
    for width in [7, 8, 9, 10, 11, 12, 13, 15, 16, 17, 128, 129] {
        let fields: String = (0..width).map(|i| format!(" a{i}='{i}'")).collect();
        for tail in [
            "",
            "\n x=\"é>é\" ",
            " a7='again'",
            " a8='again'",
            " a8='again' a8='twice'",
            // 'a' and 'xd' collide in the length/last-byte filter.
            " a='one' xd='two'",
            " a='one' xd='two' a='three'",
            "  属性='é'\n\tp:名='x' xmlns:p='urn:q'",
            " a1='again' other='&bad;'",
            " a1='again' p:x='1'",
            " z='&amp;'",
            " p:x='1' xmlns:p='urn:p'",
            " xmlns='urn:s'",
            " y='bad<'",
            " z='unfinished",
        ] {
            for element in ["r", "unbound:r"] {
                let input = format!("<{element}{fields}{tail}/>");
                compare(&input, Limits::DEFAULT);
                compare(&input, Limits::DEFAULT.max_attributes(width));
                compare(&input, Limits::DEFAULT.max_token_bytes(input.len() - 1));
            }
        }
    }
}

#[test]
fn wide_tag_suffix_can_change_the_meaning_or_validity_of_earlier_fields() {
    let fields: String = (0..9).map(|i| format!(" a{i}='{i}'")).collect();
    for (first, suffix) in [
        ("k='v'", "x=\"é>é\" xmlns='urn:new'"),
        ("p:x='&amp;'", "q:x='v' xmlns:p='urn:a' xmlns:q='urn:&#97;'"),
        ("p:x='v'", "xmlns:p='urn:&#97;' p:y='x\ty'"),
        ("a0='v'", "bad='&#x+1;'"),
        ("a0='v'", "broken"),
        ("k='v'", "k='again' missing:x='v'"),
    ] {
        let tag = format!("<item {first}{fields} {suffix}/>");
        let doc = format!("<r>{tag}<next/></r>");
        let limits = Limits::DEFAULT;
        compare(&doc, limits);
        compare_flags(&doc, limits, crate::options::RECOVER);
        compare_splits(&doc, limits);
        for n in [tag.len() - 1, tag.len()] {
            compare(&doc, limits.max_token_bytes(n));
        }
        for n in 9..=13 {
            compare(&doc, limits.max_attributes(n));
        }
        for n in 0..=40 {
            compare(&doc, limits.max_owned_bytes(n));
        }
    }
}

#[test]
fn attribute_filter_collisions_still_compare_the_full_expanded_name() {
    for length in [1, 63, 64, 65, 127, 255, 256] {
        let key = "a".repeat(length);
        for (fields, expected) in [
            (format!("b='1' {key}='2'"), Ok(None)),
            (
                format!("{key}='1' {key}='2'"),
                Err(ErrorKind::DuplicateAttribute),
            ),
            (
                format!("p:{key}='1' longer:{key}='2'"),
                Ok(Some(ErrorKind::Namespace)),
            ),
        ] {
            let input = format!("<r xmlns:p='urn:s' xmlns:longer='urn:s'><x\n {fields} /></r>");
            compare(&input, Limits::DEFAULT);
            let borrowed = crate::Document::parse(&input);
            let owned = crate::OwnedDocument::parse(&input);
            assert_eq!(
                borrowed
                    .map(|doc| doc.errors().first().map(|e| e.kind))
                    .map_err(|e| e.kind),
                expected,
                "{input}"
            );
            assert_eq!(
                owned
                    .map(|doc| doc.errors().first().map(|e| e.kind))
                    .map_err(|e| e.kind),
                expected,
                "{input}"
            );
        }
    }
}

#[test]
fn both_trees_keep_scope_and_spans_when_switching_between_scanners() {
    use crate::{Document, OwnedDocument};
    for preamble in ["", "<!DOCTYPE r>", "<!DOCTYPE r [<!ENTITY e 'x'>]>"] {
        let source = format!(
            "{preamble}<r xmlns='urn:a'><p:x xmlns:p='urn:p' a='1' b='2'>abc</p:x><!--x--><s xmlns=''><q xml:id='k'/></s><é/><z>tail</z></r>"
        );
        for count in 0..=7 {
            let options =
                || ParseOptions::default().with_limits(Limits::DEFAULT.max_total_attributes(count));
            let borrowed = Document::parse_with(source.as_bytes(), options());
            let owned = OwnedDocument::parse_with(source.as_bytes(), options());
            if count < 6 {
                let position = ["<r ", "<p:x ", "<p:x ", "<p:x ", "<s ", "<q "][count];
                let error = Error::new(
                    ErrorKind::LimitExceeded(Limit::TotalAttributes),
                    source.find(position).unwrap(),
                );
                assert_eq!(borrowed.unwrap_err(), error);
                assert_eq!(owned.unwrap_err(), error);
                continue;
            }
            let (borrowed, owned) = (borrowed.unwrap(), owned.unwrap());
            let mut stack = vec![(borrowed.root(), owned.root())];
            while let Some((a, b)) = stack.pop() {
                assert_eq!(Some(a.origin()), b.origin());
                assert_eq!(a.name(), b.name().as_ref());
                assert_eq!(a.text(), b.text());
                assert_eq!(a.attributes(), b.attributes().collect::<Vec<_>>());
                assert_eq!(a.children().count(), b.children().count());
                if let Some(name) = a.name() {
                    let ns = match name.qualified() {
                        "p:x" => Some("urn:p"),
                        "s" | "q" => None,
                        _ => Some("urn:a"),
                    };
                    assert_eq!(name.namespace(), ns);
                    if name.qualified() == "p:x" {
                        assert_eq!(
                            &source[a.origin().input_range().unwrap()],
                            "<p:x xmlns:p='urn:p' a='1' b='2'>abc</p:x>"
                        );
                    }
                }
                stack.extend(a.children().zip(b.children()));
            }
        }
    }
}

#[test]
fn delimited_markup_matches_general_events_diagnostics_and_limits() {
    use crate::options::{NOCDATA, RECOVER};
    for doc in [
        "<r>a<![CDATA[b]]>&amp;c<!-- note --><?go data?><e/>d</r>",
        "<r><!----><![CDATA[]]><?go?><?go  ?><?go \r\n π?></r>",
        "<r><!--a-b--><![CDATA[x]y]]><?go a?b?><?go a\rb?></r>",
        "<r><!--π\r\n--><?π ?><?p:go?><![CDATA[\r]]></r>",
        "<r><?XML?><?xml-x?><?oasis-xml-catalog catalog='a'?></r>",
        "<r><?go!x?></r>",
        "<r><!--x--y--></r>",
        "<r><![CDATA[unterminated</r>",
    ] {
        for flags in [0, NOCDATA, RECOVER, NOCDATA | RECOVER] {
            for n in 0..=doc.len() {
                compare_flags(doc, Limits::DEFAULT.max_token_bytes(n), flags);
                compare_flags(doc, Limits::DEFAULT.max_owned_bytes(n), flags);
            }
            for n in 0..=10 {
                compare_flags(doc, Limits::DEFAULT.max_events(n), flags);
            }
        }
    }
    for n in 240..=258 {
        let data = format!("{}😀", "x".repeat(n));
        compare(
            &format!("<r><!--{data}--><?go {data}?><![CDATA[{data}]]></r>"),
            Limits::DEFAULT,
        );
    }
}

#[test]
fn interrupted_window_commits_the_last_token_and_text_lookahead() {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let input = b"<root><a/>text<!--note--><?go data?><![CDATA[z]]><child/></root>";
    for (index, end) in [6, 10, 15, 25, 36, 49, 57, 64].into_iter().enumerate() {
        for unwind in [false, true] {
            let mut parser = PushParser::new();
            let mut count = 0;
            let result = catch_unwind(AssertUnwindSafe(|| {
                parser.feed(input, |_, _| {
                    count += 1;
                    if count == index + 1 {
                        assert!(!unwind, "callback interrupted");
                        ControlFlow::Break(())
                    } else {
                        ControlFlow::Continue(())
                    }
                })
            }));
            if unwind {
                assert!(result.is_err());
            } else {
                let error = result.unwrap().unwrap_err();
                assert_eq!(error.kind, crate::ErrorKind::Aborted);
                assert_eq!(parser.finish(|_, _| panic!()).unwrap_err(), error);
            }
            assert_eq!(parser.position(), end, "event {index}");
        }
    }
}

#[test]
fn mixed_tree_nodes_keep_payloads_and_source_spans_across_cdata_modes() {
    use crate::{Document, OwnedDocument, options::NOCDATA};
    let input = "<r>a<![CDATA[b]]>c<!--π--><?go  data?><![CDATA[]]></r>";
    for flags in [0, NOCDATA] {
        let options = || ParseOptions::new(flags);
        let borrowed = Document::parse_with(input.as_bytes(), options()).unwrap();
        let owned = OwnedDocument::parse_with(input.as_bytes(), options()).unwrap();
        let mut expected = if flags == 0 {
            vec![("a", "a"), ("b", "<![CDATA[b]]>"), ("c", "c")]
        } else {
            vec![("abc", "a<![CDATA[b]]>c")]
        };
        expected.extend([("π", "<!--π-->"), ("data", "<?go  data?>")]);
        if flags == 0 {
            expected.push(("", "<![CDATA[]]>"));
        }
        let source = |origin: SourceOrigin| &input[origin.input_range().unwrap()];
        assert_eq!(
            borrowed
                .root_element()
                .children()
                .map(|n| (n.text().unwrap(), source(n.origin())))
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            owned
                .root_element()
                .children()
                .map(|n| (n.text().unwrap(), source(n.origin().unwrap())))
                .collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn reserved_xml_attributes_keep_normalization_and_warning_order() {
    use crate::options::{OLD10, PEDANTIC};
    for source in [
        "<r><name xml:lang='cs'>Jádro</name><name xml:lang='de'>Kern</name></r>",
        "<r xml:lang='en&#45;US' xml:space='pre&#115;erve'><i xml:base='urn:path'/></r>",
        "<r xml:lang='!' xml:space='bad' p:q='z'><e xml:lang='&#33;'/></r>",
        "<r xml:lang='en' xml:lang='de'/>",
        "<r xml:space='bad' xml:id='?' xml:lang='!'><i/></r>",
        "<r xmlns:xml='urn:bad' xml:lang='bad value' xml:space='x'/>",
    ] {
        for flags in [0, PEDANTIC, PEDANTIC | OLD10] {
            compare_flags(source, Limits::DEFAULT, flags);
            for limit in 0..=16 {
                compare_flags(source, Limits::DEFAULT.max_owned_bytes(limit), flags);
            }
        }
        compare_splits(source, Limits::DEFAULT);
    }
}

#[test]
fn long_text_preserves_terminator_errors_normalization_and_split_positions() {
    for n in [30, 31, 32, 33, 63, 255, 256, 257, 4096] {
        for suffix in [
            "é🦀",
            "]a]]b",
            "&amp;\r\n",
            "]]>",
            "&amp;]]>",
            "&missing;]]>",
        ] {
            let text = format!("{}{suffix}", "x".repeat(n));
            let input = format!("<r>{text}<e/></r>");
            for limit in [text.len() - 1, text.len(), text.len() + 1] {
                compare(&input, Limits::DEFAULT.max_token_bytes(limit));
            }
            compare(&input, Limits::DEFAULT.max_owned_bytes(text.len() - 1));
            let whole = pushed(&input, Limits::DEFAULT, 0);
            for cut in n + 2..=n + 3 + suffix.len() {
                assert_eq!(
                    pushed(&input, Limits::DEFAULT, cut),
                    whole,
                    "{cut} {suffix:?}"
                );
            }
        }
    }
}

#[test]
fn str_and_bytes_keep_the_same_encoding_and_character_checks() {
    use crate::{Document, OwnedDocument, save};
    let save = save::Options::DEFAULT;
    for text in [
        "\u{feff}<r>été🦀</r>",
        "\0<\0?xml",
        "<r>bad\u{ffff}</r>",
        "<?xml version='1.0' encoding='unknown'?><r>\u{1}</r>",
        "<?xml version='1.0' encoding='iso-8859-1'?><r>é</r>",
        "<!DOCTYPE r [<!ENTITY x 'é'>]><r>&x;</r>",
    ] {
        let borrowed = |doc: Document<'_>| (save::to_vec(&doc, &save), doc.errors().to_vec());
        let owned = |doc: OwnedDocument| (save::to_vec(&doc, &save), doc.errors().to_vec());
        assert_eq!(
            Document::parse(text).map(borrowed),
            Document::parse_bytes(text.as_bytes()).map(borrowed),
            "{text:?}"
        );
        assert_eq!(
            OwnedDocument::parse(text).map(owned),
            OwnedDocument::parse_bytes(text.as_bytes()).map(owned),
            "{text:?}"
        );
    }
}
