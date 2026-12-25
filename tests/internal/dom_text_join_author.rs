use super::*;
use crate::parser::ParserState;
use crate::{Limit, Limits};

fn empty_document() -> Document<'static> {
    let mut document = Document {
        nodes: Vec::new(),
        origins: Vec::new(),
        attributes: Vec::new(),
        root_element: NodeId::new(0),
        declaration: None,
        ids: Vec::new(),
        kept: Vec::new(),
        dtd: None,
        validity: Vec::new(),
        errors: Vec::new(),
        url: None,
        flags: 0,
    };
    document
        .append(
            NodeId::new(0),
            NodeKind::Document,
            SourceOrigin::input(0..32),
        )
        .unwrap();
    document
}

/// The first and last child of `parent`, were it to end now.
fn links(document: &mut Document<'_>, parent: usize) -> (Option<NodeId>, Option<NodeId>) {
    document.end_subtree(NodeId::new(parent));
    let node = document.node(NodeId::new(parent)).unwrap();
    let id = |node: Option<Node<'_, '_>>| node.map(|node| node.id());
    (id(node.first_child()), id(node.last_child()))
}

fn state(max_owned_bytes: usize) -> ParserState<'static> {
    ParserState::new(
        Limits {
            max_owned_bytes,
            ..Limits::default()
        },
        0,
    )
}

#[test]
fn parsed_text_merges_without_a_second_node_or_link_change() {
    let mut document = empty_document();
    let mut state = state(2);
    let first = document
        .append_text(
            NodeId::new(0),
            Cow::Borrowed("a"),
            SourceOrigin::input(3..4),
            state.owned_budget(),
        )
        .unwrap()
        .unwrap();
    let merged = document
        .append_text(
            NodeId::new(0),
            Cow::Borrowed("b"),
            SourceOrigin::input(4..5),
            state.owned_budget(),
        )
        .unwrap()
        .unwrap();

    assert_eq!(first, merged);
    assert_eq!(document.nodes.len(), 2);
    assert_eq!(links(&mut document, 0), (Some(first), Some(first)));
    assert!(document.node(first).unwrap().next_sibling().is_none());
    assert_eq!(document.origin(first).input_range(), Some(3..5));
    let NodeKind::Text(value) = &document.nodes[first.index()].kind else {
        panic!("text node changed kind")
    };
    assert_eq!(value, "ab");
}

#[test]
fn failed_borrowed_promotion_preserves_value_origin_and_topology() {
    let mut document = empty_document();
    let mut state = state(1);
    let first = document
        .append_text(
            NodeId::new(0),
            Cow::Borrowed("a"),
            SourceOrigin::input(8..9),
            state.owned_budget(),
        )
        .unwrap()
        .unwrap();
    let before = document.nodes.len();
    let error = document
        .append_text(
            NodeId::new(0),
            Cow::Borrowed("b"),
            SourceOrigin::input(12..13),
            state.owned_budget(),
        )
        .unwrap_err();

    assert_eq!(
        error,
        Error::new(ErrorKind::LimitExceeded(Limit::OwnedBytes), 12)
    );
    assert_eq!(document.nodes.len(), before);
    assert_eq!(links(&mut document, 0), (Some(first), Some(first)));
    assert_eq!(document.origin(first).input_range(), Some(8..9));
    let NodeKind::Text(value) = &document.nodes[first.index()].kind else {
        panic!("text node changed kind")
    };
    assert_eq!(value, "a");
}

#[test]
fn owned_text_uses_spare_capacity_without_spending_budget_or_moving() {
    let mut initial = String::with_capacity(8);
    initial.push('a');
    let initial_pointer = initial.as_ptr();
    let mut document = empty_document();
    let mut state = state(0);
    let text = document
        .append_text(
            NodeId::new(0),
            Cow::Owned(initial),
            SourceOrigin::input(2..3),
            state.owned_budget(),
        )
        .unwrap()
        .unwrap();
    document
        .append_text(
            NodeId::new(0),
            Cow::Borrowed("b"),
            SourceOrigin::input(3..4),
            state.owned_budget(),
        )
        .unwrap();

    let NodeKind::Text(Cow::Owned(value)) = &document.nodes[text.index()].kind else {
        panic!("text must retain owned storage")
    };
    assert_eq!(value, "ab");
    assert_eq!(value.as_ptr(), initial_pointer);
    assert_eq!(state.owned_budget().remaining_owned(), 0);
    assert_eq!(document.origin(text).input_range(), Some(2..4));
}

