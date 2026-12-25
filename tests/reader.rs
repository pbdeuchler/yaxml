use std::borrow::Cow;

use yaxml::{
    Document, Error, ErrorKind, Event, Limit, Limits, OwnedDocument, ParseOptions, Reader, options,
};

#[test]
fn string_reader_borrows_and_still_checks_xml_characters() {
    let input = String::from("<根>é</根>");
    let mut reader = Reader::from_str(&input).unwrap();
    assert!(matches!(reader.read_event(), Ok(Some(Event::Start(_)))));
    let Some(Event::Text(Cow::Borrowed(value))) = reader.read_event().unwrap() else {
        panic!("expected borrowed text");
    };
    assert_eq!(reader.event_range(), Some(5..7));
    assert!(std::ptr::eq(value, &input[5..7]));
    let err = Reader::from_str("<根>\0</根>").err().unwrap();
    assert_eq!((err.kind, err.offset), (ErrorKind::InvalidCharacter, 5));
}

#[test]
fn normalized_suffix_borrows_without_changing_extent_or_budget() {
    let input = "<r>\r\né</r>";
    let options = |bytes| ParseOptions::DEFAULT.limits(Limits::DEFAULT.max_owned_bytes(bytes));
    let mut reader = Reader::from_str_with_options(input, options(4)).unwrap();
    reader.read_event().unwrap();
    let Some(Event::Text(Cow::Borrowed(text))) = reader.read_event().unwrap() else {
        panic!("expected a normalized slice");
    };
    assert!(std::ptr::eq(text, &input[4..7]));
    assert_eq!(reader.event_range(), Some(3..7));
    let doc = Document::parse_str_with(input, options(4)).unwrap();
    let child = doc.root_element().first_child().unwrap();
    assert_eq!(child.range(), Some(3..7));
    assert_eq!(child.text(), Some("\né"));
    let err = Document::parse_str_with(input, options(3)).unwrap_err();
    assert_eq!(
        (err.kind, err.offset),
        (ErrorKind::LimitExceeded(Limit::OwnedBytes), 3)
    );

    // NOCDATA can reuse the normalized allocation for an adjacent chunk.
    let joined = Document::parse_str_with(
        "<r>\r\n<![CDATA[x]]></r>",
        ParseOptions::new(options::NOCDATA).limits(Limits::DEFAULT.max_owned_bytes(2)),
    )
    .unwrap();
    assert_eq!(joined.root_element().content().as_deref(), Some("\nx"));
    for (raw, expected) in [
        ("\r\n&amp;", "\n&"),
        ("\r\nx\ry", "\nx\ny"),
        ("\r\n\r\n", "\n\n"),
    ] {
        let input = format!("<r>{raw}</r>");
        let doc = Document::parse(&input).unwrap();
        assert_eq!(doc.root_element().content().as_deref(), Some(expected));
    }
}

#[test]
fn string_options_preserve_events_origins_and_errors() {
    for (input, flags) in [
        ("\u{feff}<前:根 xmlns:前='urn:u'>é</前:根>", 0),
        ("<r><a>\0</b></r>", options::RECOVER),
        (
            "<!DOCTYPE r [<!ENTITY e '<中/>'>]><r>&e;</r>",
            options::NOENT,
        ),
        ("<r><🙂/></r>", options::OLD10),
        ("<?xml version='1.0' encoding='ISO-8859-1'?><r>é</r>", 0),
        ("<?xml version='1.x'?><r>\0</r>", 0),
        ("<r/>", options::NOBLANKS),
    ] {
        let text = Reader::from_str_with_options(input, ParseOptions::new(flags));
        let bytes = Reader::with_options(input.as_bytes(), ParseOptions::new(flags));
        match (text, bytes) {
            (Ok(mut text), Ok(mut bytes)) => loop {
                let event = text.read_event();
                assert_eq!(event, bytes.read_event(), "{input}");
                assert_eq!(text.position(), bytes.position(), "{input}");
                assert_eq!(text.event_origin(), bytes.event_origin(), "{input}");
                assert_eq!(text.errors(), bytes.errors(), "{input}");
                if !matches!(event, Ok(Some(_))) {
                    break;
                }
            },
            (text, bytes) => assert_eq!(text.err(), bytes.err(), "{input}"),
        }
    }
}

#[test]
fn string_entry_points_apply_byte_limits_and_recovery() {
    let input = "<根>é</根>";
    let short = || ParseOptions::DEFAULT.limits(Limits::DEFAULT.max_input_bytes(input.len() - 1));
    for err in [
        Reader::from_str_with_options(input, short()).err().unwrap(),
        Document::parse_str_with(input, short()).unwrap_err(),
        OwnedDocument::parse_str_with(input, short()).unwrap_err(),
    ] {
        assert_eq!(err.kind, ErrorKind::LimitExceeded(Limit::InputBytes));
    }
    let broken = "<根>é\0</根>";
    let recover = || ParseOptions::new(options::RECOVER);
    let tree = Document::parse_str_with(broken, recover()).unwrap();
    let owned = OwnedDocument::parse_str_with(broken, recover()).unwrap();
    assert_eq!(tree.root_element().content().as_deref(), Some("é"));
    assert_eq!(
        tree.root_element().content(),
        owned.root_element().content()
    );
    assert_eq!(tree.errors(), owned.errors());
    assert_eq!(tree.errors()[0].kind, ErrorKind::InvalidCharacter);
    assert_eq!(tree.errors()[0].offset, 7);
}

