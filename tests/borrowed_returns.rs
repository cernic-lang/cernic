use cernic::{check, lowering, parser, semantic, source::Source};

#[test]
fn explicit_contract_syntax_and_signature_resolution() {
    for text in [
        "fn f(x: &i32) -> &i32 from x { return x; }",
        "fn f(x: &mut i32) -> &mut i32 from x { return move x; }",
        "fn f(x: &mut i32) -> &i32 from x { return &*x; }",
        "fn f(x: &i32, y: &i32,) -> &i32 from y { return y; }",
        "fn from(from: &i32) -> &i32 from from { return from; }",
        "fn f(x: &i32) -> &i32 from x { return g(x); } fn g(x: &i32) -> &i32 from x { return x; }",
    ] {
        let checked = semantic::check(parser::parse(text).unwrap()).unwrap();
        assert!(checked.signatures[0].borrowed_return.is_some());
        assert!(checked.syntax.functions[0].return_origin.is_some());
    }
    for (text, reason) in [
        ("fn f(x: &i32) -> &i32 { return x; }", "explicit 'from'"),
        (
            "fn f(x: &i32) -> i32 from x { return 0; }",
            "reference result",
        ),
        (
            "fn f(x: &i32) -> &i32 from y { return x; }",
            "unknown return origin",
        ),
        (
            "fn f(x: i32) -> &i32 from x { return &x; }",
            "reference parameter",
        ),
        (
            "fn f(x: &i32) -> &i64 from x { loop {} }",
            "referent must match",
        ),
        (
            "struct A { n: i32 } struct B { n: i32 } fn f(x: &A) -> &B from x { loop {} }",
            "referent must match",
        ),
        (
            "fn f(x: &i32) -> &mut i32 from x { loop {} }",
            "exclusive access",
        ),
        (
            "fn f(x: &i32, y: &i32) -> &i32 from x, y { return x; }",
            "LBrace",
        ),
        (
            "fn f(x: &i32) -> &i32 from x from x { return x; }",
            "LBrace",
        ),
    ] {
        let e = parser::parse(text).and_then(semantic::check).unwrap_err();
        assert!(e.message.contains(reason), "{e:?}\n{text}");
    }
}

fn accepts(text: &str) {
    let checked =
        check(&Source::new("borrowed-returns", text)).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    lowering::lower(&checked).unwrap_or_else(|e| panic!("{e}\n{text}"));
}

#[test]
fn callee_provenance_and_validated_descriptor_exit() {
    for text in [
        "fn f(x: &i32) -> &i32 from x { return x; }",
        "fn f(x: &i32) -> &i32 from x { let copy: &i32 = x; return copy; }",
        "fn f(x: &mut i32) -> &mut i32 from x { return move x; }",
        "fn f(x: &mut i32) -> &mut i32 from x { let child: &mut i32 = move x; return move child; }",
        "fn f(x: &i32) -> &i32 from x { return &*x; }",
        "fn f(x: &mut i32) -> &i32 from x { return &*x; }",
        "fn f(x: &mut i32) -> &mut i32 from x { return &mut *x; }",
        "fn f(x: &mut i32) -> &mut i32 from x { { let child: &mut i32 = &mut *x; return move child; } }",
        "fn f(x: &mut i32) -> &i32 from x { { let c: &mut i32 = &mut *x; { let d: &i32 = &*c; return d; } } }",
        "fn f(x: &i32, flag: bool) -> &i32 from x { var r: &i32 = x; while flag { r = x; } return r; }",
        "fn f(x: &i32) -> &i32 from x { loop {} }",
        "struct R { n: i32 } drop R(self) {} fn f(x: &i32) -> &i32 from x { let local: R = R { n: 1 }; return x; }",
    ] {
        accepts(text);
    }
    for (text, reason) in [
        (
            "fn f(x: &i32) -> &i32 from x { let n: i32 = 42; return &n; }",
            "declared origin",
        ),
        (
            "fn f(x: &i32, y: &i32) -> &i32 from x { return y; }",
            "declared origin",
        ),
        (
            "fn f(x: &i32, y: &i32, flag: bool) -> &i32 from x { if flag { return x; } return y; }",
            "declared origin",
        ),
        (
            "fn f(x: &i32, y: &i32, flag: bool) -> &i32 from x { let r: &i32; if flag { r = x; } else { r = y; } return r; }",
            "declared origin",
        ),
        (
            "fn f(x: &mut i32) -> &mut i32 from x { return x; }",
            "non-Copy",
        ),
        (
            "fn f(x: &mut i32) -> &i32 from x { return move x; }",
            "type",
        ),
        (
            "fn f(x: &i32) -> &i32 from x { let n: i32 = 42; let r: &i32 = &n; drop n; return r; }",
            "conflicting access",
        ),
        (
            "fn f(x: &mut i32) -> &i32 from x { let out: &i32; { let child: &mut i32 = &mut *x; out = &*child; } return out; }",
            "parent reference",
        ),
    ] {
        let e = check(&Source::new("invalid-return", text)).unwrap_err();
        assert!(e.message.contains(reason), "{e:?}\n{text}");
    }
}

