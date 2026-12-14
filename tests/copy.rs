use cernic::{check, lowering, source::Source};
fn accepts(text: &str) {
    let checked =
        check(&Source::new("copy-test", text)).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    lowering::lower(&checked).unwrap_or_else(|e| panic!("{e}\n{text}"));
}
fn rejects(text: &str, reason: &str) {
    let error = check(&Source::new("copy-test", text)).unwrap_err();
    assert!(
        error.message.contains(reason),
        "{error:?}; expected {reason}\n{text}"
    );
    assert!(!error.message.contains("implementation error"), "{error:?}");
    let directory = cernic::backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = directory.path().join("invalid-copy.cernic");
    std::fs::write(&path, text).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_cernic"))
        .arg("check")
        .arg(path)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(reason),
        "{output:?}"
    );
}
#[test]
fn nominal_capability_declarations_are_checked_recursively() {
    for text in [
        "copy struct A{x:i32} fn copy(copy:i32)->i32{return copy;}",
        "copy struct A{x:[B;2]} copy struct B{x:i64}",
        "copy struct A{x:[[unit;0];2]}",
        "struct R{x:i32} drop R(self){} struct C{x:[R;0]}",
    ] {
        accepts(text);
    }
    for (text, reason) in [
        ("copy struct A{x:i32} drop A(self){}", "custom destructor"),
        ("drop A(self){} copy struct A{x:i32}", "custom destructor"),
        ("copy struct A{x:B} struct B{x:i32}", "non-Copy field 'x'"),
        (
            "copy struct A{x:[B;0]} struct B{x:i32}",
            "non-Copy field 'x'",
        ),
        (
            "copy struct A{x:[B;2]} struct B{x:i32} drop B(self){}",
            "non-Copy field 'x'",
        ),
        ("copy struct A{x:[A;0]}", "recursive by-value"),
    ] {
        rejects(text, reason);
    }
}

#[test]
fn aggregate_copy_reads_preserve_whole_owner_state() {
    for body in [
        "let a:[i32;2]=[20,22];var b:[i32;2]=a;b[0]=1;return a[0]+a[1];",
        "let a:[i32;0]=[];let b:[i32;0]=a;let c:[i32;0]=a;return 42;",
        "let a:[[i32;2];2]=[[20,22],[1,2]];let b:[i32;2]=a[0];return b[0]+b[1];",
        "var a:[i32;2];a=[20,22];a=a;let b:[i32;2]=move a;a=b;drop b;return a[0]+a[1];",
        "let a:[i32;2]=[20,22];let b:[[i32;2];2]=[a,a];return b[0][0]+b[1][1];",
        "let a:[i32;2];if true{a=[20,22];}else{a=[10,12];}let b:[i32;2]=a;return b[0]+b[1];",
    ] {
        accepts(&format!("fn f()->i32{{{body}}}"));
    }
    accepts(
        "copy struct P{x:i32} struct C{p:P,a:[i32;2]} fn f(c:C)->P{let p:P=c.p;let a:[i32;2]=c.a;return p;}",
    );
    accepts(
        "fn f(a:[i32;2])->[i32;2]{return a;} fn g()->i32{let a:[i32;2]=[20,22];let b:[i32;2]=f(a);return a[0]+b[1];}",
    );
    for (body, reason) in [
        ("let a:[i32;2];let b:[i32;2]=a;return 0;", "uninitialized"),
        (
            "let a:[i32;2]=[1,2];let b:[i32;2]=move a;let c:[i32;2]=a;return 0;",
            "moved",
        ),
        (
            "let a:[i32;2]=[1,2];drop a;let b:[i32;2]=a;return 0;",
            "destroyed",
        ),
        ("var a:[i32;2]=[1,2];a=move a;return 0;", "protected"),
        (
            "let a:[[i32;1];1]=[[1]];let b:[i32;1]=move a[0];return 0;",
            "whole",
        ),
        ("var a:[[i32;1];1]=[[1]];a[0]=[2];return 0;", "replacement"),
        ("let a:[[i32;1];1]=[[1]];drop a[0];return 0;", "whole"),
    ] {
        rejects(&format!("fn f()->i32{{{body}}}"), reason);
    }
    rejects(
        "struct P{x:i32} fn f(a:[P;0])->[P;0]{return a;}",
        "non-Copy array",
    );
    rejects(
        "struct P{x:i32} fn f(a:[P;1])->P{return a[0];}",
        "non-Copy aggregate",
    );
    rejects("struct P{x:i32} fn f(a:P)->P{return a;}", "non-Copy owner");
    rejects(
        "struct R{x:[i32;2]} drop R(self){let a:[i32;2]=self.x;}",
        "restricted receiver",
    );
}