#[test]
fn string_parsers_preserve_forced_encoding_behavior() {
    let input = "<r>é</r>";
    let forced = || {
        ParseOptions::DEFAULT.encoding(Some(yaxml::encoding::Handler::open("ISO-8859-1").unwrap()))
    };
    assert_eq!(
        Reader::from_str_with_options(input, forced())
            .err()
            .unwrap()
            .kind,
        ErrorKind::UnsupportedOption
    );
    assert_eq!(
        Document::parse_str_with(input, forced()).unwrap_err().kind,
        ErrorKind::UnsupportedOption
    );
    let owned = OwnedDocument::parse_str_with(input, forced()).unwrap();
    assert_eq!(
        owned.root_element().content().as_deref(),
        Some("\u{c3}\u{a9}")
    );
}

#[test]
fn unicode_tag_names_respect_every_token_boundary() {
    let input = "<前:根 xmlns:前='urn:u' 前:属='é'/>";
    for limit in 0..=input.len() {
        let options = ParseOptions::DEFAULT.limits(Limits::DEFAULT.max_token_bytes(limit));
        let mut reader = Reader::from_str_with_options(input, options).unwrap();
        let event = reader.read_event();
        if limit < input.len() {
            assert_eq!(
                event.unwrap_err().kind,
                ErrorKind::LimitExceeded(Limit::TokenBytes)
            );
        } else {
            let Some(Event::Empty(element)) = event.unwrap() else {
                panic!("expected an empty element");
            };
            assert_eq!(element.name.prefix(), Some("前"));
            assert_eq!(element.name.local(), "根");
            assert_eq!(element.attributes[1].name.namespace(), Some("urn:u"));
        }
    }
    // The compact scanner's u16 window can split a multi-byte character.
    let long = format!("<根{}前/>", "a".repeat(u16::MAX as usize - 5));
    read(long.as_bytes()).unwrap();
}

/// The events, or the first error: the one that stopped the reader, or a
/// namespace error it kept (warnings, such as a relative default namespace
/// URI, do not count).
fn read(input: &[u8]) -> Result<Vec<Event<'_>>, Error> {
    let mut reader = Reader::new(input)?;
    let mut events = Vec::new();
    while let Some(event) = reader.read_event()? {
        events.push(event);
    }
    assert!(reader.read_event()?.is_none());
    assert_eq!(reader.position(), input.len());
    match (reader.errors().iter()).find(|error| !matches!(error.kind, ErrorKind::Warning(_))) {
        Some(&error) => Err(error),
        None => Ok(events),
    }
}

#[test]
fn accepted_document_forms() {
    for input in [
        "<r/>",
        "<r></r>",
        "\u{feff}<r/>",
        " \r\n<r/> \t",
        "<!--before--><?pi?><r/><!--after--><?pi data ?>",
        "<?xml version='1.0'?><r/>",
        "<?xml version = \"1.0\" encoding='utf-8' standalone='no' ?><r/>",
        "<?xml version='1.0' standalone='yes'?><r/>",
        "<r a='>' b=\"&lt;&amp;\"> > <![CDATA[<&]]><!--ok--><?pi x?></r>",
        "<r xmlns='u' xmlns:p='p'><p:a a='v'/><a xmlns=''/></r>",
        "<r xml:lang='en' xmlns:xml='http://www.w3.org/XML/1998/namespace'/>",
        "<r xmlns:p='u' p:a='1' a='2'/>",
    ] {
        read(input.as_bytes()).unwrap_or_else(|e| panic!("{input:?}: {e}"));
    }
}

