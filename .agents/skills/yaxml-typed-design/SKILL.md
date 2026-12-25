---
name: yaxml-typed-design
description: Use when designing, implementing or reviewing Rust changes in yaxml that affect parser states, provenance, tree identity, editing, streaming, validation, serialization or XPath order. Identify the smallest representation that rules out a real misuse and removes repeated work.
---

Read the relevant boundary in [the design](../../../detailed_design_and_plan.md) and the touched module. Follow [the project process](../../../docs/process.md). For speed or memory claims use the sibling yaxml-performance skill.

1. Write down a specific illegal operation. Trace the input or edit that can reach it. Locate the one place that has enough information to check it. Preserve public and FFI behavior.
2. Let successful checking return what the next operation needs. Prefer a borrowed slice for contiguity, a closure capturing prepared data for an operation, a private enum for disjoint payloads, or an exclusive borrow consumed on commit. Expose only methods valid in that state. Verify early return, drop and forgotten edit guards leave a usable tree.
3. Where a fact has no data, consider a private marker. For identity within a batch use an invariant `PhantomData<fn(&'id ()) -> &'id ()>` and a fresh higher-ranked callback lifetime. Keep constructors private. Prove a valid call compiles, then independently reject cross-view use, escape and mutation during use. Still validate membership, liveness, width and bounds at entry.
4. Use a small trait when two actual consumers need the same behavior. Keep runtime flags at the boundary. A borrowed event must expire before its buffer can change. Use a lending associated type only when consumers need both lifetime regimes.
5. Remove the old path or repeated check once every producer earns the new guarantee. Keep resource charges, diagnostic order, fallible growth, safe Rust and allocator support. Exercise both a normal case and the smallest counterexample in existing suites.

When checks have different precedence, share the field order and keep the passes explicit. Construction checks every size before syntax. A single-item edit checks one component at a time. Derive the check from the component and the location from its site. Use `fallible::At` only for a reservation with a known source offset.

## Counterexamples to keep close

- A slice reader can enter a temporary entity. Choose the existing `Retain` policy for each token's lifetime. Interleave borrowed and copied names, drop scratch early, and verify pool truncation and charges after each close.
- A normalized value can borrow a suffix. Test the raw extent, charge and next text join independently of the `Cow` variant. An unprefixed attribute may need normalization on a prefixed element. Keep the two scanner masks independent.
- Tie the field table capacity to the width of both work masks with a compile-time assertion. Keep offsets valid for the full scan window. Test gaps, names and values independently, including a namespace declaration, a reference and an invalid field at the last slot and one beyond it.
- Keep an exact field count separate from a continuation's reservation hint. Even zero quote pairs can hide a malformed suffix. Establish the full token boundary before staging fields. Resume before the separator. Resolve names against the final bindings and check only this element's attribute slice before publication.
- A counted window belongs to one complete token. Count a quote pair when it closes, saturate the hint, and clear it on release. Splitting a quoted value, replaying a lookahead byte or recycling the tokenizer must preserve that ownership. A truncated offset window cannot inherit the full token's boundary.
- A pull caller may retain an event. Recover its vector only after a consumer relinquishes the event. A callback with a result independent of the event borrow can guarantee this. Clear all entries before transferring storage across lifetimes and bound retained capacity separately from the largest accepted input.
- Reusable storage is separate from logical content. Publish a queue slot only after loading succeeds. Test a caught source panic after consuming the last node, blank removal during subtree reads, and reset after visiting an attribute child.
- A child model with no children can be in its initial state even after text. Test empty, text-only, partial and complete matches for both ordered and unordered groups. Borrow active state at close and preserve the expected-child message on refusal.
- Keep a start-event decision only as long as it affects later events. Check where skipping ends with an invalid sibling both inside and outside the skipped parent. A type accepting all text may still need a value for a fixed comparison or an identity key.
- Move b before a, then detach their parent. Stable slot order, document order and liveness differ. Union of two singleton sets still needs comparison. Reverse-axis predicates run before sorting.
- Resolve attributes after the last namespace declaration. Return the URI and its identity together. Alias identity determines equality while the active binding determines copy costs. Test both declaration orders and a budget one byte short.
- Finding a duplicate and publishing its diagnostic are separate operations. For wide tags, test an earlier duplicate followed by an unbound prefix under recovery and by a fatal copy failure. Preserve the order of recorded diagnostics and the first fatal error.
- A namespace ID can use the first live declaration slot because aliases unwind in reverse order. Keep both indexes in one optional value. Exercise promotion with live aliases, shadowing, reset and reuse of the same slot for a different URI. The ID expires when its declaration leaves scope.
- A builder that copies text can give back an emptied string. A borrowed tree may still own that string, and its capacity can affect a later join. Charge raw bytes before reuse. Closing a matched tree element may still cost a copy after a normalized namespace declaration.
- Join input text with replacement content and force quota failure. Preserve tree topology, provenance and cumulative work. A physical range can exceed 32 bits.
- Split a UTF-8 scalar or declaration across buffers. Valid UTF-8 says nothing about XML character legality or encoding declarations. Compare errors, offsets, events and reset behavior.
- Bind the meaning of a value boundary to its offset. A literal '<' still needs a closing quote before it can be diagnosed. An unclosed value wins over that diagnostic. Preserve DTD, character repair and ownership charges even when the closing quote is already known.
- A value kind determines which characters trigger normalization. Physical input determines whether to fold CRLF. Check literal whitespace, numeric whitespace references and a tag in entity replacement text. For a repair that changes length, report all invalid characters before expanding references and map subsequent diagnostics back to the input.
