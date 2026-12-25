use super::*;

impl Tokenizer {
    pub(crate) fn retained_snapshot(&self) -> (usize, usize) {
        (self.buffer.len(), self.buffer.capacity())
    }
}

#[test]
fn complete_windows_charge_the_opening_delimiter_once() {
    let tag = b"<a x='>' y=\"&amp;\"/>";
    for end in 1..=tag.len() {
        let expected = (end == tag.len()).then_some((TokenKind::Start, end, 2));
        assert_eq!(complete_token::<false>(&tag[..end], false), expected);
        assert_eq!(
            complete_token::<true>(&tag[1..end], true),
            expected.map(|(kind, n, count)| (kind, n - 1, count))
        );
    }
    let text = b"a&ref;<b/>";
    assert_eq!(complete_token::<true>(text, false), None);
    assert_eq!(
        complete_token::<false>(text, false),
        Some((TokenKind::Text, 6, 0))
    );
}

#[test]
fn suspension_retains_completed_tokens_and_replays_lookahead_once() {
    let mut tokenizer = Tokenizer::new(3, 3);
    assert_eq!(tokenizer.advance(b"abc<r/>").unwrap(), 4);
    let (kind, bytes, span) = tokenizer.current().unwrap();
    assert_eq!(kind, TokenKind::Text);
    assert_eq!(bytes, b"abc");
    assert_eq!(span.source, 0..3);
    tokenizer.release();
    assert_eq!(tokenizer.advance(&[]).unwrap(), 0);
    assert_eq!(tokenizer.source_position(), 4);
    assert_eq!(tokenizer.buffer, b"<");
    assert_eq!(
        tokenizer.advance(b"r/>").unwrap_err(),
        Error::new(ErrorKind::LimitExceeded(Limit::TokenBytes), 3)
    );
    assert_eq!(tokenizer.source_position(), 7);
}

#[test]
fn single_byte_text_matches_incremental_screening_and_limits() {
    for (raw, decoded) in [(1, 1), (2, 1), (1, 2), (2, 2)] {
        for byte in 0..=u8::MAX {
            let mut actual = Tokenizer::new(raw, decoded);
            let mut expected = Tokenizer::new(raw, decoded);
            for input in [*b"a", [byte]] {
                let step = actual.advance(&input);
                let reference = expected.advance_inner::<false>(&input).map(|(n, _)| n);
                assert_eq!(step, reference, "byte {byte}, limits {raw}/{decoded}");
                assert_eq!(actual.buffer, expected.buffer);
                assert_eq!(actual.screened(), expected.screened());
                assert_eq!(actual.source_position(), expected.source_position());
                assert_eq!(actual.lookahead, expected.lookahead);
                assert_eq!(actual.ready, expected.ready);
            }
        }
    }
}