#[test]
fn malformed_documents_are_rejected() {
    use ErrorKind::*;
    for (input, expected) in [
        ("", MissingRoot),
        (" \n", MissingRoot),
        ("<!--only-->", MissingRoot),
        ("<r>", UnexpectedEof),
        ("<r", UnexpectedEof),
        ("<r a='x>", UnexpectedEof),
        ("<r a='&amp;<", UnexpectedEof),
        ("<r><!--", UnexpectedEof),
        ("<r><![CDATA[x", UnexpectedEof),
        ("<?pi", UnexpectedEof),
        ("<r></s>", MismatchedEndTag),
        ("</r>", MismatchedEndTag),
        ("<r/><s/>", MultipleRoots),
        ("x<r/>", TextOutsideRoot),
        ("<r/>x", TextOutsideRoot),
        ("&#32;<r/>", TextOutsideRoot),
        ("<![CDATA[ ]]><r/>", TextOutsideRoot),
        ("<r>]]></r>", Syntax),
        ("<r><!--a--b--></r>", Syntax),
        ("<r><!--a---></r>", Syntax),
        ("<!other><r/>", Syntax),
        ("<r a=x/>", Syntax),
        ("<r a 'v'/>", Syntax),
        ("<r a='<'/>", Syntax),
        ("<r a='&bad;<x'/>", Syntax),
        ("<r a='v'b='v'/>", Syntax),
        ("<r / >", InvalidName),
        ("<r></r a>", Syntax),
        ("<r></ r>", InvalidName),
        ("< r/>", InvalidName),
        ("<1/>", InvalidName),
        ("<\u{300}/>", InvalidName),
        ("<根 属='1' 属='2'/>", DuplicateAttribute),
        ("<a:b:c/>", Namespace),
        ("<:a/>", Namespace),
        ("<a:/>", Namespace),
        ("<r a::b='v'/>", Namespace),
        ("<?a:b?><r/>", Namespace),
        ("<r a='1' a='2'/>", DuplicateAttribute),
        ("<p:r/>", Namespace),
        ("<r p:a='v'/>", Namespace),
        ("<xmlns:r/>", Namespace),
        ("<r xmlns:p=''/>", Namespace),
        ("<r xmlns:xmlns='u'/>", Namespace),
        ("<r xmlns:xml='u'/>", Namespace),
        (
            "<r xmlns='http://www.w3.org/XML/1998/namespace'/>",
            Namespace,
        ),
        (
            "<r xmlns:p='http://www.w3.org/XML/1998/namespace'/>",
            Namespace,
        ),
        ("<r xmlns='http://www.w3.org/2000/xmlns/'/>", Namespace),
        ("<r xmlns:p='http://www.w3.org/2000/xmlns/'/>", Namespace),
        ("<r xmlns:p='u' xmlns:q='u' p:a='1' q:a='2'/>", Namespace),
        ("<r><s xmlns:p='u'/><p:s/></r>", Namespace),
        ("<r>&unknown;</r>", UnknownEntity),
        ("<r>&amp</r>", InvalidReference),
        ("<r>&#;</r>", InvalidReference),
        ("<r>&#x;</r>", InvalidReference),
        ("<r>&#X41;</r>", InvalidReference),
        ("<r>&#+1;</r>", InvalidReference),
        ("<r>&#01_2;</r>", InvalidReference),
        ("<r>&#-1;</r>", InvalidReference),
        ("<r>&#x+41;</r>", InvalidReference),
        ("<r>&#xGG;</r>", InvalidReference),
        ("<r>&#99999999999999999;</r>", InvalidReference),
        ("<r>&#0;</r>", InvalidReference),
        ("<r>&#xD800;</r>", InvalidReference),
        ("<r>&#xFFFE;</r>", InvalidReference),
        ("<r>&#x110000;</r>", InvalidReference),
        ("<r>\u{0}</r>", InvalidCharacter),
        ("<r>\u{b}</r>", InvalidCharacter),
        ("<r>\u{fffe}</r>", InvalidCharacter),
        ("<?xml?><r/>", InvalidDeclaration),
        ("<?XML version='1.0'?><r/>", InvalidDeclaration),
        (" <?xml version='1.0'?><r/>", InvalidDeclaration),
        ("<r><?xml version='1.0'?></r>", InvalidDeclaration),
        (
            "<?xml version='1.0'?><?xml version='1.0'?><r/>",
            InvalidDeclaration,
        ),
        ("<?xml version='1.x'?><r/>", InvalidDeclaration),
        ("<?xml standalone='yes'?><r/>", InvalidDeclaration),
        (
            "<?xml version='1.0' version='1.0'?><r/>",
            InvalidDeclaration,
        ),
        (
            "<?xml version='1.0' standalone='maybe'?><r/>",
            InvalidDeclaration,
        ),
        (
            "<?xml version='1.0' standalone='yes' encoding='UTF-8'?><r/>",
            InvalidDeclaration,
        ),
        (
            "<?xml version='1.0' standalone='yes' standalone='no'?><r/>",
            InvalidDeclaration,
        ),
        ("<?xml version=1.0?><r/>", InvalidDeclaration),
        (
            "<?xml version='1.0' encoding='ISO-8859-1'?><r/>",
            UnsupportedEncoding,
        ),
    ] {
        assert_eq!(
            read(input.as_bytes()).unwrap_err().kind,
            expected,
            "{input:?}"
        );
    }
}

#[test]
fn byte_validation_and_offsets() {
    for (input, kind, offset) in [
        (b"<r>\xff</r>".as_slice(), ErrorKind::InvalidUtf8, 3),
        (b"\xff\xfe<\0r\0/\0>\0", ErrorKind::UnsupportedEncoding, 0),
        (b"\xfe\xff\0<\0r", ErrorKind::UnsupportedEncoding, 0),
        (b"\0\0\xfe\xff", ErrorKind::UnsupportedEncoding, 0),
        (b"\0<\0?", ErrorKind::UnsupportedEncoding, 0),
        (b"<r>\0</r>", ErrorKind::InvalidCharacter, 3),
        (b"<r a='x&bad;' />", ErrorKind::UnknownEntity, 7),
        (b"<r>x&#0;</r>", ErrorKind::InvalidReference, 4),
    ] {
        let error = read(input).unwrap_err();
        assert_eq!((error.kind, error.offset), (kind, offset), "{input:?}");
        assert_eq!(
            format!("{error}"),
            format!("XML error {kind:?} at byte {offset}")
        );
        let _: &dyn std::error::Error = &error;
    }
}