const FUNCTIONS: &str = "
fn view(x: &i32) -> &i32 from x { return x; }
fn identity(x: &mut i32) -> &mut i32 from x { return move x; }
fn derive(x: &mut i32) -> &mut i32 from x { return &mut *x; }
fn attenuate(x: &mut i32) -> &i32 from x { return &*x; }
fn first(x: &i32, y: &i32) -> &i32 from x { let ignored: i32 = *y; return x; }
fn read(x: &i32) -> i32 { return *x; }
fn read_pair(x: &i32, y: i32) -> i32 { return *x + y; }
fn consume(x: &mut i32) -> i32 { return *x; }
";

#[test]
fn caller_liveness_ancestry_composition_and_loops() {
    for body in [
        "var n: i32 = 10; let r: &i32 = view(&n); let old: i32 = *r; n = 32; return old + n;",
        "var n: i32 = 10; let r: &mut i32 = identity(&mut n); *r = 42; return n;",
        "var n: i32 = 10; let r: &mut i32 = derive(&mut n); let moved: &mut i32 = move r; *moved = 42; return n;",
        "var n: i32 = 10; let p: &mut i32 = &mut n; let c: &mut i32 = derive(&mut *p); *c = 20; *p = 42; return n;",
        "var n: i32 = 42; let p: &mut i32 = &mut n; let c: &i32 = attenuate(&mut *p); let copy: &i32 = c; let old: i32 = *copy; *p = 0; return old;",
        "var a: i32 = 42; var b: i32 = 10; let r: &i32 = first(&a, &b); b = 20; return *r;",
        "var a: i32 = 10; let b: i32 = 42; var r: &i32 = view(&a); r = view(&b); a = 1; return *r;",
        "var a: i32 = 10; var b: i32 = 42; var r: &mut i32 = identity(&mut a); r = identity(&mut b); a = 1; return *r;",
        "let a: i32 = 42; return read(view(view(&a)));",
        "var a: i32 = 42; return consume(identity(derive(&mut a)));",
        "var n: i32 = 42; let p: &mut i32 = &mut n; let c: &mut i32 = derive(&mut *p); let d: &i32 = attenuate(&mut *c); let copy: &i32 = view(d); let old: i32 = *copy; *p = 1; return old;",
        "var n: i32 = 0; var i: i32 = 0; while i < 42 { let r: &mut i32 = derive(&mut n); *r = *r + 1; i = i + 1; continue; } return n;",
        "var n: i32 = 0; let p: &mut i32 = &mut n; loop { let c: &mut i32 = derive(&mut *p); *c = *c + 1; if *p == 42 { break; } } return n;",
        "var a: i32 = 1; var b: i32 = 42; var p: &mut i32 = &mut a; var i: i32 = 0; while i < 2 { let c: &i32 = attenuate(&mut *p); let old: i32 = *c; p = &mut b; i = i + 1; } return *p;",
        "let a: i32 = 42; var saved: &i32 = &a; var i: i32 = 0; while i < 2 { let c: &i32 = view(&a); let old: i32 = *saved; saved = c; i = i + 1; } return *saved;",
        "var n: i32 = 42; let p: &mut i32 = &mut n; let c: &i32 = view(&*p); let old: i32 = *p; return *c;",
        "var n: i32 = 42; let p: &mut i32 = &mut n; let c: &i32 = attenuate(&mut *p); let old: i32 = *c; let q: &mut i32 = move p; return *q;",
        "var n: i32 = 42; n = read(view(&n)); return n;",
        "var n: i32 = 42; let p: &mut i32 = &mut n; *p = read(view(&*p)); return n;",
    ] {
        accepts(&format!("{FUNCTIONS} fn main() -> i32 {{ {body} }}"));
    }
    for text in [
        "fn f(x: &i32) -> &i32 from x { return g(x); } fn g(x: &i32) -> &i32 from x { return x; }",
        "fn f(x: &mut i32) -> &mut i32 from x { return g(move x); } fn g(x: &mut i32) -> &mut i32 from x { return move x; }",
        "fn f(x: &i32, depth: i32) -> &i32 from x { if depth == 0 { return x; } return f(x, depth - 1); }",
        "fn f(x: &mut i32, depth: i32) -> &mut i32 from x { if depth == 0 { return move x; } return f(move x, depth - 1); }",
        "fn f(x: &mut i32, depth: i32) -> &mut i32 from x { if depth == 0 { return &mut *x; } return g(&mut *x, depth - 1); } fn g(x: &mut i32, depth: i32) -> &mut i32 from x { return f(move x, depth); }",
        "fn f(flag: bool) -> i32 { let a: i32 = 42; let b: i32 = 42; let r: &i32; if flag { r = view(&a); } else { r = view(&b); } return *r; }",
    ] {
        accepts(&format!("{FUNCTIONS} {text}"));
    }
}

