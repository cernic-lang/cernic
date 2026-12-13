use cernic::{check, source::Source};

fn rejected(body: &str, message: &str) {
    let source = Source::new("borrowing", format!("fn main() -> i32 {{ {body} }}"));
    let error = check(&source).unwrap_err();
    assert!(error.message.contains(message), "{error:?}");
}

#[test]
fn basic_reference_restrictions_are_source_checked() {
    for (body, message) in [
        (
            "let n: i32 = 1; let r: &mut i32 = &mut n; return 0;",
            "mutable owner",
        ),
        ("var n: i32; let r: &i32 = &n; return 0;", "uninitialized"),
        (
            "let n: i32 = 1; drop n; let r: &i32 = &n; return 0;",
            "destroyed",
        ),
        (
            "let n: i32 = 1; let r: &i32 = &n; *r = 2; return 0;",
            "exclusive reference",
        ),
        (
            "var n: i32 = 1; let r: &mut i32 = &mut n; let s: &mut i32 = r; return 0;",
            "non-Copy",
        ),
        (
            "var n: i32 = 1; let r: &mut i32 = &mut n; let s: &mut i32 = move r; return *r;",
            "moved",
        ),
        ("let n: i32 = 1; return *n;", "reference type"),
        ("let r: &i32 = &42; return 0;", "whole owner"),
        (
            "let n: i32 = 1; let r: &i32 = &n; let s: &i32 = &r; return 0;",
            "descriptor storage",
        ),
        (
            "let n: i32 = 1; let r: &i32 = &n; drop *r; return 0;",
            "whole local",
        ),
    ] {
        rejected(body, message);
    }
    assert!(
        check(&Source::new(
            "return",
            "fn f() -> &i32 { let n: i32 = 1; return &n; }"
        ))
        .unwrap_err()
        .message
        .contains("borrowed return")
    );
}

#[test]
fn nonlexical_conflicts_and_dynamic_origins() {
    for body in [
        "var n: i32 = 1; let r: &i32 = &n; n = 2; return *r;",
        "var n: i32 = 1; let r: &mut i32 = &mut n; let old: i32 = n; return *r;",
        "var n: i32 = 1; let r: &i32 = &n; let unused: &mut i32 = &mut n; return *r;",
        "var n: i32 = 1; let r: &mut i32 = &mut n; let other: &mut i32 = &mut n; return *r;",
        "var n: i32 = 1; let r: &i32 = &n; let copy: &i32 = r; n = 2; return *copy;",
        "var n: i32 = 1; let r: &mut i32 = &mut n; let moved: &mut i32 = move r; n = 2; return *moved;",
        "let r: &i32; { let n: i32 = 1; r = &n; } return *r;",
        "let n: i32 = 1; let r: &i32 = &n; drop n; return *r;",
        "let n: i32 = 1; let r: &i32 = &n; let x: i32 = move n; return *r;",
        "var n: i32 = 1; let r: &i32 = &n; loop { n = n + 1; if *r == 2 { break; } } return n;",
        "var n: i32 = 1; var other: i32 = 2; let r: &i32; if true { r = &n; } else { r = &other; } n = 3; return *r;",
        "let initial: i32 = 0; var r: &i32 = &initial; var i: i32 = 0; loop { let n: i32 = i; if i == 0 { r = &n; } else { return *r; } i = i + 1; }",
    ] {
        rejected(body, "conflicting access");
    }
}