#[test]
fn logical_values_and_source_ranges() {
    let input = "\u{feff}<?xml version='1.0'?>\r\n<r a='\t\n\r\n&#xA;&#13;&lt;&gt;&amp;&apos;&quot;'>a\r\nb\rc&#xD;&#10;<![CDATA[x\r\ny&z]]><!--a\rb--><?p \r\nvalue\r?></r> ";
    let mut reader = Reader::new(input.as_bytes()).unwrap();
    assert_eq!(reader.position(), 3);
    assert_eq!(reader.event_range(), None);
    let mut ranges = Vec::new();
    let mut events = Vec::new();
    while let Some(event) = reader.read_event().unwrap() {
        ranges.push(reader.event_range().expect("direct input event"));
        events.push(event);
    }
    let Event::Declaration(d) = &events[0] else {
        panic!()
    };
    assert_eq!((d.version, d.encoding, d.standalone), ("1.0", None, None));
    let Event::Start(element) = &events[1] else {
        panic!()
    };
    assert_eq!(element.attributes[0].value, "   \n\r<>&'\"");
    let Event::Text(text) = &events[2] else {
        panic!()
    };
    assert_eq!(text, "a\nb\nc\r\n");
    assert!(matches!(&events[3], Event::Cdata(v) if v == "x\ny&z"));
    assert!(matches!(&events[4], Event::Comment(v) if v == "a\nb"));
    assert!(
        matches!(&events[5], Event::ProcessingInstruction {target: Cow::Borrowed("p"), data} if data == "value\n")
    );
    assert!(matches!(&events[6], Event::End(n) if n.qualified() == "r"));
    for (range, expected) in ranges.iter().zip([
        "<?xml version='1.0'?>",
        "<r a='\t\n\r\n&#xA;&#13;&lt;&gt;&amp;&apos;&quot;'>",
        "a\r\nb\rc&#xD;&#10;",
        "<![CDATA[x\r\ny&z]]>",
        "<!--a\rb-->",
        "<?p \r\nvalue\r?>",
        "</r>",
    ]) {
        assert_eq!(&input[range.clone()], expected);
    }
}

#[test]
fn xmlns_as_a_local_name_is_an_ordinary_attribute() {
    for sep in ["=", " = "] {
        let input = format!("<r p:xmlns{sep}'v' xmlns='urn:d' xmlns:p='urn:p'/>");
        let events = read(input.as_bytes()).unwrap();
        let Event::Empty(element) = &events[0] else {
            panic!()
        };
        assert_eq!(element.name.namespace(), Some("urn:d"));
        assert_eq!(element.attributes[0].name.namespace(), Some("urn:p"));
        assert_eq!(element.attributes[0].name.local(), "xmlns");
    }
}

#[test]
fn namespaces_shadow_and_unwind() {
    let events = read(b"<r xmlns='urn:d' xmlns:p='urn:p'><p:c xmlns:p='urn:q' p:a='1' a='2'/><p:c/><c xmlns=''/><c/></r>").unwrap();
    let mut names = Vec::new();
    for event in &events {
        let element = match event {
            Event::Start(e) | Event::Empty(e) => e,
            _ => continue,
        };
        names.push((element.name.qualified(), element.name.namespace()));
    }
    assert_eq!(
        names,
        [
            ("r", Some("urn:d")),
            ("p:c", Some("urn:q")),
            ("p:c", Some("urn:p")),
            ("c", None),
            ("c", Some("urn:d"))
        ]
    );
    let Event::Empty(element) = &events[1] else {
        panic!()
    };
    assert_eq!(
        element.attributes[0].name.namespace(),
        Some("http://www.w3.org/2000/xmlns/")
    );
    assert_eq!(element.attributes[1].name.namespace(), Some("urn:q"));
    assert_eq!(element.attributes[2].name.namespace(), None);

    let events = read(b"<p:r xmlns:p='urn:&#x61;'><p:c/></p:r>").unwrap();
    for event in events {
        let name = match event {
            Event::Start(e) | Event::Empty(e) => e.name,
            Event::End(n) => n,
            _ => continue,
        };
        assert_eq!(name.namespace(), Some("urn:a"));
    }
}

#[test]
fn resource_limits_are_inclusive() {
    for (input, limits, expected) in [
        (
            b"<r/>".as_slice(),
            Limits::default().max_input_bytes(3),
            Limit::InputBytes,
        ),
        (
            b"<r/>",
            Limits::default().max_token_bytes(3),
            Limit::TokenBytes,
        ),
        (
            b"<r>abcd</r>",
            Limits::default().max_token_bytes(3),
            Limit::TokenBytes,
        ),
        (
            b"<!--x--><r/>",
            Limits::default().max_token_bytes(7),
            Limit::TokenBytes,
        ),
        (b"<r/>", Limits::default().max_depth(0), Limit::Depth),
        (b"<r><c/></r>", Limits::default().max_depth(1), Limit::Depth),
        (
            b"<r a='v'/>",
            Limits::default().max_attributes(0),
            Limit::Attributes,
        ),
        (b"<r/>", Limits::default().max_events(0), Limit::Events),
        (b"<r></r>", Limits::default().max_events(1), Limit::Events),
        (
            b"<r>&amp;</r>",
            Limits::default().max_owned_bytes(4),
            Limit::OwnedBytes,
        ),
        (
            b"<r>\r</r>",
            Limits::default().max_owned_bytes(0),
            Limit::OwnedBytes,
        ),
    ] {
        let result = Reader::with_limits(input, limits).and_then(|mut r| {
            while r.read_event()?.is_some() {}
            Ok(())
        });
        assert_eq!(
            result.unwrap_err().kind,
            ErrorKind::LimitExceeded(expected),
            "{input:?}"
        );
    }
    for (input, limits) in [
        (
            b"<r/>".as_slice(),
            Limits::default()
                .max_input_bytes(4)
                .max_token_bytes(4)
                .max_depth(1)
                .max_attributes(0)
                .max_events(1)
                .max_owned_bytes(0),
        ),
        (b"<r a='v'/>", Limits::default().max_attributes(1)),
        (b"<r>&amp;</r>", Limits::default().max_owned_bytes(5)),
        (b"<r></r>", Limits::default().max_events(2)),
        (b"<r>plain</r>", Limits::default().max_owned_bytes(0)),
    ] {
        let mut reader = Reader::with_limits(input, limits).unwrap();
        while reader.read_event().unwrap().is_some() {}
        assert!(reader.read_event().unwrap().is_none());
    }
}