#[test]
fn caller_conflicts_are_source_diagnostics_in_check_cli() {
    use cernic::backend::TemporaryDirectory;
    use std::process::Command;
    let dir = TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    for (index, (body, reason)) in [
        ("var n: i32 = 1; let r: &i32 = view(&n); n = 42; return *r;", "conflicting access"),
        ("var n: i32 = 1; let r: &i32 = view(&n); let q: i32 = move n; return *r;", "conflicting access"),
        ("var n: i32 = 1; let r: &i32 = view(&n); drop n; return *r;", "conflicting access"),
        ("var n: i32 = 1; let r: &i32 = view(&n); let c: &i32 = r; n = 42; return *c;", "conflicting access"),
        ("var n: i32 = 1; let r: &mut i32 = identity(&mut n); let c: &mut i32 = r; return *c;", "non-Copy"),
        ("var n: i32 = 1; let p: &mut i32 = &mut n; let c: &mut i32 = identity(move p); return *p;", "moved"),
        ("var n: i32 = 1; let p: &mut i32 = &mut n; let c: &mut i32 = derive(&mut *p); *p = 42; return *c;", "conflicting access"),
        ("var n: i32 = 1; let p: &mut i32 = &mut n; let c: &i32 = attenuate(&mut *p); *p = 42; return *c;", "conflicting access"),
        ("var n: i32 = 1; let p: &mut i32 = &mut n; let c: &i32 = attenuate(&mut *p); let old: i32 = n; return *c;", "conflicting access"),
        ("var n: i32 = 1; let p: &mut i32 = &mut n; let c: &i32 = attenuate(&mut *p); let d: &mut i32 = derive(&mut *p); return *c;", "conflicting access"),
        ("var n: i32 = 1; let p: &mut i32 = &mut n; let c: &i32 = attenuate(&mut *p); let q: &mut i32 = move p; return *c;", "parent reference"),
        ("var n: i32 = 1; var m: i32 = 2; var p: &mut i32 = &mut n; let c: &i32 = attenuate(&mut *p); p = &mut m; return *c;", "parent reference"),
        ("var n: i32 = 1; let p: &mut i32 = &mut n; let c: &mut i32 = derive(&mut *p); let d: &i32 = view(&*c); let copy: &i32 = d; let q: &mut i32 = move p; return *copy;", "parent reference"),
        ("var n: i32 = 1; let p: &mut i32 = &mut n; return read_pair(view(&*p), consume(identity(move p)));", "parent reference"),
        ("var n: i32 = 1; let p: &mut i32 = &mut n; *p = consume(identity(&mut *p)); return n;", "protected"),
        ("var n: i32 = 1; n = consume(identity(&mut n)); return n;", "protected"),
        ("var n: i32 = 1; var other: i32 = 0; var saved: &mut i32 = &mut other; var i: i32 = 0; loop { let c: &mut i32 = derive(&mut n); if i == 0 { saved = move c; } else { *c = 2; return *saved; } i = i + 1; }", "conflicting access"),
        ("var n: i32 = 1; let p: &mut i32 = &mut n; let other: i32 = 0; var saved: &i32 = &other; var i: i32 = 0; loop { let c: &i32 = attenuate(&mut *p); if i == 0 { saved = c; } else { return *saved + *c; } i = i + 1; }", "conflicting access"),
        ("let n: i32 = 0; var saved: &i32 = &n; var i: i32 = 0; loop { let local: i32 = i; if i == 0 { saved = view(&local); } else { return *saved; } i = i + 1; }", "conflicting access"),
    ].iter().enumerate() {
        let text = format!("{FUNCTIONS} fn main() -> i32 {{ {body} }}");
        let e = check(&Source::new("caller-conflict", &text)).unwrap_err();
        assert!(e.message.contains(reason), "{e:?}\n{text}");
        let path = dir.path().join(format!("rejection-{index}.cernic"));
        std::fs::write(&path, text).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_cernic")).arg("check").arg(path).output().unwrap();
        assert_eq!(output.status.code(), Some(1));
        let diagnostic = String::from_utf8(output.stderr).unwrap();
        assert!(diagnostic.contains(reason), "{diagnostic}");
        assert!(!diagnostic.contains("compiler implementation error"));
    }
}
