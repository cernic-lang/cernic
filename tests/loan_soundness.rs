//! Adversarial source cases for possible ancestry and repeated static loans.
use cernic::{backend::TemporaryDirectory, check, lowering, source::Source};
use std::process::Command;

#[test]
fn suspected_source_counterexamples_are_rejected_by_check_cli() {
    let cases = [
        (
            "join_parent_transfer",
            "fn f(flag: bool) -> i32 { var n: i32 = 1; let p: &mut i32 = &mut n; let c: &mut i32 = &mut *p; let q: &mut i32; if flag { q = move p; } else { q = move c; } *q = 2; return *c; }",
            "moved",
        ),
        (
            "possible_parent_write",
            "fn f(flag: bool) -> i32 { var a: i32 = 1; var b: i32 = 2; let p: &mut i32; if flag { p = &mut a; } else { p = &mut b; } let c: &i32 = &*p; *p = 3; return *c; }",
            "conflicting access",
        ),
        (
            "possible_origin_replace",
            "fn f(flag: bool) -> i32 { var a: i32 = 1; var b: i32 = 2; let p: &i32; if flag { p = &a; } else { p = &b; } a = 3; return *p; }",
            "conflicting access",
        ),
        (
            "possible_origin_destroy",
            "fn f(flag: bool) -> i32 { var a: i32 = 1; var b: i32 = 2; let p: &i32; if flag { p = &a; } else { p = &b; } drop b; return *p; }",
            "conflicting access",
        ),
        (
            "repeated_exclusive_borrow",
            "fn f() -> i32 { var n: i32 = 1; var other: i32 = 0; var saved: &mut i32 = &mut other; var i: i32 = 0; loop { let current: &mut i32 = &mut n; if i == 0 { saved = move current; } else { *current = 2; return *saved; } i = i + 1; } }",
            "conflicting access",
        ),
        (
            "repeated_reborrow",
            "fn f() -> i32 { var n: i32 = 1; let p: &mut i32 = &mut n; var other: i32 = 0; var saved: &mut i32 = &mut other; var i: i32 = 0; loop { let c: &mut i32 = &mut *p; if i == 0 { saved = move c; } else { *c = 2; return *saved; } i = i + 1; } }",
            "conflicting access",
        ),
        (
            "reassigned_parent",
            "fn f() -> i32 { var a: i32 = 1; var b: i32 = 2; var p: &mut i32 = &mut a; let c: &i32 = &*p; p = &mut b; return *c; }",
            "parent reference",
        ),
        (
            "shared_child_owner_read",
            "fn f() -> i32 { var a: i32 = 1; let p: &mut i32 = &mut a; let c: &i32 = &*p; let old: i32 = a; return *c + old; }",
            "conflicting access",
        ),
        (
            "nested_ancestor_transfer",
            "fn take(p: &mut i32) -> unit { *p = 2; return; } fn f() -> i32 { var a: i32 = 1; let p: &mut i32 = &mut a; let c: &mut i32 = &mut *p; let d: &i32 = &*c; take(move p); return *d; }",
            "parent reference",
        ),
        (
            "pending_call_child",
            "fn take(p: &i32, q: &mut i32) -> i32 { *q = 2; return *p; } fn f() -> i32 { var a: i32 = 1; let p: &mut i32 = &mut a; return take(&*p, move p); }",
            "parent reference",
        ),
        (
            "pending_call_sibling",
            "fn take(p: &mut i32, q: &mut i32) -> unit { return; } fn f() -> unit { var a: i32 = 1; let p: &mut i32 = &mut a; take(&mut *p, &mut *p); return; }",
            "conflicting access",
        ),
        (
            "copied_descendant",
            "fn take(p: &mut i32) -> unit { return; } fn f() -> i32 { var a: i32 = 1; let p: &mut i32 = &mut a; let c: &i32 = &*p; let copy: &i32 = c; drop c; take(move p); return *copy; }",
            "parent reference",
        ),
        (
            "cyclic_derivation",
            "fn f() -> unit { var a: i32 = 1; var p: &mut i32 = &mut a; loop { p = &mut *p; } }",
            "cyclic derived capability",
        ),
        (
            "protected_reborrow",
            "fn change(p: &mut i32) -> i32 { *p = 2; return 3; } fn f() -> i32 { var a: i32 = 1; let p: &mut i32 = &mut a; *p = change(&mut *p); return a; }",
            "protected",
        ),
        (
            "loop_origin_instance",
            "fn f() -> i32 { let initial: i32 = 0; var saved: &i32 = &initial; var i: i32 = 0; loop { let n: i32 = i; if i == 0 { saved = &n; } else { return *saved; } i = i + 1; } }",
            "conflicting access",
        ),
        (
            "changing_nested_parents",
            "fn f() -> i32 { var a: i32 = 1; var b: i32 = 2; var p: &mut i32 = &mut a; var i: i32 = 0; loop { let c: &mut i32 = &mut *p; let d: &i32 = &*c; if i == 0 { p = &mut b; } let old: i32 = *d; i = i + 1; if i == 2 { return old; } } }",
            "conflicting access",
        ),
        (
            "possible_access_union",
            "fn f(flag: bool) -> i32 { var a: i32 = 1; var b: i32 = 2; let p: &mut i32 = &mut a; var c: &mut i32 = &mut *p; let q: &mut i32; if flag { q = move p; } else { q = move c; c = &mut b; } *q = 3; return *c; }",
            "parent reference",
        ),
    ];
    let dir = TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    for (name, text, reason) in cases {
        let path = dir.path().join(format!("{name}.cernic"));
        std::fs::write(&path, text).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_cernic"))
            .arg("check")
            .arg(&path)
            .output()
            .unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        println!("{name}: status {:?}: {stderr}", output.status.code());
        assert!(
            !output.status.success(),
            "incorrect acceptance: {name}\n{text}"
        );
        assert!(stderr.contains(reason), "{name}: {stderr}");
        assert!(!stderr.contains("compiler implementation error"));
    }
}