#[test]
fn failed_owned_text_growth_preserves_value_origin_and_topology() {
    let mut initial = String::with_capacity(1);
    initial.push('a');
    let capacity = initial.capacity();
    let mut document = empty_document();
    let mut state = state(capacity);
    let text = document
        .append_text(
            NodeId::new(0),
            Cow::Owned(initial),
            SourceOrigin::input(5..6),
            state.owned_budget(),
        )
        .unwrap()
        .unwrap();
    let before_nodes = document.nodes.len();
    let before_links = links(&mut document, 0);
    let incoming = "b".repeat(capacity);
    let error = document
        .append_text(
            NodeId::new(0),
            Cow::Borrowed(&incoming),
            SourceOrigin::input(20..20 + incoming.len()),
            state.owned_budget(),
        )
        .unwrap_err();

    assert_eq!(
        error,
        Error::new(ErrorKind::LimitExceeded(Limit::OwnedBytes), 20)
    );
    assert_eq!(state.owned_budget().remaining_owned(), capacity);
    assert_eq!(document.nodes.len(), before_nodes);
    assert_eq!(links(&mut document, 0), before_links);
    assert_eq!(document.origin(text).input_range(), Some(5..6));
    let NodeKind::Text(Cow::Owned(value)) = &document.nodes[text.index()].kind else {
        panic!("text must retain owned storage")
    };
    assert_eq!(value, "a");
}

#[test]
fn many_small_text_fragments_have_linear_requested_capacity() {
    const FRAGMENTS: usize = 96;
    const LIMIT: usize = 1024;
    let mut document = empty_document();
    let mut state = state(LIMIT);
    let text = document
        .append_text(
            NodeId::new(0),
            Cow::Borrowed("x"),
            SourceOrigin::input(0..1),
            state.owned_budget(),
        )
        .unwrap()
        .unwrap();
    for offset in 1..FRAGMENTS {
        assert_eq!(
            document
                .append_text(
                    NodeId::new(0),
                    Cow::Borrowed("x"),
                    SourceOrigin::input(offset..offset + 1),
                    state.owned_budget(),
                )
                .unwrap(),
            Some(text)
        );
    }

    let NodeKind::Text(value) = &document.nodes[text.index()].kind else {
        panic!("text node changed kind")
    };
    assert_eq!(value, &"x".repeat(FRAGMENTS));
    assert_eq!(document.nodes.len(), 2);
    assert_eq!(document.origin(text).input_range(), Some(0..FRAGMENTS));
    let spent = LIMIT - state.owned_budget().remaining_owned();
    assert!(spent <= 4 * FRAGMENTS, "requested {spent} bytes");
}

#[test]
fn empty_text_is_not_published_and_cannot_hide_a_source_gap() {
    let mut document = empty_document();
    let mut state = state(16);
    assert_eq!(
        document
            .append_text(
                NodeId::new(0),
                Cow::Borrowed(""),
                SourceOrigin::input(0..3),
                state.owned_budget(),
            )
            .unwrap(),
        None
    );
    let text = document
        .append_text(
            NodeId::new(0),
            Cow::Borrowed("a"),
            SourceOrigin::input(3..4),
            state.owned_budget(),
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        document
            .append_text(
                NodeId::new(0),
                Cow::Borrowed(""),
                SourceOrigin::input(4..8),
                state.owned_budget(),
            )
            .unwrap(),
        Some(text)
    );
    document
        .append_text(
            NodeId::new(0),
            Cow::Borrowed("b"),
            SourceOrigin::input(8..9),
            state.owned_budget(),
        )
        .unwrap();

    assert_eq!(document.nodes.len(), 2);
    assert_eq!(document.origin(text).input_range(), None);
    assert_eq!(document.origin(text).physical_context(), 3..9);
    let NodeKind::Text(value) = &document.nodes[text.index()].kind else {
        panic!("text node changed kind")
    };
    assert_eq!(value, "ab");
}

#[test]
fn non_text_nodes_are_parse_time_coalescing_boundaries() {
    let mut document = empty_document();
    let mut state = state(16);
    document
        .append_text(
            NodeId::new(0),
            Cow::Borrowed("a"),
            SourceOrigin::input(0..1),
            state.owned_budget(),
        )
        .unwrap();
    document
        .append(
            NodeId::new(0),
            NodeKind::Cdata(Cow::Borrowed("c")),
            SourceOrigin::input(1..13),
        )
        .unwrap();
    document
        .append_text(
            NodeId::new(0),
            Cow::Borrowed("b"),
            SourceOrigin::input(13..14),
            state.owned_budget(),
        )
        .unwrap();
    document
        .append(
            NodeId::new(0),
            NodeKind::Comment(Cow::Borrowed("comment")),
            SourceOrigin::input(14..28),
        )
        .unwrap();
    document
        .append_text(
            NodeId::new(0),
            Cow::Borrowed("d"),
            SourceOrigin::input(28..29),
            state.owned_budget(),
        )
        .unwrap();
    document
        .append(
            NodeId::new(0),
            NodeKind::ProcessingInstruction {
                target: Cow::Borrowed("p"),
                data: Cow::Borrowed("data"),
            },
            SourceOrigin::input(29..39),
        )
        .unwrap();
    document
        .append_text(
            NodeId::new(0),
            Cow::Borrowed("e"),
            SourceOrigin::input(39..40),
            state.owned_budget(),
        )
        .unwrap();
    document
        .append(
            NodeId::new(0),
            NodeKind::Element(Name::new(Cow::Borrowed("child"), None).unwrap()),
            SourceOrigin::input(40..48),
        )
        .unwrap();
    document
        .append_text(
            NodeId::new(0),
            Cow::Borrowed("f"),
            SourceOrigin::input(48..49),
            state.owned_budget(),
        )
        .unwrap();

    assert_eq!(document.nodes.len(), 10);
    document.end_subtree(NodeId::new(0));
    let next = |id| {
        document
            .node(NodeId::new(id))
            .unwrap()
            .next_sibling()
            .map(|node| node.id())
    };
    assert!(matches!(document.nodes[1].kind, NodeKind::Text(_)));
    assert!(matches!(document.nodes[2].kind, NodeKind::Cdata(_)));
    assert!(matches!(document.nodes[3].kind, NodeKind::Text(_)));
    assert!(matches!(document.nodes[4].kind, NodeKind::Comment(_)));
    assert!(matches!(document.nodes[5].kind, NodeKind::Text(_)));
    assert!(matches!(
        document.nodes[6].kind,
        NodeKind::ProcessingInstruction { .. }
    ));
    assert!(matches!(document.nodes[7].kind, NodeKind::Text(_)));
    assert!(matches!(document.nodes[8].kind, NodeKind::Element { .. }));
    assert!(matches!(document.nodes[9].kind, NodeKind::Text(_)));
    assert_eq!(next(1), Some(NodeId::new(2)));
    assert_eq!(next(2), Some(NodeId::new(3)));
    assert_eq!(next(8), Some(NodeId::new(9)));
}

