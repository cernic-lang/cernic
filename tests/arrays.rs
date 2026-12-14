use cernic::{check, lowering, source::Source};
fn accepts(text: &str) {
    let checked =
        check(&Source::new("array-test", text)).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    lowering::lower(&checked).unwrap_or_else(|e| panic!("{e}\n{text}"));
}
fn rejects(text: &str, reason: &str) {
    let error = check(&Source::new("array-test", text)).unwrap_err();
    assert!(
        error.message.contains(reason),
        "{error:?}; expected {reason}\n{text}"
    );
    assert!(!error.message.contains("implementation error"), "{error:?}");
    let directory = cernic::backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = directory.path().join("array-invalid.cernic");
    std::fs::write(&path, text).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_cernic"))
        .arg("check")
        .arg(&path)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(reason),
        "{output:?}"
    );
}
#[test]
fn array_types_construction_ownership_and_primitive_access() {
    rejects(
        "struct P{x:i32} struct Q{x:i32} fn f()->unit{let a:[P;1]=[Q{x:1}];return;}",
        "incompatible array initializer",
    );
    rejects(
        "fn f()->unit{let a:[i32;0]=[];let b:[bool;0]=move a;return;}",
        "no implicit conversion",
    );
    rejects(
        "fn f()->unit{let a:[i32;1]=[1];let b:[[i32;1];2]=[move a,move a];return;}",
        "moved",
    );
    rejects(
        "struct P{x:i32} fn f()->unit{let a:[P;1]=[P{x:1}];let r:&[P;1]=&a;let b:[P;1]=*r;return;}",
        "non-Copy array through a reference",
    );
    rejects(
        "struct O{items:[i32;1]} drop O(self){self.items[0]=2;}",
        "receiver",
    );
    rejects(
        "struct O{items:[i32;1]} drop O(self){let r:&i32=&self.items[0];}",
        "receiver",
    );

    for text in [
        "fn f()->i32{let a:[i32;2]=[20,22,];return a[0]+a[1];}",
        "fn f()->i32{var a:[[i32;2];2]=[[10,12],[8,12]];a[0][0]=20;return a[0][0]+a[0][1]+a[1][0]+a[1][1];}",
        "struct O{a:[P;2]} struct P{x:i32} fn f()->i32{let p:P=P{x:20};let o:O=O{a:[move p,P{x:22}]};return o.a[0].x+o.a[1].x;}",
        "fn take(a:[i64;2])->[i64;2]{return move a;} fn f()->i32{var a:[i64;2]=take([20,22]);let b:[i64;2]=move a;a=[1,2];drop b;return 42;}",
        "fn empty(a:[i32;0])->[i32;0]{return move a;} fn f()->unit{let a:[i32;0]=empty([]);let b:[i32;0]=move a;drop b;return;}",
        "fn f()->unit{var a:[[i32;0];3]=[[],[],[]];let p:&mut [i32;0]=&mut a[0];let q:&mut [i32;0]=&mut a[1];drop p;drop q;return;}",
    ] {
        accepts(text);
    }
    for (text, reason) in [
        (
            "fn f()->unit{let a:[i32;2]=[1];return;}",
            "initializer count",
        ),
        (
            "fn f()->unit{let a:[i32;0]=[1];return;}",
            "initializer count",
        ),
        (
            "fn f()->unit{let a:[i32;1]=[true];return;}",
            "incompatible array initializer",
        ),
        (
            "struct P{x:i32} fn f()->unit{let a:[P;2]=[P{x:1},P{x:2}];let b:[P;2]=a;return;}",
            "non-Copy array",
        ),
        (
            "struct P{x:i32} fn f()->unit{let a:[P;0]=[];let b:[P;0]=a;return;}",
            "non-Copy array",
        ),
        (
            "fn f()->unit{let a:[i32;2]=[1,2];let b:[i64;2]=move a;return;}",
            "no implicit conversion",
        ),
        (
            "fn f()->unit{let a:[i32;2]=[1,2];let b:[i32;1]=move a;return;}",
            "no implicit conversion",
        ),
        (
            "fn f()->i32{let a:[i32;1]=[1];let b:[i32;1]=move a;return a[0];}",
            "moved",
        ),
        (
            "fn f()->unit{var a:[i32;1];a[0]=1;return;}",
            "uninitialized",
        ),
        (
            "fn f()->unit{let a:[i32;1]=[1];a[0]=2;return;}",
            "mutable owner",
        ),
        (
            "fn f()->i32{let a:[i32;1]=[1];return a[1];}",
            "out of bounds",
        ),
        (
            "fn f()->i32{let a:[i32;0]=[];return a[0];}",
            "out of bounds",
        ),
        ("fn f()->i32{let a:i32=1;return a[0];}", "requires an array"),
        (
            "struct P{x:i32} fn f(p:P)->i32{return p[0];}",
            "requires an array",
        ),
        (
            "fn f()->i32{let a:[i32;1]=[1];return a.x;}",
            "requires a struct",
        ),
        (
            "struct P{x:i32} fn f()->unit{var a:[P;1]=[P{x:1}];let p:P=a[0];return;}",
            "extraction",
        ),
        (
            "fn f()->unit{let a:[[i32;1];1]=[[1]];let b:[i32;1]=move a[0];return;}",
            "whole",
        ),
        (
            "fn f()->unit{let a:[[i32;1];1]=[[1]];drop a[0];return;}",
            "whole",
        ),
        (
            "fn f()->unit{var a:[[i32;1];1]=[[1]];a[0]=[2];return;}",
            "aggregate-field replacement",
        ),
    ] {
        rejects(text, reason);
    }
}
#[test]
fn array_dependency_and_resource_limits_include_empty_types() {
    for text in [
        "struct N{a:[N;1]}",
        "struct N{a:[N;0]}",
        "struct A{a:[B;0]} struct B{a:A}",
    ] {
        rejects(text, "recursive by-value");
    }
    for text in ["fn f(a:[&i32;0])->unit{return;}", "struct A{a:[&i32;1]}"] {
        rejects(text, "reference fields or array elements");
    }
    rejects(
        "fn f(a:[i32;1025])->unit{return;}",
        "component resource limit",
    );
    rejects(
        "fn f(a:[[i32;0];4096])->unit{return;}",
        "array length resource limit",
    );
    accepts("fn f(a:[[i32;0];4095])->unit{return;}");
    let params = (0..1024)
        .map(|i| format!("a{i}:[i32;0]"))
        .collect::<Vec<_>>()
        .join(",");
    rejects(
        &format!("fn f({params})->unit{{return;}}"),
        "function component resource limit",
    );
    for ty in [
        "[i32;-1]",
        "[i32;n]",
        "[i32;1+1]",
        "[i32;999999999999999999999999999999999999999]",
    ] {
        assert!(
            check(&Source::new(
                "invalid",
                format!("fn f(a:{ty})->unit{{return;}}")
            ))
            .is_err()
        );
    }
    for index in ["-1", "n", "0+0", "99999999999999999999999999999999999999"] {
        assert!(
            check(&Source::new(
                "invalid",
                format!("fn f(a:&[i32;1])->i32{{return a[{index}];}}")
            ))
            .is_err()
        );
    }
}
#[test]
fn length_queries_follow_selected_type_only_boundary() {
    for body in [
        "let a:[i32;2];return a.len;",
        "let a:[i32;2]=[1,2];let b:[i32;2]=move a;return a.len;",
        "let a:[i32;2]=[1,2];drop a;return a.len;",
        "var a:[i32;2]=[1,2];let r:&mut [i32;2]=&mut a;a[0]=3;drop a;return r.len;",
        "let a:[i32;0]=[];let r:&[i32;0]=&a;return r.len;",
    ] {
        accepts(&format!("fn f()->u64{{{body}}}"));
    }
    accepts("struct S{len:i32} fn f(s:S)->i32{return s.len;}");
    for (body, reason) in [
        (
            "let r:&[i32;2];return r.len;",
            "initialized reference descriptor",
        ),
        (
            "var a:[i32;2]=[1,2];let r:&mut [i32;2]=&mut a;let q:&mut [i32;2]=move r;return r.len;",
            "initialized reference descriptor",
        ),
        (
            "let a:[i32;2]=[1,2];let r:&[i32;2]=&a;drop r;return r.len;",
            "initialized reference descriptor",
        ),
        (
            "let a:[[i32;2];1]=[[1,2]];return a[0].len;",
            "requires a struct",
        ),
        ("let a:[i32;1]=[1];a.len=2;return 0;", "requires a struct"),
        (
            "let a:[i32;1]=[1];let r:&u64=&a.len;return 0;",
            "requires a struct",
        ),
    ] {
        rejects(&format!("fn f()->u64{{{body}}}"), reason);
    }
    rejects(
        "struct S{a:[i32;2]} fn f(s:S)->u64{return s.a.len;}",
        "requires a struct",
    );
    rejects(
        "fn make()->[i32;1]{return [1];} fn f()->u64{return make().len;}",
        "local or parameter",
    );
}
const TYPES: &str = "struct P{x:i32,y:i32} struct O{points:[P;2],rows:[[i32;2];2]}";
const INIT: &str = "var o:O=O{points:[P{x:20,y:22},P{x:8,y:12}],rows:[[20,22],[8,12]]};";
const HELPERS: &str = "fn update(p:&mut i32)->i32{*p=20;return 22;} fn pair(a:&mut i32,b:&mut i32)->unit{*a=20;*b=22;return;} fn row(o:&mut O)->&mut [i32;2] from o.rows[0]{return &mut o.rows[0];} fn first(a:&mut [i32;2])->&mut i32 from a[0]{return &mut a[0];} fn composed(o:&mut O)->&mut i32 from o.rows[0][0]{return first(row(move o));} fn view(o:&O)->&i32 from o.points[1].x {return &o.points[1].x;} fn identity(a:&mut i32)->&mut i32 from a{return move a;} fn recur(o:&mut O,n:i32)->&mut i32 from o.points[0].x {if n==0{return &mut o.points[0].x;}return recur(move o,n-1);}";
#[test]
fn indexed_regions_calls_and_protection() {
    accepts(
        "fn unit()->unit{return;} fn f()->unit{var a:[unit;2]=[unit(),unit()];let x:&mut unit=&mut a[0];let y:&mut unit=&mut a[1];*x=unit();*y=unit();return;}",
    );
    rejects(
        "fn unit()->unit{return;} fn f()->unit{var a:[unit;2]=[unit(),unit()];let x:&mut unit=&mut a[0];let y:&mut unit=&mut a[0];*x=unit();*y=unit();return;}",
        "conflicting access",
    );
    rejects(
        "fn f()->unit{var a:[[i32;0];2]=[[],[]];let x:&mut [i32;0]=&mut a[0];let y:&mut [i32;0]=&mut a[0];drop x;drop y;return;}",
        "conflicting access",
    );

    for body in [
        "let a:&mut P=&mut o.points[0];let b:&mut P=&mut o.points[1];a.x=20;b.x=22;return a.x+b.x;",
        "let parent:&mut O=&mut o;let rows:&mut [[i32;2];2]=&mut parent.rows;let row:&mut [i32;2]=&mut rows[0];let x:&mut i32=&mut row[0];rows[1][0]=22;row[1]=20;*x=22;return rows[0][0]+rows[0][1];",
        "let a:&mut i32=&mut o.rows[0][0];let b:&mut i32=&mut o.rows[0][1];*a=20;o.rows[0][0]=21;*b=21;return o.rows[0][0]+o.rows[0][1];",
        "pair(&mut o.rows[0][0],&mut o.rows[1][0]);return o.rows[0][0]+o.rows[1][0];",
        "o.points[0].x=update(&mut o.points[1].x);return o.points[0].x+o.points[1].x;",
        "let p:&mut [P;2]=&mut o.points;p[0].x=update(&mut p[1].x);return p[0].x+p[1].x;",
        "let r:&mut i32=identity(composed(&mut o));*r=42;return o.rows[0][0];",
        "let r:&mut i32=recur(&mut o,2);*r=42;return o.points[0].x;",
        "let r:&i32;if true{r=&o.rows[0][0];}else{r=&o.rows[1][0];}return *r;",
        "var i:i32=0;while i<2{let r:&mut i32=composed(&mut o);*r=*r+1;i=i+1;continue;}return o.rows[0][0];",
        "let p:&mut O=&mut o;let r:&mut i32=&mut (*p).rows[0][0];*r=42;return o.rows[0][0];",
    ] {
        accepts(&format!("{TYPES} {HELPERS} fn f()->i32{{{INIT}{body}}}"));
    }
    for (body, reason) in [
        (
            "let a:&mut P=&mut o.points[0];let x:&mut i32=&mut o.points[0].x;return a.x+*x;",
            "conflicting access",
        ),
        (
            "let parent:&mut O=&mut o;let r:&i32=&parent.rows[0][0];return o.points[1].x+*r;",
            "conflicting access",
        ),
        (
            "let parent:&mut [P;2]=&mut o.points;let child:&P=&parent[0];let moved:&mut [P;2]=move parent;return child.x;",
            "parent reference",
        ),
        (
            "let r:&i32=&o.rows[0][0];drop o;return *r;",
            "conflicting access",
        ),
        (
            "o.rows[0][0]=update(identity(&mut o.rows[0][0]));return 0;",
            "protected destination",
        ),
        (
            "o.rows[0][0]=update(composed(&mut o));return 0;",
            "protected destination",
        ),
        (
            "let r:&i32;if true{r=&o.points[0].x;}else{r=&o.points[1].x;}o.points[1].x=1;return *r;",
            "conflicting access",
        ),
        (
            "let p:&[P;2]=&o.points;let r:&mut P=&mut p[0];return r.x;",
            "exclusive reference",
        ),
        (
            "pair(&mut o.rows[0][0],&mut o.rows[0][0]);return 0;",
            "conflicting access",
        ),
        (
            "let n:i32=0;var saved:&i32=&n;loop{let a:[i32;1]=[1];if true{saved=&a[0];}else{return *saved;}}",
            "conflicting access",
        ),
    ] {
        rejects(
            &format!("{TYPES} {HELPERS} fn f()->i32{{{INIT}{body}}}"),
            reason,
        );
    }
}
#[test]
fn indexed_return_contracts_require_exact_paths_and_capabilities() {
    for f in [
        "fn f(o:&mut O)->&mut [i32;2] from o.rows[0]{return row(move o);}",
        "fn f(o:&mut O)->&mut i32 from o.rows[0][0]{return composed(move o);}",
        "fn f(o:&mut O)->&i32 from o.rows[0][0]{{let p:&mut [i32;2]=&mut o.rows[0];let r:&i32=&p[0];return r;}}",
        "fn f(a:&[i32;0])->&[i32;0] from a{return a;}",
    ] {
        accepts(&format!("{TYPES}{HELPERS}{f}"));
    }
    for (f, reason) in [
        (
            "fn f(o:&O)->&i32 from o.points[0].x{return view(o);}",
            "declared origin",
        ),
        (
            "fn f(a:&[i32;2])->&i32 from a[0]{return &a[1];}",
            "declared origin",
        ),
        ("fn f(a:&[i32;0])->&i32 from a[0]{loop{}}", "out of bounds"),
        (
            "fn f(a:[i32;2])->&i32 from a[0]{loop{}}",
            "borrowed nominal",
        ),
        (
            "fn f(a:&[i32;2])->&mut i32 from a[0]{loop{}}",
            "exclusive access",
        ),
        (
            "fn f(a:&[i32;2])->&i64 from a[0]{loop{}}",
            "referent must match",
        ),
        (
            "fn f(o:&O)->&[i32;1] from o.rows[0]{loop{}}",
            "referent must match",
        ),
    ] {
        rejects(&format!("{TYPES}{HELPERS}{f}"), reason);
    }
}