#[test]
fn aggregate_copies_require_region_authority_and_descriptor_liveness() {
    for body in [
        "let r:&[[i32;2];2]=&a;let b:[[i32;2];2]=a;let c:[[i32;2];2]=*r;drop a;return b[0][0]+c[0][1];",
        "let r:&mut [[i32;2];2]=&mut a;let b:[[i32;2];2]=*r;r[0][0]=1;return b[0][0]+b[0][1];",
        "let r:&mut [i32;2]=&mut a[1];let b:[i32;2]=a[0];r[0]=1;return b[0]+b[1];",
        "let p:&mut [[i32;2];2]=&mut a;let r:&mut [i32;2]=&mut p[1];let b:[i32;2]=p[0];r[0]=1;return b[0]+b[1];",
        "let p:&mut [[i32;2];2]=&mut a;let r:&[i32;2]=&p[0];let b:[i32;2]=p[0];let c:[i32;2]=*r;return b[0]+c[1];",
        "let r:&[i32;2];if true{r=&a[0];}else{r=&a[1];}let b:[i32;2]=*r;drop a;return b[0]+b[1];",
        "var i:i32=0;while i<2{let r:&mut [i32;2]=&mut a[0];let b:[i32;2]=*r;r[0]=b[0];i=i+1;}return a[0][0]+a[0][1];",
    ] {
        accepts(&format!(
            "fn f()->i32{{var a:[[i32;2];2]=[[20,22],[1,2]];{body}}}"
        ));
    }
    accepts(
        "fn row(a:&mut [[i32;2];2])->&mut [i32;2] from a[1]{return &mut a[1];} fn f()->i32{var a:[[i32;2];2]=[[1,2],[20,22]];let r:&mut [i32;2]=row(&mut a);let b:[i32;2]=*r;drop a;return b[0]+b[1];}",
    );
    for (body, reason) in [
        (
            "let r:&mut i32=&mut a[0][0];let b:[[i32;2];2]=a;*r=1;return 0;",
            "conflicting access",
        ),
        (
            "let r:&mut i32=&mut a[0][0];let b:[i32;2]=a[0];*r=1;return 0;",
            "conflicting access",
        ),
        (
            "let p:&mut [[i32;2];2]=&mut a;let r:&mut i32=&mut p[0][0];let b:[i32;2]=p[0];*r=1;return 0;",
            "conflicting access",
        ),
        (
            "let p:&mut [[i32;2];2]=&mut a;let r:&[i32;2]=&p[0];let b:[i32;2]=a[1];let c:[i32;2]=*r;return 0;",
            "conflicting access",
        ),
        (
            "let r:&[i32;2]=&a[0];drop a;let b:[i32;2]=*r;return 0;",
            "conflicting access",
        ),
        ("let r:&[i32;2];let b:[i32;2]=*r;return 0;", "uninitialized"),
        (
            "let r:&mut [i32;2]=&mut a[0];let q:&mut [i32;2]=move r;let b:[i32;2]=*r;return 0;",
            "moved",
        ),
        (
            "let r:&[i32;2]=&a[0];drop r;let b:[i32;2]=*r;return 0;",
            "destroyed",
        ),
        (
            "let r:&mut [i32;2]=&mut a[0];let q:&mut [i32;2]=r;return 0;",
            "non-Copy owner",
        ),
        (
            "let r:&mut [i32;2]=&mut a[0];*r=[1,2];return 0;",
            "whole-aggregate replacement",
        ),
    ] {
        rejects(
            &format!("fn f()->i32{{var a:[[i32;2];2]=[[20,22],[1,2]];{body}}}"),
            reason,
        );
    }
    rejects(
        "struct P{x:i32} fn f(r:&P)->P{return *r;}",
        "non-Copy owner through a reference",
    );
    rejects(
        "fn f()->unit{var a:[[i32;0];2]=[[],[]];let r:&mut [i32;0]=&mut a[0];let b:[i32;0]=a[0];drop r;return;}",
        "conflicting access",
    );
    accepts(
        "fn f()->unit{var a:[[i32;0];2]=[[],[]];let r:&mut [i32;0]=&mut a[0];let b:[i32;0]=a[1];drop r;return;}",
    );
}

#[test]
fn copy_preserves_protection_scope_and_repeated_call_restrictions() {
    accepts(
        "fn sum(a:[i32;2])->i32{return a[0]+a[1];} fn f()->i32{var a:[[i32;2];2]=[[1,2],[20,22]];a[0][0]=sum(a[1]);return a[0][0];}",
    );
    accepts(
        "fn row(a:&mut [[i32;2];2])->&mut [i32;2] from a[0]{return &mut a[0];} fn f()->i32{var a:[[i32;2];2]=[[20,22],[1,2]];var i:i32=0;while i<2{let r:&mut [i32;2]=row(&mut a);let b:[i32;2]=*r;r[0]=b[0];i=i+1;}return a[0][0]+a[0][1];}",
    );
    rejects(
        "fn consume(a:[[i32;2];2])->i32{return a[0][0];} fn f()->i32{var a:[[i32;2];2]=[[1,2],[3,4]];a[0][0]=consume(move a);return 0;}",
        "protected",
    );
    rejects(
        "fn f()->i32{let outer:[i32;1]=[0];var saved:&[i32;1]=&outer;loop{let a:[i32;1]=[42];if true{saved=&a;}else{let b:[i32;1]=*saved;return b[0];}}}",
        "conflicting access",
    );
    rejects(
        "copy struct P{x:i32} copy struct Q{x:i32} fn f(p:P)->Q{return p;}",
        "no implicit conversion",
    );
    rejects(
        "copy struct P{x:i32} fn f()->unit{let a:P=P{x:1};let b:P=move a;a=P{x:2};return;}",
        "immutable",
    );
}