#[test]
fn valid_counterparts_preserve_nonlexical_and_branch_dependent_reborrowing() {
    for text in [
        "fn f(flag: bool) -> i32 { var a: i32 = 20; var b: i32 = 22; let p: &mut i32; if flag { p = &mut a; } else { p = &mut b; } let c: &mut i32 = &mut *p; *c = *c + 1; return *p; }",
        "fn f() -> i32 { var a: i32 = 1; var b: i32 = 2; var p: &mut i32 = &mut a; var i: i32 = 0; while i < 2 { let c: &i32 = &*p; let n: i32 = *c; p = &mut b; i = i + 1; } return *p; }",
        "fn f() -> i32 { var a: i32 = 1; var i: i32 = 0; while i < 2 { let p: &mut i32 = &mut a; *p = *p + 1; i = i + 1; } return a; }",
        "fn f() -> i32 { let a: i32 = 42; var saved: &i32 = &a; var i: i32 = 0; while i < 2 { let p: &i32 = &a; let old: i32 = *saved; saved = p; i = i + 1; } return *saved; }",
        "fn f() -> i32 { let a: i32 = 42; let root: &i32 = &a; var saved: &i32 = &*root; var i: i32 = 0; while i < 2 { let p: &i32 = &*root; let old: i32 = *saved; saved = p; i = i + 1; } return *saved; }",
        "fn take(p: &mut i32) -> unit { *p = 42; return; } fn f() -> i32 { var a: i32 = 1; let p: &mut i32 = &mut a; let c: &i32 = &*p; let old: i32 = *c; take(move p); return a; }",
        "fn f() -> i32 { let a: i32 = 42; let p: &i32 = &a; let q: &i32 = p; let c: &i32 = &*q; drop p; return *c; }",
        "fn f() -> i32 { var a: i32 = 1; var b: i32 = 2; var p: &mut i32 = &mut a; var i: i32 = 0; while i < 2 { let c: &mut i32 = &mut *p; let d: &i32 = &*c; let old: i32 = *d; p = &mut b; i = i + 1; } return *p; }",
    ] {
        let checked = check(&Source::new("valid-counterpart", text))
            .unwrap_or_else(|e| panic!("{e:?}\n{text}"));
        lowering::lower(&checked).unwrap();
    }
}
