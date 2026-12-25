//! Tokens read past a DOCTYPE without the DTD's bookkeeping (`plain_token`)
//! are what the full path reads: the same events, origins, errors and
//! recovered errors, at every ceiling around each document's threshold, on
//! every frontend.

use super::*;
use crate::options::{NOBLANKS, NOENT, RECOVER};
use crate::{BufferedReader, Document, Limits, OwnedDocument, ParseOptions, PushParser, Reader};
use std::ops::ControlFlow;

fn options(flags: u32, limits: Limits) -> ParseOptions {
    ParseOptions::new(flags).with_limits(limits)
}

fn read(input: &[u8], options: ParseOptions) -> String {
    let mut out = String::new();
    let mut reader = match Reader::with_options(input, options) {
        Ok(reader) => reader,
        Err(error) => return format!("{error:?}"),
    };
    loop {
        match reader.read_event() {
            Ok(Some(event)) => out += &format!("{event:?} {:?}\n", reader.event_origin()),
            end => return format!("{out}{end:?} {:?}", reader.errors()),
        }
    }
}

fn push(input: &[u8], chunk: usize, options: ParseOptions) -> String {
    push_after(&[], input, chunk, options)
}

fn push_after(prefix: &[u8], input: &[u8], chunk: usize, options: ParseOptions) -> String {
    let mut out = String::new();
    let mut parser = match PushParser::with_options(options) {
        Ok(parser) => parser,
        Err(error) => return format!("{error:?}"),
    };
    let mut result = Ok(());
    for chunk in prefix
        .chunks(prefix.len().max(1))
        .chain(input.chunks(chunk))
    {
        result = result.and_then(|()| {
            let each = |event: &Event<'_>, origin: SourceOrigin| {
                out += &format!("{event:?} {origin:?}\n");
                ControlFlow::<()>::Continue(())
            };
            parser
                .feed(chunk, each)
                .map(drop)
                .map_err(|error| format!("{error:?}"))
        });
    }
    let end = result.and_then(|()| {
        let each = |event: &Event<'_>, origin: SourceOrigin| {
            out += &format!("{event:?} {origin:?}\n");
            ControlFlow::<()>::Continue(())
        };
        parser
            .finish(each)
            .map(drop)
            .map_err(|error| format!("{error:?}"))
    });
    format!("{out}{end:?} {:?}", parser.errors())
}

fn buffered(input: &[u8], options: ParseOptions) -> String {
    let mut out = String::new();
    let mut reader = match BufferedReader::with_options(input, options) {
        Ok(reader) => reader,
        Err(error) => return format!("{error:?}"),
    };
    loop {
        match reader.read_event() {
            Ok(Some(event)) => out += &format!("{event:?}\n"),
            Ok(None) => return out,
            Err(error) => return format!("{out}{error:?}"),
        }
    }
}

/// Every frontend's outcome, reading plain tokens apart or not.
fn parse(input: &[u8], flags: u32, limits: Limits, plain: bool) -> Vec<String> {
    PLAIN.set(plain);
    let options = || options(flags, limits);
    let save = crate::save::Options::DEFAULT;
    // `Reader` leaves NOBLANKS to the trees.
    let slice = match flags & NOBLANKS {
        0 => read(input, options()),
        _ => String::new(),
    };
    let dom = Document::parse_with(input, options())
        .map(|tree| (crate::save::to_vec(&tree, &save), tree.errors().to_vec()));
    let owned = OwnedDocument::parse_with(input, options())
        .map(|tree| (crate::save::to_vec(&tree, &save), tree.errors().to_vec()));
    let mut outcomes = vec![slice, format!("{dom:?}"), format!("{owned:?}")];
    outcomes.push(buffered(input, options()));
    outcomes.extend([1, 7, 4096].map(|chunk| push(input, chunk, options())));
    PLAIN.set(true);
    outcomes
}