#[cfg(target_pointer_width = "64")]
#[test]
fn an_input_past_32_bits_keeps_every_origin() {
    const FAR: usize = u32::MAX as usize;
    let mut document = empty_document();
    document.nodes.clear();
    let root = NodeId::new(0);
    let input = SourceOrigin::input;
    (document.append(root, NodeKind::Document, input(0..FAR + 100))).unwrap();
    let element = (document.append(
        root,
        NodeKind::Element(Name::new(Cow::Borrowed("child"), None).unwrap()),
        input(0..3),
    ))
    .unwrap();
    let mut state = state(16);
    for (text, range) in [("a", 3..FAR), ("b", FAR..FAR + 1)] {
        (document.append_text(element, text.into(), input(range), state.owned_budget())).unwrap();
    }
    let comment = NodeKind::Comment("c".into());
    let comment = (document.append(element, comment, input(FAR + 1..FAR + 9))).unwrap();
    document.close(element, input(FAR + 9..FAR + 13));
    document.end_subtree(root);
    let ranges = [0..FAR + 100, 0..FAR + 13, 3..FAR + 1, FAR + 1..FAR + 9];
    assert!(
        document
            .nodes()
            .map(|node| node.range().unwrap())
            .eq(ranges)
    );
    // Removing a node keeps the others' origins.
    document.remove_leaves(&[NodeId::new(2)]).unwrap();
    let ranges = [0..FAR + 100, 0..FAR + 13, FAR + 1..FAR + 9];
    assert!(
        document
            .nodes()
            .map(|node| node.range().unwrap())
            .eq(ranges)
    );
    assert_eq!(
        document
            .node(element)
            .unwrap()
            .last_child()
            .unwrap()
            .id()
            .index(),
        comment.index() - 1
    );
}

#[cfg(target_pointer_width = "64")]
#[test]
fn a_record_index_must_fit_32_bits() {
    let origin = SourceOrigin::input(7..8);
    assert_eq!(stored(3, origin), Ok(3));
    let error = Error::new(ErrorKind::LimitExceeded(Limit::Events), 7);
    assert_eq!(stored(u32::MAX as usize, origin), Err(error));
    // Links and spans in 32 bits: with 64-bit ones it was 176 bytes.
    let kind = std::mem::size_of::<NodeKind<'_>>();
    assert_eq!(std::mem::size_of::<Record<'_>>(), kind + 32);
}

#[test]
fn compact_spans_keep_full_origins_after_interleaved_leaf_removal() {
    assert_eq!(std::mem::size_of::<Span>(), 8);
    let mut doc = empty_document();
    let root = NodeId::new(0);
    let mut budget = state(100);
    let input = SourceOrigin::input;
    let mut append = |text, range| {
        doc.append_text(
            root,
            Cow::Borrowed(text),
            input(range),
            budget.owned_budget(),
        )
        .unwrap()
        .unwrap()
    };
    let first = append("a", 0..0);
    assert_eq!(append("b", 3..4), first);
    let middle = doc
        .append(root, NodeKind::Comment("x".into()), input(4..12))
        .unwrap();
    let last = doc
        .append(root, NodeKind::Comment("y".into()), input(0..0))
        .unwrap();
    doc.end_subtree(root);
    assert_eq!(doc.origin(last), input(0..0));
    assert_eq!(doc.origins.len(), 2);
    doc.remove_leaves(&[first]).unwrap();
    assert_eq!(doc.origins, [input(0..0)]);
    assert_eq!(doc.origin(first), input(4..12));
    assert_eq!(doc.origin(middle), input(0..0));
}