#[test]
fn fatal_errors_are_sticky() {
    for input in ["<r></x>", "<r>&bad;</r>", "<r>"] {
        let mut reader = Reader::new(input.as_bytes()).unwrap();
        let error = loop {
            match reader.read_event() {
                Err(error) => break error,
                Ok(Some(_)) => {}
                Ok(None) => panic!("invalid document reached EOF: {input:?}"),
            }
        };
        let position = reader.position();
        let range = reader.event_range().expect("direct input event");
        for _ in 0..3 {
            assert_eq!(reader.read_event().unwrap_err(), error);
            assert_eq!(reader.position(), position);
            assert_eq!(reader.event_range().expect("direct input event"), range);
        }
    }
}

#[test]
fn name_range_boundaries_and_references() {
    for c in [
        'A',
        '_',
        'é',
        '\u{c0}',
        '\u{d6}',
        '\u{d8}',
        '\u{f6}',
        '\u{f8}',
        '\u{2ff}',
        '\u{370}',
        '\u{37d}',
        '\u{37f}',
        '\u{1fff}',
        '\u{200c}',
        '\u{200d}',
        '\u{2070}',
        '\u{218f}',
        '\u{2c00}',
        '\u{2fef}',
        '\u{3001}',
        '\u{d7ff}',
        '\u{f900}',
        '\u{fdcf}',
        '\u{fdf0}',
        '\u{fffd}',
        '\u{10000}',
        '\u{effff}',
    ] {
        let xml = format!("<{c} a{c}='v'></{c}>");
        assert!(read(xml.as_bytes()).is_ok(), "U+{:X}", c as u32);
    }
    for c in [
        '0', '-', '.', '\u{b7}', '\u{300}', '\u{36f}', '\u{203f}', '\u{2040}',
    ] {
        assert!(read(format!("<a{c}/>").as_bytes()).is_ok());
        assert_eq!(
            read(format!("<{c}/>").as_bytes()).unwrap_err().kind,
            ErrorKind::InvalidName
        );
    }
    for c in [
        '\u{d7}',
        '\u{f7}',
        '\u{37e}',
        '\u{200b}',
        '\u{200e}',
        '\u{206f}',
        '\u{2190}',
        '\u{2bff}',
        '\u{2ff0}',
        '\u{3000}',
        '\u{f8ff}',
        '\u{fdd0}',
        '\u{f0000}',
    ] {
        assert_eq!(
            read(format!("<{c}/>").as_bytes()).unwrap_err().kind,
            ErrorKind::InvalidName
        );
    }
    for c in [
        '\t',
        '\n',
        '\r',
        ' ',
        '<',
        '&',
        '\u{7f}',
        '\u{d7ff}',
        '\u{e000}',
        '\u{fffd}',
        '\u{10000}',
        '\u{10ffff}',
    ] {
        for reference in [format!("&#{};", c as u32), format!("&#x{:X};", c as u32)] {
            let xml = format!("<r>{reference}</r>");
            let events = read(xml.as_bytes()).unwrap();
            assert!(matches!(&events[1],Event::Text(v) if v == &c.to_string()));
        }
    }
}

#[test]
fn unchanged_values_borrow_input() {
    let events = read(b"<r a='text'>plain<![CDATA[x&y]]><!--c--><?pi d?></r>").unwrap();
    assert!(
        matches!(&events[0],Event::Start(e) if matches!(e.attributes[0].value,Cow::Borrowed("text")))
    );
    assert!(matches!(&events[1], Event::Text(Cow::Borrowed("plain"))));
    assert!(matches!(&events[2], Event::Cdata(Cow::Borrowed("x&y"))));
    assert!(matches!(&events[3], Event::Comment(Cow::Borrowed("c"))));
    assert!(matches!(
        &events[4],
        Event::ProcessingInstruction {
            data: Cow::Borrowed("d"),
            ..
        }
    ));
}

#[test]
fn long_attribute_values_preserve_reference_whitespace_across_splits() {
    let prefix = "x".repeat(127);
    for eq in ["=", " = "] {
        let input = format!("<r a{eq}'{prefix}\r\nβ\t\"' b{eq}\"{prefix}&#13;&#10;&amp;'\"/>");
        let events = read(input.as_bytes()).unwrap();
        let Event::Empty(tag) = &events[0] else {
            panic!("expected empty element")
        };
        assert_eq!(tag.attributes[0].value, format!("{prefix} β \""));
        assert_eq!(tag.attributes[1].value, format!("{prefix}\r\n&'"));
        let source = std::io::BufReader::with_capacity(1, input.as_bytes());
        let mut buffered = yaxml::BufferedReader::new(source);
        assert_eq!(buffered.read_event().unwrap().unwrap().0, events[0]);
    }
}