const DOCUMENTS: [(&str, &str); 18] = [
    (
        "nothing declared",
        "<!DOCTYPE r><r a='1' b=\"2\">x<s/>y<t c='>'>z</t ></r>\n",
    ),
    (
        "other tokens",
        "<!DOCTYPE r><r>a<!--c-->b<?p d?><![CDATA[e]]>f</r><!--g--> <?h?>",
    ),
    (
        "character references",
        "<!DOCTYPE r><r a='&lt;&#65;' b='c\td'>&amp;x&#66;<s a='&quot;'/>y&amp;z<t/>y&#66;</r>",
    ),
    (
        "entities",
        "<!DOCTYPE r [<!ENTITY e 'v<i>w</i>'><!ENTITY f 'g'>]><r a='&f;'>a&e;b&e;<s>c&e;</s></r>",
    ),
    (
        "empty and external entities",
        "<!DOCTYPE r [<!ENTITY e ''><!ENTITY ext SYSTEM 'x'>]><r>é&e; &ext;z</r>",
    ),
    ("undeclared entity", "<!DOCTYPE r><r>x&missing;y</r>"),
    ("invalid reference", "<!DOCTYPE r><r>x&bad!;</r>"),
    (
        "nested markup with inherited namespaces",
        "<!DOCTYPE r [<!ENTITY a '<p:i>t</p:i>'><!ENTITY b '&a;<!--x-->&a;'>]><r xmlns:p='urn:p'>&b;<s/>&b;</r>",
    ),
    (
        "defaults",
        "<!DOCTYPE r [<!ATTLIST s d CDATA 'e' f NMTOKEN #IMPLIED>]><r>a<s/><s f=' g '>b</s><t f=' g '/></r>",
    ),
    (
        "namespaces",
        "<!DOCTYPE r><r xmlns='urn:a' xmlns:p='urn:b'><p:s p:c='1' c='2'>t</p:s><s xmlns=''/></r>",
    ),
    (
        "namespace errors",
        "<!DOCTYPE r><r><q:s q:c='1' a:b:c='2'/><s xml:space='odd' xml:id='1x'/></r>",
    ),
    (
        "unread subset",
        "<!DOCTYPE r SYSTEM 'x'><r a='&u;'>a&u;b<s/>c</r>",
    ),
    (
        "blanks",
        "<!DOCTYPE r [<!ELEMENT r (s*)><!ELEMENT s ANY>]>\n<r>\n <s> </s>\n <s>a</s>\n</r>\n",
    ),
    (
        "non-ASCII",
        "<!DOCTYPE \u{e9}><\u{e9} \u{fc}='\u{4e2d}'>\u{4e2d}\u{6587}<\u{fc}/>\u{1f600}</\u{e9}>",
    ),
    (
        "stray ampersand in a tag",
        "<!DOCTYPE r><r a='x\ty' &>b</r>",
    ),
    (
        "malformed tags",
        "<!DOCTYPE r><r><s a=b/><t a='1' a='2'/><u <v/></w></r>",
    ),
    ("unclosed", "<!DOCTYPE r><r>a<s b='1'>c</s>d<s e='"),
    ("text outside", "<!DOCTYPE r><r>a]]>b</r>c<s/>"),
];

