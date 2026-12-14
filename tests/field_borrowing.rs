use cernic::{check, lowering, source::Source};
const POINT: &str = "struct Point { x: i32, y: i32 }";
fn accepts(text: &str) {
    let checked =
        check(&Source::new("field-borrowing", text)).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    lowering::lower(&checked).unwrap_or_else(|e| panic!("{e}\n{text}"));
}
fn rejects(text: &str, reason: &str) {
    let e = check(&Source::new("field-borrowing", text)).unwrap_err();
    assert!(e.message.contains(reason), "{e:?}\n{text}");
}
#[test]
fn direct_fields_are_independent_but_ownership_remains_whole() {
    for body in [
        "let x: &mut i32 = &mut p.x; let y: &mut i32 = &mut p.y; *x = 20; *y = 22; return p.x + p.y;",
        "let x: &i32 = &p.x; p.y = 22; return *x + p.y;",
        "let x: &mut i32 = &mut p.x; let y: &mut i32 = &mut p.y; *x = 20; p.x = 21; *y = 21; return p.x + p.y;",
        "p.x = p.y + 22; return p.x;",
        "let x: &i32 = &p.x; let copy: &i32 = x; let y: &mut i32 = &mut p.y; *y = 22; return *copy + p.y;",
    ] {
        accepts(&format!(
            "{POINT} fn main() -> i32 {{ var p: Point = Point {{ x: 20, y: 0 }}; {body} }}"
        ));
    }
    for (body, reason) in [
        (
            "let x: &i32 = &p.x; p.x = 42; return *x;",
            "conflicting access",
        ),
        (
            "let x: &mut i32 = &mut p.x; let y: &mut i32 = &mut p.x; return *x + *y;",
            "conflicting access",
        ),
        (
            "let x: &i32 = &p.x; drop p; return *x;",
            "conflicting access",
        ),
        (
            "let x: &i32 = &p.x; let q: Point = move p; return *x;",
            "conflicting access",
        ),
        (
            "let x: &i32 = &p.x; p = Point { x: 1, y: 2 }; return *x;",
            "conflicting access",
        ),
        (
            "let x: &mut i32 = &mut p.x; return p.x + *x;",
            "conflicting access",
        ),
        (
            "let x: &i32 = &p.x; let whole: &mut Point = &mut p; return *x;",
            "conflicting access",
        ),
    ] {
        rejects(
            &format!(
                "{POINT} fn main() -> i32 {{ var p: Point = Point {{ x: 20, y: 0 }}; {body} }}"
            ),
            reason,
        );
    }
    for (text, reason) in [
        (
            "fn f() -> unit { let p: Point = Point { x: 1, y: 2 }; p.x = 3; return; }",
            "mutable owner",
        ),
        (
            "fn f() -> unit { var p: Point; p.x = 3; return; }",
            "uninitialized",
        ),
        (
            "fn f() -> unit { var p: Point = Point { x: 1, y: 2 }; drop p; p.x = 3; return; }",
            "destroyed",
        ),
        (
            "fn f() -> unit { var p: Point = Point { x: 1, y: 2 }; let q: Point = move p; let r: &i32 = &p.x; return; }",
            "moved",
        ),
        (
            "fn f(p: &Point) -> unit { let r: &i32 = &p.z; return; }",
            "unknown field",
        ),
        ("drop Point(self) { let r: &i32 = &self.x; }", "receiver"),
    ] {
        rejects(&format!("{POINT} {text}"), reason);
    }
}
#[test]
fn projected_reborrows_retain_ancestors_and_support_siblings() {
    for body in [
        "let x: &mut i32 = &mut parent.x; let y: &mut i32 = &mut (*parent).y; *x = 20; *y = 22; return;",
        "let x: &mut i32 = &mut parent.x; parent.y = 22; *x = 20; return;",
        "let x: &i32 = &parent.x; let old: i32 = parent.x; parent.y = *x; return;",
        "let x: &mut i32 = &mut parent.x; let child: &mut i32 = &mut *x; *child = 20; parent.x = 42; return;",
    ] {
        accepts(&format!(
            "{POINT} fn f(parent: &mut Point) -> unit {{ {body} }}"
        ));
    }
    for body in [
        "let x: &mut i32 = &mut parent.x; parent.x = 42; return *x;",
        "let x: &i32 = &parent.x; parent.x = 42; return *x;",
        "let x: &mut i32 = &mut parent.x; let child: &mut i32 = &mut *x; let q: &mut Point = move parent; return *child;",
    ] {
        assert!(
            check(&Source::new(
                "bad",
                format!("{POINT} fn f(parent: &mut Point) -> i32 {{ {body} }}")
            ))
            .is_err()
        );
    }
    accepts(&format!(
        "{POINT} fn f(parent: &Point) -> i32 {{ let x: &i32 = &(*parent).x; return *x; }}"
    ));
    rejects(
        &format!(
            "{POINT} fn f(parent: &Point) -> unit {{ let x: &mut i32 = &mut parent.x; return; }}"
        ),
        "exclusive reference",
    );
    rejects(
        &format!(
            "{POINT} fn f() -> i32 {{ var p: Point = Point {{ x: 1, y: 2 }}; let parent: &mut Point = &mut p; let x: &i32 = &parent.x; return p.y + *x; }}"
        ),
        "conflicting access",
    );
}

