use cernic::{diagnostics::Phase, semantic::Resolution, source::Source};
use std::path::Path;

fn fixture(name: &str) -> Source {
    Source::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join(name)).unwrap()
}

#[test]
fn all_valid_source_fixtures_lower_and_validate() {
    for folder in ["tests/fixtures/valid", "examples"] {
        for entry in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(folder)).unwrap()
        {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "cernic") {
                let source = Source::load(&path).unwrap();
                let checked =
                    cernic::check(&source).unwrap_or_else(|e| panic!("{}", e.render(&source)));
                cernic::lowering::lower(&checked)
                    .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            }
        }
    }
}

#[test]
fn rejects_control_flow_and_scope_errors_at_source_locations() {
    for (name, phase, message, text) in [
        ("return_path", Phase::Semantic, "reachable exit", "invalid"),
        (
            "unit_return_path",
            Phase::Semantic,
            "reachable exit",
            "invalid",
        ),
        (
            "condition_type",
            Phase::Semantic,
            "condition requires bool",
            "1",
        ),
        ("scope_escape", Phase::Semantic, "undefined identifier", "x"),
        (
            "branch_escape",
            Phase::Semantic,
            "undefined identifier",
            "x",
        ),
        (
            "scope_duplicate",
            Phase::Semantic,
            "duplicate declaration",
            "x",
        ),
        (
            "shadow_immutable",
            Phase::Semantic,
            "immutable binding",
            "x",
        ),
        (
            "unreachable_condition",
            Phase::Semantic,
            "undefined identifier",
            "missing",
        ),
        ("if_expression", Phase::Syntax, "expected expression", "if"),
        ("else_block", Phase::Syntax, "lexical block", "return"),
    ] {
        let source = fixture(&format!("tests/fixtures/invalid/{name}.cernic"));
        let d = cernic::check(&source).unwrap_err();
        assert_eq!(d.phase, phase, "{name}");
        assert!(d.message.contains(message), "{name}: {d:?}");
        assert_eq!(&source.text[d.span.start..d.span.end], text, "{name}");
    }
}

#[test]
fn shadow_initializers_use_outer_identity_and_scope_exit_restores_it() {
    let text = "fn f(x: i32) -> i32 { { let x: i32 = x; } return x; }";
    let checked = cernic::check(&Source::new("scopes", text)).unwrap();
    let info = &checked.functions[0];
    assert_eq!(info.locals.len(), 2);
    assert_eq!(info.locals[0].scope, 0);
    assert_eq!(info.locals[1].scope, 1);
    assert_eq!(info.scopes[1].parent, Some(0));
    assert_eq!(info.uses.len(), 2);
    assert!(info.uses.iter().all(|u| u.target == Resolution::Local(0)));
    let ir = cernic::lowering::lower(&checked).unwrap();
    let places = &ir.program().functions[0].places;
    assert_ne!(places[0].span, places[1].span);
    assert_eq!(places[0].name, places[1].name);
}

#[test]
fn unreachable_source_is_checked_but_cannot_restore_fallthrough() {
    for text in [
        "fn f(b: bool) -> i32 { return 1; if b {} }",
        "fn f(b: bool) -> i32 { if b { return 1; } else { return 2; } { let x: i32 = 3; } }",
        "fn f() -> i32 { { return 1; } let x: i32 = 2; }",
    ] {
        let checked = cernic::check(&Source::new("unreachable", text)).unwrap();
        cernic::lowering::lower(&checked).unwrap();
    }
    for text in [
        "fn f() -> i32 { return 1; { let x: i32 = false; } }",
        "fn f() -> unit { return; while true {} }",
        "fn f() -> i32 { if true { return 1; } }",
    ] {
        assert!(cernic::check(&Source::new("invalid", text)).is_err());
    }
}

#[test]
fn block_and_else_if_nesting_limits_are_diagnostics() {
    let text = format!(
        "fn f() -> unit {{ {}return;{} }}",
        "{".repeat(200),
        "}".repeat(200)
    );
    assert!(
        cernic::check(&Source::new("deep", text))
            .unwrap_err()
            .message
            .contains("statement nesting")
    );
    let text = format!(
        "fn f() -> unit {{ {} {{ return; }} }}",
        "if true {} else ".repeat(200)
    );
    assert!(
        cernic::check(&Source::new("chain", text))
            .unwrap_err()
            .message
            .contains("statement nesting")
    );
}
