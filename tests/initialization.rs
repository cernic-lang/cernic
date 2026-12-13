use cernic::source::Source;
#[test]
fn initialization_joins_cycles_and_scope_instances() {
    for body in [
        "let x: i32; x = 42; return x;",
        "let x: i32; if b { x = 1; } else { x = 42; } return x;",
        "var x: i32; if b { x = 1; } x = 42; return x;",
        "let x: i32; if b { return 1; } else { x = 42; } return x;",
        "var n: i32 = 0; while n < 3 { let x: i32; x = n; n = x + 1; } return n;",
        "let x: i32; loop { x = 42; break; } return x;",
        "let unused: i32; return 42;",
    ] {
        let source = Source::new("valid", format!("fn f(b: bool) -> i32 {{ {body} }}"));
        let checked = cernic::check(&source).unwrap_or_else(|e| panic!("{body}: {e:?}"));
        cernic::lowering::lower(&checked).unwrap();
    }
    for body in [
        "let x: i32; return x;",
        "let x: i32; x = 1; x = 2; return x;",
        "let x: i32; if b { x = 1; } return x;",
        "let x: i32; if b { x = 1; } x = 42; return x;",
        "var x: i32; x = x + 1; return x;",
        "let x: i32; while b { x = 42; } return x;",
        "let x: i32; loop { x = 42; if b { break; } continue; } return x;",
    ] {
        let source = Source::new("invalid", format!("fn f(b: bool) -> i32 {{ {body} }}"));
        assert!(cernic::check(&source).is_err(), "{body}");
    }
}