const HELPERS: &str = "
fn pair(x: &mut i32, y: &mut i32) -> unit { *x = 20; *y = 22; return; }
fn update(y: &mut i32) -> i32 { *y = 20; return 22; }
fn identity(x: &mut i32) -> &mut i32 from x { return move x; }
fn view(x: &i32) -> &i32 from x { return x; }
fn get_x(p: &Point) -> &i32 from p.x { return &p.x; }
fn get_x_mut(p: &mut Point) -> &mut i32 from p.x { { let x: &mut i32 = &mut p.x; return move x; } }
fn attenuate(p: &mut Point) -> &i32 from p.x { return &p.x; }
";
#[test]
fn calls_liveness_and_field_protection() {
    for body in [
        "pair(&mut p.x, &mut p.y); return p.x + p.y;",
        "let parent: &mut Point = &mut p; pair(&mut parent.x, &mut parent.y); return p.x + p.y;",
        "let x: &mut i32 = identity(&mut p.x); let y: &mut i32 = identity(&mut p.y); *x = 20; *y = 22; return p.x + p.y;",
        "p.x = update(&mut p.y); return p.x + p.y;",
        "let parent: &mut Point = &mut p; parent.x = update(&mut parent.y); return parent.x + parent.y;",
        "p.x = p.x + 1; let parent: &mut Point = &mut p; parent.y = parent.y + 1; return p.x + p.y;",
        "p.x = update(identity(&mut p.y)); return p.x + p.y;",
        "let x: &i32 = get_x(&p); let old: i32 = *x; p.y = 22; return old + p.y;",
        "let x: &mut i32 = get_x_mut(&mut p); *x = 42; return p.x;",
        "let x: &i32 = attenuate(&mut p); let old: i32 = *x; p.x = 22; return old + p.x;",
        "var r: &i32 = view(&p.x); r = view(&p.y); p.x = 22; return *r + p.x;",
        "var i: i32 = 0; while i < 3 { let x: &mut i32 = &mut p.x; *x = *x + 1; let y: &mut i32 = &mut p.y; *y = *y + 1; i = i + 1; continue; } return p.x + p.y;",
        "let x: &i32; if true { x = &p.x; } else { x = &p.y; } let old: i32 = *x; p.x = 42; return old;",
        "var i: i32 = 0; while i < 2 { let x: &mut i32 = get_x_mut(&mut p); *x = *x + 1; i = i + 1; } return p.x;",
    ] {
        accepts(&format!(
            "{POINT} {HELPERS} fn main() -> i32 {{ var p: Point = Point {{ x: 20, y: 0 }}; {body} }}"
        ));
    }
    for (body, reason) in [
        ("pair(&mut p.x, &mut p.x); return 0;", "conflicting access"),
        (
            "p.x = update(&mut p.x); return p.x;",
            "protected destination",
        ),
        (
            "let parent: &mut Point = &mut p; parent.x = update(&mut parent.x); return parent.x;",
            "protected destination",
        ),
        (
            "p.x = update(get_x_mut(&mut p)); return p.x;",
            "protected destination",
        ),
        (
            "let x: &mut i32 = get_x_mut(&mut p); p.y = 22; return *x;",
            "conflicting access",
        ),
        (
            "let x: &i32 = attenuate(&mut p); return p.y + *x;",
            "conflicting access",
        ),
        (
            "let x: &i32; if true { x = &p.x; } else { x = &p.y; } p.y = 22; return *x;",
            "conflicting access",
        ),
        (
            "let start: i32 = 0; var saved: &i32 = &start; var i: i32 = 0; loop { let local: Point = Point { x: i, y: 0 }; if i == 0 { saved = &local.x; } else { return *saved; } i = i + 1; }",
            "conflicting access",
        ),
        (
            "var other: i32 = 0; var saved: &mut i32 = &mut other; var i: i32 = 0; loop { let x: &mut i32 = get_x_mut(&mut p); if i == 0 { saved = move x; } else { *x = 2; return *saved; } i = i + 1; }",
            "conflicting access",
        ),
    ] {
        rejects(
            &format!(
                "{POINT} {HELPERS} fn main() -> i32 {{ var p: Point = Point {{ x: 20, y: 0 }}; {body} }}"
            ),
            reason,
        );
    }
}
#[test]
fn projected_signatures_exact_regions_and_composition() {
    for text in [
        "fn f(p: &Point) -> &i32 from p.x { return get_x(p); }",
        "fn f(p: &mut Point) -> &mut i32 from p.x { return identity(get_x_mut(move p)); }",
        "fn f(p: &Point, n: i32) -> &i32 from p.x { if n == 0 { return &p.x; } return f(p, n - 1); }",
        "fn f(p: &mut Point, n: i32) -> &mut i32 from p.x { if n == 0 { return &mut p.x; } return g(move p, n - 1); } fn g(p: &mut Point, n: i32) -> &mut i32 from p.x { return f(move p, n); }",
        "fn f(p: &mut Point) -> &i32 from p.x { { let field: &mut i32 = &mut p.x; let child: &i32 = &*field; return child; } }",
        "fn f(p: &Point, other: &i32) -> &i32 from p.x { let ignored: i32 = *other; return &p.x; }",
    ] {
        accepts(&format!("{POINT} {HELPERS} {text}"));
    }
    for (text, reason) in [
        (
            "fn f(p: &Point) -> &i32 from p.x { return &p.y; }",
            "declared origin",
        ),
        (
            "fn f(p: &Point) -> &i32 from p.x { let local: Point = Point { x: 42, y: 0 }; return &local.x; }",
            "declared origin",
        ),
        (
            "fn f(p: &Point, owned: Point) -> &i32 from p.x { return &owned.x; }",
            "declared origin",
        ),
        (
            "fn f(p: &Point, flag: bool) -> &i32 from p.x { let r: &i32; if flag { r = &p.x; } else { r = &p.y; } return r; }",
            "declared origin",
        ),
        (
            "fn f(p: &Point) -> &mut i32 from p.x { loop {} }",
            "exclusive access",
        ),
        (
            "fn f(p: &Point) -> &i64 from p.x { loop {} }",
            "referent must match",
        ),
        (
            "fn f(p: &Point) -> &i32 from p.z { loop {} }",
            "unknown return origin field",
        ),
        (
            "fn f(p: &i32) -> &i32 from p.x { loop {} }",
            "borrowed nominal struct",
        ),
        (
            "fn f(p: Point) -> &i32 from p.x { loop {} }",
            "borrowed nominal struct",
        ),
        (
            "fn f(p: &Point) -> &i32 from p.x.y { loop {} }",
            "borrowed nominal struct",
        ),
        (
            "fn f(p: &Point) -> &i32 from p { return &p.x; }",
            "referent must match",
        ),
        (
            "fn f(p: &Point) -> &i32 from p.y { return get_x(p); }",
            "declared origin",
        ),
    ] {
        rejects(&format!("{POINT} {HELPERS} {text}"), reason);
    }
}

