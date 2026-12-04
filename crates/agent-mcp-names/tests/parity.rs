//! Parity with the hard-coded vectors of the three service copies this crate replaces.
//!
//! Pool hashed `"{pool_id}/{member_id}"`; its vectors are reproduced by joining
//! the same way before calling `name`.

use agent_mcp_names::{display, name};

/// Bridge `sender_name` fixtures.
#[test]
fn bridge_vectors() {
    assert_eq!(name("example/claude/default/session"), "Shaded Snow");
    assert_eq!(name("example/codex/default/session"), "Elastic Glade");
}

/// Run `agent_name` fixtures (three Bridge inputs and a Run lineage root).
#[test]
fn run_vectors() {
    assert_eq!(name("example/claude/default/session"), "Shaded Snow");
    assert_eq!(name("example/codex/default/session"), "Elastic Glade");
    assert_eq!(name("codex/session"), "Zesty Petal");
    assert_eq!(name("ag-20260825-120000-0123456789"), "Delicate Fox");
}

/// Pool `generated_name` fixtures.
#[test]
fn pool_vectors() {
    assert_eq!(name("example/claude/default/session"), "Shaded Snow");
    assert_eq!(name("example/codex/default/session"), "Elastic Glade");
    assert_eq!(name("pool-a/member-1"), "Beaded Cube");
}

/// Every vector of every copy in one table: one input, one name.
#[test]
fn all_vectors_are_deterministic() {
    let vectors = [
        ("example/claude/default/session", "Shaded Snow"),
        ("example/codex/default/session", "Elastic Glade"),
        ("codex/session", "Zesty Petal"),
        ("ag-20260825-120000-0123456789", "Delicate Fox"),
        ("pool-a/member-1", "Beaded Cube"),
    ];
    for (input, expected) in vectors {
        assert_eq!(name(input), expected);
        assert_eq!(name(input), name(input));
    }
}

/// An explicit display name wins once trimmed; blank or absent falls back.
#[test]
fn display_prefers_explicit_name() {
    assert_eq!(display(Some("My Agent"), "pool-a/member-1"), "My Agent");
    assert_eq!(display(Some("  My Agent\t"), "pool-a/member-1"), "My Agent");
    assert_eq!(display(Some(""), "pool-a/member-1"), "Beaded Cube");
    assert_eq!(display(Some(" \t\n"), "pool-a/member-1"), "Beaded Cube");
    assert_eq!(display(None, "pool-a/member-1"), "Beaded Cube");
}

/// Any input yields a two-word ASCII name; different ids rarely collide.
#[test]
fn names_have_two_words_for_any_input() {
    let inputs = [
        "".to_owned(),
        "a".to_owned(),
        "é/ü".to_owned(),
        "a\u{0}b".to_owned(),
        "x".repeat(10_000),
    ];
    for input in &inputs {
        let generated = name(input);
        let words: Vec<_> = generated.split(' ').collect();
        assert_eq!(words.len(), 2, "{generated:?}");
        assert!(
            words
                .iter()
                .all(|w| w.bytes().all(|b| b.is_ascii_alphabetic()))
        );
    }
    assert_ne!(name("a"), name("b"));
    assert_ne!(name("a"), name("aa"));
}