#[test]
fn tokens_and_spans_are_chunk_invariant() {
    let input = b"<?pi x?><r a='>'>text<!--c--><![CDATA[x]]><c/></r>";
    let expected = [
        (TokenKind::Instruction, &b"<?pi x?>"[..]),
        (TokenKind::Start, &b"<r a='>'>"[..]),
        (TokenKind::Text, &b"text"[..]),
        (TokenKind::Comment, &b"<!--c-->"[..]),
        (TokenKind::Cdata, &b"<![CDATA[x]]>"[..]),
        (TokenKind::Start, &b"<c/>"[..]),
        (TokenKind::End, &b"</r>"[..]),
    ];
    for size in 1..=input.len() {
        let mut tokenizer = Tokenizer::new(1024, 1024);
        let mut found = Vec::new();
        let mut emit = |kind, raw: &[u8], span: TokenSpan| {
            assert_eq!(&input[span.source], raw);
            found.push((kind, raw.to_vec()));
            Ok(())
        };
        for chunk in input.chunks(size) {
            tokenizer.feed(chunk, &mut emit).unwrap();
        }
        tokenizer.finish(emit).unwrap();
        assert_eq!(
            found
                .iter()
                .map(|(k, v)| (*k, v.as_slice()))
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(tokenizer.source_position(), input.len());
    }
}

#[test]
fn partial_delimiters_report_eof() {
    for input in [b"<".as_slice(), b"<?", b"<!--", b"<![CDATA[", b"<r a='"] {
        let mut tokenizer = Tokenizer::new(1024, 1024);
        tokenizer.feed(input, |_, _, _| Ok(())).unwrap();
        assert_eq!(
            tokenizer.finish(|_, _, _| Ok(())).unwrap_err().kind,
            ErrorKind::UnexpectedEof
        );
    }
}

#[test]
fn utf16_token_spans_and_both_token_ceilings_exclude_lookahead() {
    for little_endian in [false, true] {
        let encoding = SourceEncoding::Utf16 {
            little_endian,
            bom: true,
        };
        let mut tokenizer = Tokenizer::new(6, 6);
        tokenizer.configure(encoding, 2);
        let mut found = Vec::new();
        for scalar in ["é", "🙂", "<"] {
            tokenizer
                .feed(scalar.as_bytes(), |kind, bytes, span| {
                    found.push((kind, bytes.to_vec(), span.decoded, span.source));
                    Ok(())
                })
                .unwrap();
        }
        assert_eq!(
            found,
            [(TokenKind::Text, "é🙂".as_bytes().to_vec(), 0..6, 2..8)]
        );
        assert_eq!(tokenizer.source_position(), 10);
        assert_eq!(
            tokenizer.finish(|_, _, _| Ok(())).unwrap_err(),
            Error::new(ErrorKind::UnexpectedEof, 8)
        );
        for (raw, decoded, expected) in
            [(5, 6, Limit::TokenBytes), (6, 5, Limit::DecodedTokenBytes)]
        {
            let mut tokenizer = Tokenizer::new(raw, decoded);
            tokenizer.configure(encoding, 2);
            tokenizer.feed("é".as_bytes(), |_, _, _| Ok(())).unwrap();
            let error = tokenizer
                .feed("🙂".as_bytes(), |_, _, _| {
                    panic!("unfinished text must not be emitted")
                })
                .unwrap_err();
            assert_eq!(error, Error::new(ErrorKind::LimitExceeded(expected), 2));
            assert!(tokenizer.buffer.len() <= decoded);
            assert!(tokenizer.buffer.capacity() <= decoded);
        }
    }
}

#[test]
fn token_limit_and_capacity_do_not_depend_on_feed_size() {
    for limit in [0, 1, 3, 4, 63, 64, 65, 1024] {
        let mut tokenizer = Tokenizer::new(limit, limit);
        let input = vec![b'x'; limit];
        for byte in &input {
            tokenizer
                .feed(std::slice::from_ref(byte), |_, _, _| Ok(()))
                .unwrap();
        }
        assert_eq!(tokenizer.buffer.len(), limit);
        assert!(tokenizer.buffer.capacity() <= limit);
        assert_eq!(
            tokenizer.feed(b"x", |_, _, _| Ok(())).unwrap_err().kind,
            ErrorKind::LimitExceeded(Limit::TokenBytes)
        );
    }
}

#[test]
fn scratch_capacity_obeys_small_source_and_decoded_quotas() {
    for (raw, decoded) in [(1, 1024), (3, 1024), (1024, 1), (1024, 3)] {
        let mut tokenizer = Tokenizer::new(raw, decoded);
        tokenizer.feed(b"x", |_, _, _| Ok(())).unwrap();
        assert!(tokenizer.buffer.capacity() <= raw.min(decoded));
    }
    for raw in [2, 3, 4, 5, 8] {
        let mut tokenizer = Tokenizer::new(raw, 1024);
        tokenizer.configure(
            SourceEncoding::Utf16 {
                little_endian: true,
                bom: true,
            },
            2,
        );
        tokenizer.feed("中".as_bytes(), |_, _, _| Ok(())).unwrap();
        assert!(tokenizer.buffer.capacity() <= (raw / 2) * 3);
    }
}

#[test]
fn callback_errors_stop_at_the_triggering_token() {
    let mut tokenizer = Tokenizer::new(1024, 1024);
    let expected = Error::new(ErrorKind::Syntax, 0);
    let mut calls = 0;
    assert_eq!(
        tokenizer.feed(b"<a/><b/>", |_, _, _| {
            calls += 1;
            Err(expected)
        }),
        Err(expected)
    );
    assert_eq!(calls, 1);
    assert_eq!(tokenizer.source_position(), 4);
}

#[test]
fn long_runs_and_delimiter_prefixes_match_scalar_chunks() {
    let body = "x> y<&".repeat(10_000);
    let parts = [
        (TokenKind::Start, format!("<r a='{body}'>")),
        (TokenKind::Text, "plain ".repeat(10_000)),
        (TokenKind::Comment, format!("<!--{body}--->")),
        (TokenKind::Cdata, format!("<![CDATA[{body}]]]>")),
        (TokenKind::Instruction, format!("<?pi {body}??>")),
        (TokenKind::End, "</r>".to_owned()),
    ];
    let input = parts
        .iter()
        .map(|(_, text)| text.as_str())
        .collect::<String>();
    for size in [1, 7, 8192, input.len()] {
        let mut tokenizer = Tokenizer::new(128 * 1024, 128 * 1024);
        let mut found = Vec::new();
        let mut emit = |kind, raw: &[u8], span: TokenSpan| {
            assert_eq!(raw, &input.as_bytes()[span.source]);
            found.push((kind, raw.to_vec()));
            Ok(())
        };
        for chunk in input.as_bytes().chunks(size) {
            tokenizer.feed(chunk, &mut emit).unwrap();
        }
        tokenizer.finish(emit).unwrap();
        assert_eq!(
            found
                .iter()
                .map(|(kind, bytes)| (*kind, bytes.as_slice()))
                .collect::<Vec<_>>(),
            parts
                .iter()
                .map(|(kind, text)| (*kind, text.as_bytes()))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn oversized_bulk_runs_fail_at_the_first_offending_byte() {
    for first in [b"".as_slice(), b"x", b"xx", b"xxx"] {
        let mut tokenizer = Tokenizer::new(3, 3);
        tokenizer.feed(first, |_, _, _| Ok(())).unwrap();
        let error = tokenizer.feed(b"xxxxxxxx", |_, _, _| Ok(())).unwrap_err();
        assert_eq!(
            error,
            Error::new(ErrorKind::LimitExceeded(Limit::TokenBytes), 0)
        );
        assert_eq!(tokenizer.source_position(), 4);
        assert!(tokenizer.buffer.capacity() <= 3);
    }
}

#[test]
fn short_delimiter_search_finds_the_first_occurrence() {
    for (haystack, needle, expected) in [
        (b"a-->b-->".as_slice(), b"-->".as_slice(), Some(1)),
        (b"--->", b"-->", Some(1)),
        (b"]]]>", b"]]>", Some(1)),
        (b"x?>", b"?>", Some(1)),
        (b"--", b"-->", None),
        (b"", b"]]>", None),
        (b"]]", b"]]>", None),
    ] {
        assert_eq!(find(haystack, needle), expected, "{haystack:?}");
    }
}

#[test]
fn delimiter_prefixes_do_not_cross_false_closes() {
    for (body, marker) in [
        (b">->>--->tail".as_slice(), b'-'),
        (b"]>x>]]]>tail", b']'),
        (b">>>??>tail", b'?'),
    ] {
        let end = body.len() - 4;
        for split in 0..end {
            let run = delimited_end(&body[..split], marker, 0).unwrap_err();
            assert_eq!(delimited_end(&body[split..], marker, run), Ok(end - split));
        }
    }
}

#[test]
fn delimited_ends_continue_carried_marker_runs() {
    for (input, marker, run, expected) in [
        // Complete within the input.
        (b"a-->".as_slice(), b'-', 0, Ok(4)),
        (b"a->b-->".as_slice(), b'-', 0, Ok(7)),
        (b"x?>".as_slice(), b'?', 0, Ok(3)),
        // Completed by markers carried from earlier chunks.
        (b">".as_slice(), b'-', 2, Ok(1)),
        (b"->".as_slice(), b'-', 1, Ok(2)),
        (b">".as_slice(), b'?', 1, Ok(1)),
        (b"]>".as_slice(), b']', 1, Ok(2)),
        // A carried run does not cross an intervening `>`.
        (b">>".as_slice(), b'-', 1, Err(0)),
        (b"a>-".as_slice(), b'-', 2, Err(1)),
        // Incomplete: the trailing marker run, capped at the requirement.
        (b"".as_slice(), b'-', 1, Err(1)),
        (b"a".as_slice(), b'-', 2, Err(0)),
        (b"-".as_slice(), b'-', 1, Err(2)),
        (b"---".as_slice(), b'-', 0, Err(2)),
        (b"??".as_slice(), b'?', 0, Err(1)),
    ] {
        assert_eq!(
            delimited_end(input, marker, run),
            expected,
            "{input:?} {marker} {run}"
        );
    }
}

#[test]
fn bounded_markup_distinguishes_a_cut_from_exhausted_input() {
    for (raw, kind, fields) in [
        ("<a b='>' c=\"é\"/>", TokenKind::Start, 2),
        ("</a>", TokenKind::End, 0),
        ("<?p >?>", TokenKind::Instruction, 0),
        ("<!-- > -->", TokenKind::Comment, 0),
        ("<![CDATA[ > ]]>", TokenKind::Cdata, 0),
    ] {
        let bytes = raw.as_bytes();
        assert_eq!(markup_kind(&bytes[1..]).0, kind);
        for cut in 0..=bytes.len() {
            for (source, decoded, which) in [
                (cut, cut, Limit::TokenBytes),
                (cut, usize::MAX, Limit::TokenBytes),
                (usize::MAX, cut, Limit::DecodedTokenBytes),
            ] {
                let limit = TokenLimit::new(source, decoded);
                if cut == bytes.len() {
                    assert_eq!(limit.markup(kind, bytes, 7), Ok((7 + cut, fields)));
                } else {
                    assert_eq!(
                        limit.markup(kind, bytes, 7),
                        Err(Error::new(ErrorKind::LimitExceeded(which), 7))
                    );
                    assert_eq!(
                        limit.markup(kind, &bytes[..cut], 7),
                        Err(Error::new(ErrorKind::UnexpectedEof, 7))
                    );
                }
            }
        }
    }
}

#[test]
fn declarations_stop_at_the_first_mismatch_or_truncation() {
    for (family, kind) in [
        ("<!--", TokenKind::Comment),
        ("<![CDATA[", TokenKind::Cdata),
        ("<!DOCTYPE", TokenKind::Dtd),
    ] {
        let bytes = family.as_bytes();
        assert_eq!(markup_kind(&bytes[1..]), (kind, bytes.len()));
        for cut in 2..bytes.len() {
            let prefix = &bytes[1..cut];
            assert_eq!(markup_kind(prefix), (TokenKind::InvalidMarkup, cut));
            let invalid = [prefix, b"@tail"].concat();
            assert_eq!(markup_kind(&invalid), (TokenKind::InvalidMarkup, cut + 1));
        }
    }
}

#[test]
fn dtd_runs_and_individual_bytes_charge_the_same_prefix() {
    use crate::dtd_scan::{DtdScanner, ScanKind, ScanMode};
    let input = b"<!--a long body with a - dash-->";
    for n in 0..=input.len() {
        for (bytes, work, which) in [
            (n, n, Limit::EntityExpansion),
            (input.len(), n, Limit::EntityExpansion),
            (n, input.len(), Limit::TokenBytes),
        ] {
            for size in [1, 5, input.len()] {
                let mut scanner = DtdScanner::new(ScanMode::SubsetFragment, bytes, work);
                let result = input
                    .chunks(size)
                    .try_for_each(|chunk| scanner.advance(chunk).map(drop));
                assert_eq!(scanner.position(), n);
                assert_eq!(scanner.pending(), (&input[..n], 0..n));
                if n == input.len() {
                    result.unwrap();
                    assert_eq!(scanner.current().unwrap().0, ScanKind::Comment);
                } else {
                    assert_eq!(result, Err(Error::new(ErrorKind::LimitExceeded(which), n)));
                    assert!(scanner.current().is_none());
                }
            }
        }
    }
}

#[test]
fn quote_counts_follow_one_token_across_chunks_and_lookahead() {
    let tag = br#"<r a='">' b="'>" c='' d="last" broken/>"#;
    for split in 1..tag.len() {
        let mut tokenizer = Tokenizer::new(4096, 4096);
        assert_eq!(tokenizer.advance(b"text<").unwrap(), 5);
        tokenizer.release();
        // The '<' belongs to the next token, even when it arrives with text.
        if split > 1 {
            assert_eq!(tokenizer.advance(&tag[1..split]).unwrap(), split - 1);
            assert!(tokenizer.current().is_none());
        }
        assert_eq!(tokenizer.advance(&tag[split..]).unwrap(), tag.len() - split);
        assert_eq!(tokenizer.current().unwrap().1, tag);
        assert_eq!(tokenizer.quoted_values(), 4, "split {split}");
        tokenizer.release();
        tokenizer.advance(b"<x/>").unwrap();
        assert_eq!(tokenizer.quoted_values(), 0);
    }
}

#[test]
fn quote_counts_saturate_and_ignore_unclosed_values() {
    let wide = format!("<r{}/>", " a='x'".repeat(256));
    for size in [1, wide.len()] {
        let mut tokenizer = Tokenizer::new(4096, 4096);
        for chunk in wide.as_bytes().chunks(size) {
            assert_eq!(tokenizer.advance(chunk).unwrap(), chunk.len());
        }
        assert_eq!(tokenizer.quoted_values(), u8::MAX);
        let mut tokenizer = tokenizer.recycled(4096, 4096);
        tokenizer.advance(b"<r a='v' b='unfinished>").unwrap();
        assert!(tokenizer.finish_cut_start());
        assert_eq!(tokenizer.quoted_values(), 1);
    }
}

#[test]
fn wide_tags_count_only_complete_values_before_the_first_unquoted_close() {
    fn scalar(bytes: &[u8]) -> Option<(usize, usize)> {
        let mut values = 0;
        let mut quote = None;
        for (i, &b) in bytes.iter().enumerate() {
            match quote {
                Some(q) if q == b => {
                    values += 1;
                    quote = None;
                }
                None if b == b'>' => return Some((i + 1, values)),
                None if matches!(b, b'\'' | b'"') => quote = Some(b),
                _ => {}
            }
        }
        None
    }
    for pad in 0..=33 {
        let mut input = b" a='v'".repeat(8);
        input.push(b'"');
        input.extend(std::iter::repeat_n(b'v', pad));
        let start = input.len();
        input.extend(br#"'" a='b"c' z="d'e" k='inside > literal'/>trailing>"#);
        let inner = input.iter().position(|&b| b == b'>').unwrap();
        for b in *b">v" {
            input[inner] = b;
            for end in start..=input.len() {
                let window = &input[..end];
                assert_eq!(tag_close_counting(window), scalar(window), "{window:?}");
            }
        }
    }
    for quote in *b"'\"" {
        for pad in 0..=33 {
            let mut input = b" a='v'".repeat(8);
            let start = input.len();
            input.push(quote);
            input.extend(std::iter::repeat_n(b'v', pad));
            let at = input.len();
            input.extend([quote, b' ', quote, quote, b'/', b'>', b'\'', b'>']);
            for byte in 0..=255 {
                input[at] = byte;
                for end in start..=input.len() {
                    let window = &input[..end];
                    assert_eq!(tag_close_counting(window), scalar(window), "{window:?}");
                }
            }
        }
    }
}
