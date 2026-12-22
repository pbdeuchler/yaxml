use super::*;
use std::borrow::Cow;

fn buffer(limit: usize) -> TokenBuffer {
    TokenBuffer {
        text: String::new(),
        offset: 7,
        limit,
        ceiling: Limit::TokenBytes,
    }
}

fn name() -> Name<'static> {
    Name::new("p:r", Some(Cow::Borrowed("urn:r"))).unwrap()
}

fn element() -> Element<'static> {
    Element {
        name: name(),
        attributes: vec![crate::Attribute {
            name: name(),
            value: Cow::Borrowed("value"),
        }]
        .into(),
    }
}

#[test]
fn scratch_capacity_growth_and_limits() {
    for limit in [0, 1, 3, 63, 64, 65, 1024] {
        let mut buffer = buffer(limit);
        buffer.push("").unwrap();
        for _ in 0..limit {
            buffer.push("x").unwrap();
            assert!(buffer.text.capacity() <= limit);
        }
        assert_eq!(buffer.text.len(), limit);
        assert_eq!(
            buffer.push("x").unwrap_err(),
            Error::new(ErrorKind::LimitExceeded(Limit::TokenBytes), 7)
        );
        assert_eq!(buffer.text.len(), limit);
        assert!(buffer.check_size(usize::MAX).is_err());
    }
    let mut buffer = buffer(1024);
    buffer.push(&"x".repeat(900)).unwrap();
    let capacity = buffer.text.capacity();
    buffer.text.clear();
    buffer.limit = 1;
    buffer.ceiling = Limit::OutputBytes;
    buffer.push("x").unwrap();
    assert_eq!(buffer.text.capacity(), capacity);
    assert_eq!(
        buffer.push("x").unwrap_err().kind,
        ErrorKind::LimitExceeded(Limit::OutputBytes)
    );
}

#[test]
fn escaping_preserves_logical_values_and_bounds_expansion() {
    for (value, attribute, expected) in [
        ("", false, ""),
        ("ordinary é🙂", false, "ordinary é🙂"),
        ("&<>\r\n\t\"", false, "&amp;&lt;&gt;&#13;\n\t\""),
        ("&<>\r\n\t\"", true, "&amp;&lt;>&#13;&#10;&#9;&quot;"),
    ] {
        let mut actual = buffer(expected.len());
        let direct = actual.escaped(value, attribute).unwrap();
        assert_eq!(direct.unwrap_or(&actual.text), expected);
        if !expected.is_empty() {
            let mut short = buffer(expected.len() - 1);
            assert_eq!(
                short.escaped(value, attribute).unwrap_err().kind,
                ErrorKind::LimitExceeded(Limit::TokenBytes)
            );
            assert!(short.text.len() <= short.limit);
        }
    }
    let mut empty = buffer(0);
    assert!(empty.escaped("a", false).is_err());
    assert_eq!(empty.text.capacity(), 0);
}

#[test]
fn name_coherence_checks_spelling_and_namespace() {
    check_name(&name(), &name(), 9).unwrap();
    for (supplied, expected) in [
        (
            Name::new("q:r", Some(Cow::Borrowed("urn:r"))).unwrap(),
            ErrorKind::InvalidName,
        ),
        (
            Name::new("p:other", Some(Cow::Borrowed("urn:r"))).unwrap(),
            ErrorKind::InvalidName,
        ),
        (Name::new("p:r", None).unwrap(), ErrorKind::Namespace),
    ] {
        assert_eq!(
            check_name(&supplied, &name(), 9).unwrap_err(),
            Error::new(expected, 9)
        );
    }
}

#[test]
fn element_coherence_checks_structure_and_values() {
    check_element(&element(), &element(), 3).unwrap();
    let mut parsed = element();
    parsed.attributes = Vec::new().into();
    assert_eq!(
        check_element(&element(), &parsed, 3).unwrap_err().kind,
        ErrorKind::InvalidName
    );
    let mut parsed = element();
    parsed.attributes.to_mut()[0].name =
        Name::new("p:other", Some(Cow::Borrowed("urn:r"))).unwrap();
    assert_eq!(
        check_element(&element(), &parsed, 3).unwrap_err().kind,
        ErrorKind::InvalidName
    );
    let mut parsed = element();
    parsed.attributes.to_mut()[0].value = Cow::Borrowed("changed");
    assert_eq!(
        check_element(&element(), &parsed, 3).unwrap_err().kind,
        ErrorKind::Syntax
    );
}