#[test]
fn long_replacement_attributes_do_not_fold_line_ends_twice() {
    let prefix = "x".repeat(127);
    let input = format!("<!DOCTYPE r [<!ENTITY e \"<a k='{prefix}&#13;&#10;z'/>\">]><r>&e;</r>");
    let doc = Document::parse_str_with(&input, ParseOptions::new(options::NOENT)).unwrap();
    let child = doc.root_element().first_child().unwrap();
    assert_eq!(child.attribute("k").unwrap(), format!("{prefix}  z"));
}

#[test]
fn normalized_unprefixed_attributes_stay_outside_element_namespaces() {
    let input = b"<r xmlns='urn:d' xmlns:p='urn:p'><p:a k='a&amp;b'/><b k='&#x9;' v='2'/></r>";
    let events = read(input).unwrap();
    for (event, uri, value) in [(&events[1], "urn:p", "a&b"), (&events[2], "urn:d", "\t")] {
        let Event::Empty(element) = event else {
            panic!("expected empty element")
        };
        assert_eq!(element.name.namespace(), Some(uri));
        assert_eq!(element.attributes[0].name.namespace(), None);
        assert_eq!(element.attributes[0].value, value);
    }
    for (raw, kind) in [
        ("<r k='a&amp;b' k='c'/>", ErrorKind::DuplicateAttribute),
        ("<r k='a&amp;b' k='&#x+1;'/>", ErrorKind::InvalidReference),
    ] {
        assert_eq!(read(raw.as_bytes()).unwrap_err().kind, kind);
    }
}

#[test]
fn wide_recovery_records_resolution_errors_before_the_duplicate() {
    for count in [9, 128, 129] {
        let fields: String = (0..count - 3).map(|i| format!(" a{i}=''")).collect();
        let input = format!("<r x='' x=''{fields} p:y=''/>");
        let doc = Document::parse_str_with(&input, ParseOptions::new(options::RECOVER)).unwrap();
        let errors: Vec<_> = doc.errors().iter().map(|e| e.kind).collect();
        assert_eq!(
            errors,
            [ErrorKind::Namespace, ErrorKind::DuplicateAttribute]
        );
    }
}

#[test]
fn wide_duplicate_precedes_a_later_namespace_copy_failure() {
    // Normalization, binding and interning use all 14 bytes. Resolving
    // p:c fails, but a duplicate already seen takes precedence.
    for count in [8, 9, 128, 129] {
        let fields: String = (0..count - 3).map(|i| format!(" a{i}=''")).collect();
        for (key, kind) in [
            ("a0", ErrorKind::DuplicateAttribute),
            ("b", ErrorKind::LimitExceeded(Limit::OwnedBytes)),
        ] {
            let input = format!("<r xmlns:p='u&#x72;n'{fields} {key}='' p:c=''/>");
            let options = ParseOptions::DEFAULT.limits(Limits::DEFAULT.max_owned_bytes(14));
            let error = Document::parse_str_with(&input, options).unwrap_err();
            assert_eq!(error.kind, kind, "count={count}, key={key}");
        }
    }
}

#[test]
fn tree_close_charges_only_copied_namespace_uris() {
    let options = |n| ParseOptions::DEFAULT.limits(Limits::DEFAULT.max_owned_bytes(n));
    for (literal, normalized) in [
        (
            "<p:r xmlns:p='urn'></p:r>",
            "<p:r xmlns:p='u&#x72;n'></p:r>",
        ),
        ("<r xmlns='urn'></r>", "<r xmlns='u&#x72;n'></r>"),
    ] {
        Document::parse_str_with(literal, options(0)).unwrap();
        // The raw URI costs 8, then 3 each for interning, binding and
        // the two names. Only the last copy exceeds the smaller quota.
        let error = Document::parse_str_with(normalized, options(19)).unwrap_err();
        assert_eq!(error.kind, ErrorKind::LimitExceeded(Limit::OwnedBytes));
        assert_eq!(error.offset, normalized.find("</").unwrap() + 2);
        let doc = Document::parse_str_with(normalized, options(20)).unwrap();
        assert_eq!(doc.root_element().name().unwrap().namespace(), Some("urn"));
    }
}

#[test]
fn normalized_namespace_copies_share_one_cumulative_budget() {
    let input = b"<r xmlns:p='u&#x72;n'><p:c/><p:c/></r>";
    // 8 bytes for normalization, 3 each for the interner and binding, then 3 per name.
    let mut reader = Reader::with_limits(input, Limits::default().max_owned_bytes(20)).unwrap();
    assert!(reader.read_event().unwrap().is_some());
    assert!(reader.read_event().unwrap().is_some());
    assert!(reader.read_event().unwrap().is_some());
    assert!(reader.read_event().unwrap().is_some());
    assert!(reader.read_event().unwrap().is_none());
    let mut reader = Reader::with_limits(input, Limits::default().max_owned_bytes(19)).unwrap();
    reader.read_event().unwrap();
    reader.read_event().unwrap();
    assert_eq!(
        reader.read_event().unwrap_err().kind,
        ErrorKind::LimitExceeded(Limit::OwnedBytes)
    );
}