#[test]
fn projected_units_descriptors_and_pending_arguments() {
    accepts(
        "struct Empty { a: unit, b: unit } fn unit() -> unit { return; } fn f(p: &mut Empty) -> unit { let a: &mut unit = &mut p.a; let b: &mut unit = &mut p.b; *a = unit(); *b = unit(); return; }",
    );
    rejects(
        "struct Empty { a: unit, b: unit } fn unit() -> unit { return; } fn f(p: &mut Empty) -> unit { let a: &mut unit = &mut p.a; let b: &mut unit = &mut p.a; *a = unit(); *b = unit(); return; }",
        "conflicting access",
    );
    accepts(&format!(
        "{POINT} {HELPERS} fn f(p: &Point, other: &Point) -> &i32 from p.x {{ let r: &i32 = &p.x; let ignored: i32 = other.y; return r; }} fn main() -> i32 {{ var p: Point = Point {{x:20,y:0}}; var other: Point = Point {{x:0,y:0}}; let x: &i32 = f(&p,&other); other.y = 22; return *x + other.y; }}"
    ));
    for body in [
        "let parent: &mut Point = &mut p; let x: &i32 = &parent.x; drop parent; return *x;",
        "var parent: &mut Point = &mut p; let x: &i32 = &parent.x; parent = &mut other; return *x;",
        "p.x = consume(move p); return p.x;",
        "let parent: &mut Point = &mut p; parent.x = consume_ref(move parent); return p.x;",
        "let parent: &mut Point = &mut p; return pending(&parent.x, consume_ref(move parent));",
        "let x: &i32 = &make().x; return *x;",
    ] {
        let text = format!(
            "{POINT} fn consume(p: Point) -> i32 {{return p.x;}} fn consume_ref(p: &mut Point) -> i32 {{ return p.x; }} fn pending(x: &i32, y: i32) -> i32 {{return *x+y;}} fn make() -> Point {{return Point {{x:0,y:0}};}} fn main() -> i32 {{ var p: Point = Point {{x:0,y:0}}; var other: Point = Point {{x:0,y:0}}; {body} }}"
        );
        assert!(check(&Source::new("bad-field", text)).is_err());
    }
}
#[test]
fn field_rejections_are_source_diagnostics_in_check_cli() {
    use cernic::backend::TemporaryDirectory;
    use std::process::Command;
    let dir = TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    for (index,(body,reason)) in [
        ("let x: &mut i32 = &mut p.x; let y: &mut i32 = &mut p.x; return *x + *y;","conflicting access"),
        ("let parent: &mut Point = &mut p; let x: &mut i32 = &mut parent.x; parent.x = 42; return *x;","conflicting access"),
        ("let parent: &mut Point = &mut p; let x: &i32 = &parent.x; return p.y + *x;","conflicting access"),
        ("let x: &i32 = &p.x; drop p; return *x;","conflicting access"),
        ("p.x = update(&mut p.x); return p.x;","protected destination"),
        ("let parent: &Point = &p; let x: &mut i32 = &mut parent.x; return *x;","exclusive reference"),
        ("let start: i32 = 0; var saved: &i32 = &start; loop { let local: Point = Point {x:42,y:0}; if true { saved = &local.x; } else {return *saved;} }","conflicting access"),
    ].iter().enumerate() {
        let text=format!("{POINT} {HELPERS} fn main() -> i32 {{ var p: Point = Point {{x:20,y:0}}; {body} }}");
        let path=dir.path().join(format!("field-reject-{index}.cernic")); std::fs::write(&path,text).unwrap();
        let output=Command::new(env!("CARGO_BIN_EXE_cernic")).arg("check").arg(path).output().unwrap();
        assert_eq!(output.status.code(),Some(1));let diagnostic=String::from_utf8(output.stderr).unwrap();assert!(diagnostic.contains(reason),"{diagnostic}");assert!(!diagnostic.contains("compiler implementation error"));
    }
    for name in [
        "wrong_projected_return.cernic",
        "local_projected_return.cernic",
    ] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/borrowing")
            .join(name);
        let output = Command::new(env!("CARGO_BIN_EXE_cernic"))
            .arg("check")
            .arg(path)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let diagnostic = String::from_utf8(output.stderr).unwrap();
        assert!(diagnostic.contains("declared origin"), "{diagnostic}");
        assert!(!diagnostic.contains("compiler implementation error"));
    }
}