#[test]
fn plain_tokens_match_the_full_path_at_every_ceiling() {
    type Ceiling = (&'static str, fn(usize) -> Limits);
    let ceilings: [Ceiling; 9] = [
        ("max_events", |v| Limits::DEFAULT.max_events(v)),
        ("max_depth", |v| Limits::DEFAULT.max_depth(v)),
        ("max_token_bytes", |v| Limits::DEFAULT.max_token_bytes(v)),
        ("max_attributes", |v| Limits::DEFAULT.max_attributes(v)),
        ("max_owned_bytes", |v| Limits::DEFAULT.max_owned_bytes(v)),
        ("max_input_bytes", |v| Limits::DEFAULT.max_input_bytes(v)),
        ("max_entity_references", |v| {
            Limits::DEFAULT.max_entity_references(v)
        }),
        ("max_entity_expansion_bytes", |v| {
            Limits::DEFAULT.max_entity_expansion_bytes(v)
        }),
        ("max_entity_amplification", |v| {
            (Limits::DEFAULT.max_entity_expansion_bytes(16)).max_entity_amplification(v)
        }),
    ];
    for (name, document) in DOCUMENTS {
        let input = document.as_bytes();
        for flags in [0, NOENT, NOBLANKS, RECOVER, RECOVER | NOENT | NOBLANKS] {
            let run = |limits, plain| parse(input, flags, limits, plain);
            let full = run(Limits::DEFAULT, false);
            assert_eq!(run(Limits::DEFAULT, true), full, "{name} {flags:x}");
            for (ceiling, set) in ceilings {
                // Up to the first ceiling that changes nothing, and past it.
                let mut settled = 0;
                for value in 0..4096 {
                    let expected = run(set(value), false);
                    let actual = run(set(value), true);
                    assert_eq!(actual, expected, "{name} {flags:x} {ceiling}={value}");
                    settled += usize::from(expected == full);
                    if settled == 3 {
                        break;
                    }
                }
            }
        }
    }
}

#[test]
fn nested_entity_callbacks_match_incremental_delivery_at_each_chunk_size() {
    let input = b"<!DOCTYPE r [<!ENTITY a '<p:i>t</p:i>'><!ENTITY b '&a;<!--x-->&a;'>]><r xmlns:p='urn:p'><x/>&b; &a;<?go?>&b;</r>";
    for flags in [0, NOENT, NOENT | NOBLANKS] {
        for limits in [
            Limits::DEFAULT,
            Limits::DEFAULT.max_events(7),
            Limits::DEFAULT.max_entity_references(3),
            Limits::DEFAULT.max_entity_expansion_bytes(12),
        ] {
            let run = |chunk| push(input, chunk, options(flags, limits));
            let expected = run(1);
            for chunk in 2..=input.len() {
                assert_eq!(run(chunk), expected, "{chunk} {flags} {limits:?}");
            }
        }
    }
}

#[test]
fn stray_ampersand_does_not_change_which_attribute_error_is_reported() {
    let input = b"<!DOCTYPE r><r a='x\ty' &>b</r>";
    let at = input.iter().position(|&byte| byte == b'&').unwrap();
    let options = options(0, Limits::DEFAULT.max_owned_bytes(64));
    let error = OwnedDocument::parse_with(input, options).unwrap_err();
    assert_eq!(error, Error::new(crate::ErrorKind::InvalidName, at));
}

#[test]
fn repeated_dtd_names_keep_distinct_entities_and_attribute_defaults() {
    use std::fmt::Write;
    // Same length, first, middle and last bytes, with variations at
    // and beyond the inline key limit. Eviction must never alias a name.
    let names = [
        "e0cache",
        "e1cache",
        "e2cache",
        "eé.cache",
        "eπ.cache",
        "e0abcdefghijklm",
        "e1abcdefghijklm",
        "e0abcdefghijklmn",
        "e1abcdefghijklmn",
    ];
    let mut input = String::from("<!DOCTYPE r [");
    for (i, name) in names.iter().enumerate() {
        write!(
            input,
            "<!ENTITY {name} 'value{i}'><!ATTLIST {name} a CDATA 'key{i}'>"
        )
        .unwrap();
    }
    input.push_str("]><r>");
    for name in names.iter().cycle().take(names.len() * 4) {
        write!(input, "<{name}>&{name};</{name}>").unwrap();
    }
    input.push_str("</r>");
    let flags = NOENT | crate::options::DTDATTR;
    let document = Document::parse_with(input.as_bytes(), ParseOptions::new(flags)).unwrap();
    let nodes = document.root_element().children();
    assert_eq!(document.root_element().children().count(), 4 * names.len());
    for (n, node) in nodes.enumerate() {
        let i = n % names.len();
        assert_eq!(node.attribute("a").unwrap(), format!("key{i}"));
        assert_eq!(node.content().unwrap(), format!("value{i}"));
    }
    let run = |chunk| push(input.as_bytes(), chunk, ParseOptions::new(flags));
    assert_eq!(run(input.len()), run(1));
}

#[test]
fn tokenized_literals_fold_whitespace_before_emitting_character_references() {
    let input = b"<!DOCTYPE r [<!ATTLIST i t NMTOKENS #IMPLIED c CDATA #IMPLIED>]><r><i t=' a\t b  c ' c=' a\n  b '/><i t=' a&#9;b ' c='&#10;'/><i t=' a\r\n b  c ' c=' a\r\n  b '/></r>";
    let document = Document::parse_with(input, ParseOptions::new(NOENT)).unwrap();
    let values = document
        .root_element()
        .children()
        .map(|node| (node.attribute("t").unwrap(), node.attribute("c").unwrap()))
        .collect::<Vec<_>>();
    assert_eq!(
        values,
        [("a b c", " a   b "), ("a\tb", "\n"), ("a b c", " a   b ")]
    );
    // Feed the DTD identically. Its incremental storage charges can
    // fail at different offsets before the first attribute is reached.
    let (prefix, body) = input.split_at(input.iter().position(|&b| b == b']').unwrap() + 2);
    let run = |chunk, limits| push_after(prefix, body, chunk, options(NOENT, limits));
    for n in 0..=512 {
        let limits = Limits::DEFAULT.max_owned_bytes(n);
        assert_eq!(run(1, limits), run(input.len(), limits), "{n}");
    }
}

#[test]
fn long_physical_text_stops_before_references_and_budget_failures() {
    let prefix = "<!DOCTYPE r [<!ENTITY e '<p:i a=\"x\"/> '>]><r xmlns:p='urn:p'>";
    for suffix in ["&e;tail", "&#10;&amp;\r\n", "]]>", "] ]q"] {
        let input = format!("{prefix}{}{suffix}</r>", "é".repeat(160));
        for flags in [0, NOENT] {
            for limit in [319, 320, 321, input.len()] {
                let limits = Limits::DEFAULT.max_token_bytes(limit);
                assert_eq!(
                    parse(input.as_bytes(), flags, limits, true),
                    parse(input.as_bytes(), flags, limits, false),
                    "{suffix:?} {flags} {limit}"
                );
            }
        }
    }
}