#[test]
fn event_coherence_rejects_changed_kinds_and_declaration_fields() {
    let declaration = crate::Declaration {
        version: "1.0",
        encoding: Some("UTF-8"),
        standalone: None,
    };
    for (supplied, parsed, expected) in [
        (
            Event::Declaration(declaration),
            Some(Event::Declaration(declaration)),
            Ok(()),
        ),
        (
            Event::Declaration(declaration),
            Some(Event::Declaration(crate::Declaration {
                standalone: Some(true),
                ..declaration
            })),
            Err(Error::new(ErrorKind::InvalidDeclaration, 11)),
        ),
        (
            Event::ProcessingInstruction {
                target: Cow::Borrowed("pi"),
                data: Cow::Borrowed(""),
            },
            Some(Event::ProcessingInstruction {
                target: Cow::Borrowed("other"),
                data: Cow::Borrowed(""),
            }),
            Err(Error::new(ErrorKind::InvalidName, 11)),
        ),
        (
            Event::Start(element()),
            Some(Event::Empty(element())),
            Err(Error::new(ErrorKind::Syntax, 11)),
        ),
        (Event::Text(Cow::Borrowed("")), None, Ok(())),
    ] {
        assert_eq!(check_event(&supplied, parsed.as_ref(), 11), expected);
    }
}

#[test]
fn complete_document_guards_include_empty_events_and_finish() {
    let document = Document::parse("<r/>").unwrap();
    let owned = OwnedDocument::parse("<r/>").unwrap();
    let mut writer = Writer::new(Vec::new());
    assert!(matches!(writer.status, Status::Fresh));
    writer.write_event(&Event::Text(Cow::Borrowed(""))).unwrap();
    assert!(matches!(writer.status, Status::Active));
    assert!(matches!(
        writer.write_document(&document),
        Err(WriteError::Xml(Error {
            kind: ErrorKind::InvalidState,
            offset: 0
        }))
    ));
    assert!(matches!(writer.status, Status::Failed));
    assert!(writer.into_inner().is_empty());

    let mut writer = Writer::new(Vec::new());
    writer.write_owned_document(&owned).unwrap();
    assert!(matches!(writer.status, Status::Finished));
    writer.finish().unwrap();
    assert!(matches!(
        writer.write_document(&document),
        Err(WriteError::Xml(Error {
            kind: ErrorKind::InvalidState,
            offset: 4
        }))
    ));
    assert!(matches!(writer.status, Status::Failed));
    assert_eq!(writer.into_inner(), b"<r/>");
}

#[test]
fn complete_document_flush_failure_and_panic_stay_terminal() {
    struct Sink {
        bytes: Vec<u8>,
        panic: bool,
        flushes: usize,
    }
    impl Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            self.flushes += 1;
            assert!(!self.panic, "flush panic");
            Err(io::Error::other("flush failure"))
        }
    }
    let document = Document::parse("<r/>").unwrap();
    for panic in [false, true] {
        let mut writer = Writer::new(Sink {
            bytes: Vec::new(),
            panic,
            flushes: 0,
        });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            writer.write_document(&document)
        }));
        if panic {
            assert!(result.is_err());
        } else {
            assert!(
                matches!(result.unwrap(), Err(WriteError::Io(error)) if error.to_string() == "flush failure")
            );
        }
        assert_eq!(writer.position(), 4);
        assert!(matches!(writer.status, Status::Failed));
        assert!(matches!(
            writer.finish(),
            Err(WriteError::Xml(Error {
                kind: ErrorKind::InvalidState,
                ..
            }))
        ));
        let sink = writer.into_inner();
        assert_eq!(sink.bytes, b"<r/>");
        assert_eq!(sink.flushes, 1);
    }
}