#[test]
fn nonlexical_lifetimes_accept_valid_reassignment_and_cycles() {
    for body in [
        "var n: i32 = 10; let r: &i32 = &n; let previous: i32 = *r; n = 32; return previous + n;",
        "var n: i32 = 10; let r: &mut i32 = &mut n; *r = 42; return n;",
        "var a: i32 = 1; let b: i32 = 42; var r: &i32 = &a; r = &b; a = 2; return *r;",
        "var i: i32 = 0; while i < 3 { let n: i32 = i; let r: &i32 = &n; i = *r + 1; continue; } return i;",
        "var n: i32 = 0; let r: &mut i32 = &mut n; while *r < 42 { *r = *r + 1; } return n;",
        "var n: i32 = 1; let r: &i32 = &n; if true { return *r; } else { n = 42; return n; }",
    ] {
        cernic::lowering::lower(
            &check(&Source::new(
                "valid-loans",
                format!("fn main() -> i32 {{ {body} }}"),
            ))
            .unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn borrowed_call_contracts_and_nominal_fields() {
    // v0.9 makes the formerly unsupported direct field-borrow case valid.
    let checked = check(&Source::new("field-borrow", "struct P { n: i32 } fn main() -> unit { let p: P = P { n: 1 }; let r: &i32 = &p.n; return; }")).unwrap();
    cernic::lowering::lower(&checked).unwrap();
    for text in [
        "fn f(a: &mut i32, b: i32) -> unit { return; } fn main() -> unit { var n: i32 = 1; f(&mut n, n); return; }",
        "fn f(a: &mut i32, b: &i32) -> unit { return; } fn main() -> unit { var n: i32 = 1; f(&mut n, &n); return; }",
        "fn f(a: &i32, b: &mut i32) -> unit { return; } fn main() -> unit { var n: i32 = 1; f(&n, &mut n); return; }",
        "fn f(a: &mut i32, b: bool) -> unit { return; } fn main() -> unit { var n: i32 = 1; f(&mut n, false || n == 1); return; }",
        "fn f(a: &mut i32) -> unit { return; } fn main() -> unit { var n: i32 = 1; let r: &mut i32 = &mut n; f(r); return; }",
        "struct P { n: i32 } fn main() -> unit { let p: P = P { n: 1 }; let r: &P = &p; r.n = 2; return; }",
        "struct P { n: i32 } fn main() -> P { let p: P = P { n: 1 }; let r: &P = &p; return *r; }",
        "struct P { n: i32 } struct Q { n: i32 } fn f(p: &P) -> unit { return; } fn main() -> unit { let q: Q = Q { n: 1 }; f(&q); return; }",
        "struct P { n: &i32 } fn main() -> unit { return; }",
    ] {
        assert!(
            check(&Source::new("borrowed-call", text)).is_err(),
            "{text}"
        );
    }
}

#[test]
fn reborrow_ancestors_siblings_and_protection_rejections() {
    for body in [
        "var n: i32 = 1; let p: &mut i32 = &mut n; let c: &mut i32 = &mut *p; *p = 2; return *c;",
        "var n: i32 = 1; let p: &mut i32 = &mut n; let c: &i32 = &*p; *p = 2; return *c;",
        "var n: i32 = 1; let p: &mut i32 = &mut n; let c: &i32 = &*p; let old: i32 = n; return *c;",
        "var n: i32 = 1; let p: &mut i32 = &mut n; let c: &mut i32 = &mut *p; let d: &i32 = &*c; let old: i32 = *p; return *d;",
        "var n: i32 = 1; let p: &mut i32 = &mut n; let c: &i32 = &*p; let d: &mut i32 = &mut *p; return *c;",
        "var n: i32 = 1; let p: &mut i32 = &mut n; let c: &i32 = &*p; let copy: &i32 = c; drop c; *p = 2; return *copy;",
        "var n: i32 = 1; let p: &mut i32 = &mut n; let c: &i32 = &*p; let q: &mut i32 = move p; return *c;",
        "var n: i32 = 1; let p: &mut i32 = &mut n; let c: &i32 = &*p; drop p; return *c;",
        "var n: i32 = 1; var other: i32 = 2; var p: &mut i32 = &mut n; let c: &i32 = &*p; p = &mut other; return *c;",
        "let n: i32 = 1; let p: &i32 = &n; let c: &mut i32 = &mut *p; return *c;",
        "var n: i32 = 1; let c: &i32; { let p: &mut i32 = &mut n; c = &*p; } return *c;",
        "var n: i32 = 1; let p: &mut i32 = &mut n; let c: &i32 = &*p; loop { *p = 2; if *c == 2 { break; } } return n;",
    ] {
        assert!(
            check(&Source::new(
                "derived",
                format!("fn main() -> i32 {{ {body} }}")
            ))
            .is_err(),
            "{body}"
        );
    }
    for body in [
        "n = change(&mut n);",
        "let p: &mut i32 = &mut n; *p = change(&mut *p);",
        "let p: &mut i32 = &mut n; *p = change(move p);",
    ] {
        let text = format!(
            "fn change(r: &mut i32) -> i32 {{ *r = 2; return 3; }} fn main() -> i32 {{ var n: i32 = 1; {body} return n; }}"
        );
        assert!(
            check(&Source::new("protected", text))
                .unwrap_err()
                .message
                .contains("protected")
        );
    }
}

#[test]
fn reference_initialization_history_and_receiver_restrictions() {
    for text in [
        "fn main() -> unit { let n: i32 = 1; let r: &i32 = &n; drop r; r = &n; return; }",
        "fn main() -> unit { let n: i32 = 1; let r: &i32; loop { r = &n; } }",
        "struct R { n: i32 } drop R(self) { let r: &R = &self; } fn main() -> unit { return; }",
    ] {
        assert!(check(&Source::new("reference-state", text)).is_err());
    }
    let source = Source::new(
        "delayed",
        "fn main() -> i32 { let n: i32 = 42; let r: &i32; if true { r = &n; } else { r = &n; } var other: &i32 = r; drop other; other = r; return *other; }",
    );
    cernic::lowering::lower(&check(&source).unwrap()).unwrap();
}

#[test]
fn recursive_reference_syntax_respects_parser_limits() {
    for prefix in ["* ", "& ", "&mut "] {
        let text = format!(
            "fn f() -> unit {{ let r: i32 = {}n; return; }}",
            prefix.repeat(200)
        );
        let error = cernic::parser::parse(&text).unwrap_err();
        assert!(error.message.contains("nesting"), "{error:?}");
    }
}
