use cernic::source::Source;
#[test]
fn invalid_structs_are_source_diagnostics() {
    for text in [
        "struct A {}",
        "struct A { x: i32, x: bool }",
        "struct A { x: A }",
        "struct A { x: i32 } struct A { x: i32 }",
        "struct A { x: i32, y: i32 } fn f() -> A { return A { x: 1 }; }",
        "struct A { x: i32 } fn f() -> A { return A { x: true }; }",
        "struct A { x: i32 } fn f() -> A { return A { x: 1, x: 2 }; }",
        "struct A { x: i32 } fn f() -> A { return A { unknown: 1 }; }",
        "struct A { x: i32 } fn f(a: A) -> i32 { return a.unknown; }",
        "struct A { x: i32 } fn f(a: A) -> A { return a; }",
        "struct A { x: i32 } struct B { x: i32 } fn f() -> A { return B { x: 1 }; }",
    ] {
        assert!(
            cernic::check(&Source::new("invalid", text)).is_err(),
            "{text}"
        );
    }
}