#[test]
fn namespace_interning_preserves_aliases_and_scope() {
    for input in [
        "<r xmlns:p='urn:a' xmlns:q='urn:a' p:a='1' q:a='2'/>",
        "<r xmlns:p='urn:&#x61;' xmlns:q='urn:a' p:a='1' q:a='2'/>",
        "<r xmlns:p='urn:a' xmlns:q='urn:&#x61;' p:a='1' q:a='2'/>",
        "<r xmlns:p='urn:a'><c xmlns:p='urn:b'/><c xmlns:q='urn:a' p:a='1' q:a='2'/></r>",
    ] {
        assert_eq!(
            read(input.as_bytes()).unwrap_err().kind,
            ErrorKind::Namespace
        );
    }
    assert!(read(b"<r xmlns:p='urn:a' xmlns:q='urn:b' p:a='1' q:a='2'/>").is_ok());
    // Only p owns its URI. Interning costs another copy when p comes first.
    for (start, bytes) in [
        ("<r xmlns:p='u&#x72;n' xmlns:q='urn'>", 20),
        ("<r xmlns:q='urn' xmlns:p='u&#x72;n'>", 17),
    ] {
        let input = format!("{start}<p:a q:b=''/><q:a p:b=''/></r>");
        let parse = |n| -> Result<(), Error> {
            let mut reader =
                Reader::with_limits(input.as_bytes(), Limits::DEFAULT.max_owned_bytes(n))?;
            while reader.read_event()?.is_some() {}
            Ok(())
        };
        parse(bytes).unwrap();
        let error = parse(bytes - 1).unwrap_err();
        assert_eq!(error.kind, ErrorKind::LimitExceeded(Limit::OwnedBytes));
        assert_eq!(error.offset, input.find("<q:a").unwrap());
    }
}

#[test]
fn long_namespace_uri_with_many_qualified_attributes() {
    let uri = format!("urn:{}", "a".repeat(128 * 1024));
    let mut input = format!("<r xmlns:p='{uri}' xmlns:q='{uri}'>");
    let mut tag = String::from("<c");
    for i in 0..256 {
        let prefix = if i % 2 == 0 { 'p' } else { 'q' };
        tag.push_str(&format!(" {prefix}:a{i}=''"));
    }
    tag.push_str("/>");
    input.push_str(&tag.repeat(32));
    input.push_str("</r>");
    let mut reader =
        Reader::with_limits(input.as_bytes(), Limits::default().max_owned_bytes(0)).unwrap();
    let mut children = 0;
    while let Some(event) = reader.read_event().unwrap() {
        if let Event::Empty(element) = event {
            children += 1;
            assert_eq!(element.attributes.len(), 256);
            for attribute in element.attributes {
                assert_eq!(attribute.name.namespace(), Some(uri.as_str()));
            }
        }
    }
    assert_eq!(children, 32);
}

#[test]
fn expanded_attribute_uniqueness_and_end_tags_on_both_paths() {
    let many = |extra: &str| {
        let attributes: String = (0..12).map(|n| format!(" a{n}='v'")).collect();
        format!("<r xmlns:p='u' xmlns:q='u'{attributes}{extra}/>")
    };
    let cases: Vec<(String, Option<ErrorKind>)> = vec![
        ("<r a='1' b='2'/>".into(), None),
        (
            "<r a='1' a='2'/>".into(),
            Some(ErrorKind::DuplicateAttribute),
        ),
        (
            "<r xmlns:p='u' xmlns:q='u' p:a='1' q:a='2'/>".into(),
            Some(ErrorKind::Namespace),
        ),
        ("<r xmlns:p='u' xmlns:q='w' p:a='1' q:a='2'/>".into(), None),
        ("<r xmlns:p='u' p:a='1' a='2'/>".into(), None),
        (
            "<r a='1' a='2' z:b='3'/>".into(),
            Some(ErrorKind::DuplicateAttribute),
        ),
        (many(""), None),
        (many(" p:x='1' q:x='2'"), Some(ErrorKind::Namespace)),
        (
            many(" p:x='1' q:x='2' p:x='3'"),
            Some(ErrorKind::DuplicateAttribute),
        ),
        (many(" a3='1'"), Some(ErrorKind::DuplicateAttribute)),
        (many(" a3='1' z:b='2'"), Some(ErrorKind::DuplicateAttribute)),
        (many(" z:b='2' a3='1'"), Some(ErrorKind::DuplicateAttribute)),
        (many(" z:b='2'"), Some(ErrorKind::Namespace)),
        (many(" prefixed_1='a' prefixed_2='b'"), None),
        (
            many(" prefixed_name='a' prefixed_name='b'"),
            Some(ErrorKind::DuplicateAttribute),
        ),
        (format!("<r a='{}&amp;'/>", "x".repeat(40)), None),
        (
            format!("<r a='{}<'/>", "x".repeat(40)),
            Some(ErrorKind::Syntax),
        ),
        ("<r a='x<y'/>".into(), Some(ErrorKind::Syntax)),
        ("<r a='x&bad;'/>".into(), Some(ErrorKind::UnknownEntity)),
        ("<p:r xmlns:p='u'></p:r \t\r\n>".into(), None),
        ("<r></r >".into(), None),
        ("<r></r x>".into(), Some(ErrorKind::Syntax)),
        ("<r></rr>".into(), Some(ErrorKind::MismatchedEndTag)),
        ("<r></1>".into(), Some(ErrorKind::InvalidName)),
    ];
    // The error that stopped the reader, else the first namespace error kept.
    for (xml, expected) in cases {
        let mut reader = Reader::new(xml.as_bytes()).unwrap();
        let result = loop {
            match reader.read_event() {
                Ok(Some(_)) => {}
                Ok(None) => break reader.errors().first().map(|error| error.kind),
                Err(error) => break Some(error.kind),
            }
        };
        assert_eq!(result, expected, "{xml}");
    }
}