/// Compare the direct state transitions to the full encoded-token parser.
/// Even a rejected event has a precise prospective output offset.
fn compare_reparse(events: &[Event<'_>], limits: WriterLimits) {
    let make = || Writer::with_limits(Vec::new(), limits);
    let (mut actual, mut oracle) = (make(), make());
    // Exercise the independent, copying parser including its original
    // per-name URI charges and allocation order.
    oracle.state.stop_lending();
    for event in events {
        oracle.reset_buffer();
        let expected = oracle.encode_event(event).and_then(|encoded| {
            let kind = match encoded {
                Encoded::Buffered(kind, _) => kind,
                Encoded::Text(text) => {
                    oracle.buffer.push(text)?;
                    TokenKind::Text
                }
            };
            oracle.validate_characters(&oracle.buffer.text)?;
            let raw = &oracle.buffer.text;
            let start = oracle.position;
            let kept = oracle.state.errors().len();
            let parsed = oracle.state.process_token(
                kind,
                raw,
                start..start + raw.len(),
                |raw, offset, budget| budget.copy(raw, offset),
            )?;
            check_event(event, parsed.as_ref(), start).map_err(|error| {
                oracle.state.errors()[kept..]
                    .iter()
                    .copied()
                    .find(|e| e.kind == ErrorKind::Namespace)
                    .unwrap_or(error)
            })
        });
        let result = actual.prepare(event);
        assert_eq!(result.map(drop), expected, "{event:?} {limits:?}");
        if expected.is_err() {
            return;
        }
        assert_eq!(actual.state.headroom(), oracle.state.headroom());
        assert_eq!(actual.state.errors(), oracle.state.errors());
        let output = result.unwrap().unwrap_or(&actual.buffer.text);
        assert_eq!(output, oracle.buffer.text);
        actual.position += output.len();
        oracle.position += oracle.buffer.text.len();
    }
    assert_eq!(
        actual.state.validate_finish(actual.position()),
        oracle.state.validate_finish(oracle.position())
    );
}

#[test]
fn direct_validation_matches_reparsing_at_every_budget_boundary() {
    for input in [
        "<r a='&amp;' b='q' c='&quot;&#9;'><child/>é&amp;]]&gt;&#13;</r>",
        "<r><é a='&#10;'/><n a='x' b='y'>x</n></r>",
        "<r><a xmlns='urn:a'><b a='v'/></a><b/></r>",
        "<r xmlns:p='urn:x'><p:s p:a='v'>text</p:s></r>",
        "<r xml:id='test'>a<!-- c --><![CDATA[b]]>c</r>",
    ] {
        let mut reader = crate::Reader::new(input.as_bytes()).unwrap();
        let mut events = vec![Event::Text(Cow::Borrowed(" \r\n"))];
        while let Some(event) = reader.read_event().unwrap() {
            events.push(event);
            events.push(Event::Text(Cow::Borrowed("")));
        }
        let limits = WriterLimits::DEFAULT;
        for n in 0..=input.len() + 16 {
            compare_reparse(&events, limits.max_owned_bytes(n));
            compare_reparse(&events, limits.max_output_bytes(n));
            compare_reparse(&events, limits.max_token_bytes(n));
        }
        for n in 0..=events.len() {
            compare_reparse(&events, limits.max_events(n));
            compare_reparse(&events, limits.max_attributes(n));
            compare_reparse(&events, limits.max_depth(n));
        }
    }
}

#[test]
fn direct_validation_rejects_forged_metadata_duplicates_and_invalid_characters() {
    let name = |key| Name::new(key, None).unwrap();
    let start = || {
        Event::Start(Element {
            name: name("r"),
            attributes: Default::default(),
        })
    };
    let attribute = crate::Attribute {
        name: name("a"),
        value: Cow::Borrowed("&"),
    };
    for bad in [
        Event::End(Name::new("r", Some(Cow::Borrowed("urn:wrong"))).unwrap()),
        Event::End(name("s")),
        Event::Text(Cow::Borrowed("a&\u{0}")),
        Event::Text(Cow::Borrowed("a\u{ffff}")),
        Event::Empty(Element {
            name: name("a"),
            attributes: vec![attribute.clone(), attribute.clone()].into(),
        }),
        Event::Empty(Element {
            name: name("a"),
            attributes: vec![crate::Attribute {
                name: Name::new("a", Some(Cow::Borrowed(""))).unwrap(),
                value: Cow::Borrowed("v"),
            }]
            .into(),
        }),
    ] {
        let mut writer = Writer::new(Vec::new());
        writer.write_event(&start()).unwrap();
        assert!(matches!(writer.write_event(&bad), Err(WriteError::Xml(_))));
        assert_eq!(writer.into_inner(), b"<r>");
        compare_reparse(&[start(), bad], WriterLimits::DEFAULT);
    }
}

#[test]
fn byte_escape_matches_scalar_spelling_across_blocks() {
    let input: String = (0..=127)
        .map(char::from)
        .chain("é中🙂\u{fffe}".chars())
        .collect();
    for attribute in [false, true] {
        for pad in 0..=33 {
            let text = format!("{}{input}&&<>\r\n\"'{}", "x".repeat(pad), "界".repeat(80));
            let mut expected = String::new();
            for c in text.chars() {
                match c {
                    '&' => expected.push_str("&amp;"),
                    '<' => expected.push_str("&lt;"),
                    '>' if !attribute => expected.push_str("&gt;"),
                    '"' if attribute => expected.push_str("&quot;"),
                    '\r' => expected.push_str("&#13;"),
                    '\n' if attribute => expected.push_str("&#10;"),
                    '\t' if attribute => expected.push_str("&#9;"),
                    _ => expected.push(c),
                }
            }
            let mut out = buffer(expected.len());
            let direct = out.escaped(&text, attribute).unwrap();
            assert_eq!(direct.unwrap_or(&out.text), expected);
        }
    }
}

#[test]
fn lent_writer_bindings_match_copied_uri_costs_and_failure_offsets() {
    let bindings: String = (0..20).map(|i| format!(" xmlns:p{i}='urn:{i}'")).collect();
    for input in [
        "<r xmlns='urn:one'><x xmlns='urn:two'><i xmlns=''/></x><y/></r>".to_owned(),
        "<p:r xmlns:p='urn:a&amp;b'><p:x p:v='&quot;'/><p:x xmlns:p='urn:next' p:v='q'>text</p:x></p:r>".to_owned(),
        format!("<r{bindings}><p0:a p1:k='&amp;'><p19:b xmlns:p0='urn:other' p0:z='v'/></p0:a></r>"),
    ] {
        let mut reader=crate::Reader::new(input.as_bytes()).unwrap();
        let mut events=Vec::new();
        while let Some(event)=reader.read_event().unwrap() {events.push(event);}
        for n in 0..=input.len()*2 {
            compare_reparse(&events, WriterLimits::DEFAULT.max_owned_bytes(n));
        }
        let mut forged = events;
        let Some(Event::Empty(element)) = forged.iter_mut().find(|e|matches!(e,Event::Empty(_))) else {unreachable!()};
        element.name.set_namespace(Some(Cow::Borrowed("urn:forged")));
        compare_reparse(&forged, WriterLimits::DEFAULT);
        let mut writer=Writer::new(Vec::new());
        for event in &forged {
            let start=writer.position();
            if matches!(event,Event::Empty(_)) {
                assert!(matches!(writer.write_event(event),Err(WriteError::Xml(Error{kind:ErrorKind::Namespace,..}))));
                assert_eq!(writer.into_inner().len(),start);
                break;
            }
            writer.write_event(event).unwrap();
        }
    }
}

#[test]
fn unchanged_text_borrows_output_but_still_validates_before_writing() {
    let mut writer = Writer::new(Vec::new());
    writer
        .write_event(&Event::Start(Element {
            name: Name::new("r", None).unwrap(),
            attributes: Default::default(),
        }))
        .unwrap();
    let capacity = writer.buffer.text.capacity();
    let text = "é🌳\t\n".repeat(1024);
    writer
        .write_event(&Event::Text(Cow::Borrowed(&text)))
        .unwrap();
    assert_eq!(writer.buffer.text.capacity(), capacity);
    let bad = format!("{text}\u{ffff}");
    assert!(
        matches!(writer.write_event(&Event::Text(Cow::Borrowed(&bad))), Err(WriteError::Xml(Error{kind:ErrorKind::InvalidCharacter, offset})) if offset == 3 + 2 * text.len())
    );
    assert_eq!(writer.into_inner(), format!("<r>{text}").as_bytes());
}

#[test]
fn checked_leaf_output_preserves_charges_reserved_targets_and_phase_errors() {
    let root = || {
        Event::Start(Element {
            name: Name::new("r", None).unwrap(),
            attributes: Default::default(),
        })
    };
    for leaf in [
        Event::Cdata(Cow::Borrowed("abc")),
        Event::Cdata(Cow::Borrowed("a\rb")),
        Event::Comment(Cow::Borrowed("a-b")),
        Event::Comment(Cow::Borrowed("a\rb")),
        Event::Comment(Cow::Borrowed("bad-")),
        Event::Cdata(Cow::Borrowed("]]>")),
    ]
    .into_iter()
    .chain(
        ["ok", "a b", "xml", "XMLabc", "oasis-xml-catalog", "é"]
            .into_iter()
            .flat_map(|target| {
                ["", "a\rb", "data", "?>"].map(|data| Event::ProcessingInstruction {
                    target: Cow::Borrowed(target),
                    data: Cow::Borrowed(data),
                })
            }),
    ) {
        let events = [root(), leaf];
        for limits in [
            WriterLimits::DEFAULT,
            WriterLimits::DEFAULT.max_owned_bytes(2),
            WriterLimits::DEFAULT.max_events(1),
        ] {
            compare_reparse(&events[1..], limits);
            compare_reparse(&events, limits);
        }
    }
}