/// Scopes cross the prefix-index threshold in both directions: deep nesting
/// rebinding prefixes, then unwinding back to a few bindings, twice.
#[test]
fn namespace_scopes_resolve_across_index_threshold() {
    for root in [2, 20] {
        let mut xml = String::from("<r");
        for n in 0..root {
            xml.push_str(&format!(" xmlns:p{n}='urn:{n}'"));
        }
        xml.push('>');
        let mut expected = vec![None];
        for _ in 0..2 {
            for depth in 0..20 {
                xml.push_str(&format!(
                    "<p{depth}:e xmlns:p{depth}='urn:in{depth}' xmlns:q='urn:q{depth}'>"
                ));
                expected.push(Some(format!("urn:in{depth}")));
                xml.push_str("<q:x/>");
                expected.push(Some(format!("urn:q{depth}")));
            }
            for depth in (0..20).rev() {
                xml.push_str(&format!("</p{depth}:e>"));
                if depth < root {
                    xml.push_str(&format!("<p{depth}:after/>"));
                    expected.push(Some(format!("urn:{depth}")));
                }
            }
        }
        xml.push_str("<q:bad/></r>");
        for push in [false, true] {
            let mut seen = Vec::new();
            let mut record = |event: &Event<'_>| {
                if let Event::Start(element) | Event::Empty(element) = event {
                    seen.push(element.name.namespace().map(str::to_owned));
                }
            };
            // The unbound `q` is kept in no namespace.
            let errors = if push {
                let mut parser = yaxml::PushParser::new();
                let mut emit = |event: &Event<'_>, _| {
                    record(event);
                    std::ops::ControlFlow::Continue(())
                };
                parser.feed(xml.as_bytes(), &mut emit).unwrap();
                parser.finish(&mut emit).unwrap();
                parser.errors().to_vec()
            } else {
                let mut reader = Reader::new(xml.as_bytes()).unwrap();
                while let Some(event) = reader.read_event().unwrap() {
                    record(&event);
                }
                reader.errors().to_vec()
            };
            let mut expected = expected.clone();
            expected.push(None);
            assert_eq!(seen, expected, "root {root} push {push}");
            let kinds: Vec<_> = errors.iter().map(|error| error.kind).collect();
            assert_eq!(kinds, [ErrorKind::Namespace]);
        }
    }
}

#[test]
fn attribute_lists_compare_and_convert_between_owned_and_lent() {
    use yaxml::{Attribute, Attributes, Name};
    let attribute = |value: &'static str| Attribute {
        name: Name::new("a", None).unwrap(),
        value: Cow::Borrowed(value),
    };
    let storage = vec![attribute("1"), attribute("2")];
    let lent = Attributes::Borrowed(&storage);
    let owned: Attributes<'_> = storage.iter().cloned().collect();
    assert_eq!(lent, owned);
    assert_eq!(lent.len(), 2);
    assert_eq!((&lent).into_iter().count(), 2);
    assert_eq!(lent.clone().into_owned(), storage);
    let mut edited = lent.clone();
    edited.to_mut()[0].value = Cow::Borrowed("changed");
    assert!(matches!(edited, Attributes::Owned(_)));
    assert_ne!(edited, lent);
    assert_eq!(Attributes::default(), Attributes::from(Vec::new()));
    assert_eq!(
        owned.into_iter().map(|a| a.value).collect::<Vec<_>>(),
        ["1", "2"]
    );
}

/// `xmlIsXHTML`: any of the three XHTML 1.0 public or system identifiers.
#[test]
fn doctype_is_xhtml_by_either_identifier() {
    #[rustfmt::skip]
    let cases = [
        ("<!DOCTYPE html PUBLIC '-//W3C//DTD XHTML 1.0 Transitional//EN' 'other.dtd'>", true),
        ("<!DOCTYPE html PUBLIC '-//W3C//DTD XHTML 1.0 Frameset//EN' 'x'>", true),
        ("<!DOCTYPE html SYSTEM 'http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd'>", true),
        ("<!DOCTYPE html PUBLIC 'other' 'http://www.w3.org/TR/xhtml1/DTD/xhtml1-frameset.dtd'>", true),
        ("<!DOCTYPE html PUBLIC '-//W3C//DTD XHTML 1.1//EN' 'xhtml11.dtd'>", false),
        ("<!DOCTYPE html PUBLIC '-//w3c//dtd xhtml 1.0 strict//en' 'x'>", false),
        ("<!DOCTYPE html>", false),
    ];
    for (doctype, expected) in cases {
        let input = format!("{doctype}<html/>");
        let document = yaxml::Document::parse(&input).unwrap();
        assert_eq!(
            document.doctype().unwrap().is_xhtml(),
            expected,
            "{doctype}"
        );
    }
}
