use cernic::{check, lowering, source::Source};
fn accepts(text: &str) -> cernic::semantic::CheckedProgram {
    let checked =
        check(&Source::new("constant-test", text)).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    lowering::lower(&checked).unwrap_or_else(|e| panic!("{e}\n{text}"));
    checked
}
fn rejects(text: &str, reason: &str) {
    let e = check(&Source::new("constant-test", text)).unwrap_err();
    assert!(
        e.message.contains(reason),
        "{e:?}; expected {reason}\n{text}"
    );
    assert!(!e.message.contains("implementation error"));
    let d = cernic::backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let p = d.path().join("invalid.cernic");
    std::fs::write(&p, text).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_cernic"))
        .arg("check")
        .arg(p)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(reason),
        "{out:?}"
    );
}
#[test]
fn evaluated_array_lengths_canonicalize_before_types_and_capabilities() {
    let p = accepts(
        "copy struct P{x:[i32;2+2]} fn take(a:[i32;8/2])->[i32;(1+1)*2]{return a;} fn f()->u64{let a:[i32;4]=[10,12,8,12];let b:[i32;(2-4)+6]=take(a);let r:&[i32;2*2]=&b;return r.len;}",
    );
    assert_eq!(p.arrays.len(), 1);
    assert_eq!(p.arrays[0].length, 4);
    accepts("fn f()->unit{let a:[[i32;2-2];2+1]=[[],[],[]];let b:[[i32;0];3]=a;return;}");
    accepts(
        "struct Outer{a:[Later;2-1]} copy struct Later{x:i32} fn f()->Outer{return Outer{a:[Later{x:42}]};}",
    );
    for (text, reason) in [
        (
            "fn f()->unit{let a:[i32;2+2]=[1,2];return;}",
            "initializer count",
        ),
        ("struct N{a:[N;2-2]}", "recursive by-value"),
        (
            "fn f(a:[i32;1024*1024])->unit{return;}",
            "array length resource limit",
        ),
        (
            "fn f(a:[i32;1024+1])->unit{return;}",
            "component resource limit",
        ),
        (
            "struct R{x:i32} fn f(a:[R;4-4])->[R;0]{return a;}",
            "non-Copy array",
        ),
        (
            "fn f(a:[i32;2+2])->[i32;3]{return a;}",
            "no implicit conversion",
        ),
        (
            "struct P{x:i32} struct Q{x:i32} fn f(a:[P;2-1])->[Q;1]{return a;}",
            "non-Copy array",
        ),
    ] {
        rejects(text, reason);
    }
}
#[test]
fn required_constants_reject_ineligible_or_invalid_expressions() {
    for (expr, reason) in [
        ("1-2", "negative final"),
        ("true", "integer result"),
        ("8/(3-3)", "division by zero"),
        ("1%0", "remainder by zero"),
        ("(2147483647+1)-1", "addition overflow"),
        ("--2147483648", "negation overflow"),
        ("-2147483648/-1", "division overflow"),
        ("2147483648", "out of range"),
        ("1+true", "integer operands"),
        ("count", "runtime-dependent"),
        ("count()", "function calls"),
        ("move count", "ownership and reference"),
        ("&count", "ownership and reference"),
        ("*count", "ownership and reference"),
        ("count.len", "runtime-dependent"),
        ("[1,2]", "expected array type"),
        ("P{x:1}", "unknown or unsupported type"),
        ("false && count()", "function calls"),
        ("false && 1", "incompatible constant operand"),
        ("false && (1/0==0)", "integer result"),
    ] {
        rejects(
            &format!("fn f()->unit{{let count:i32=4;let a:[i32;{expr}];return;}}"),
            reason,
        );
    }
    rejects("fn f()->unit{return;let a:[i32;1/0];}", "division by zero");
    accepts("fn f()->i32{return 1/0;}");
    accepts("fn f()->unit{let a:[i32;-2147483648%-1]=[];return;}");
}

#[test]
fn evaluated_projections_and_contracts_preserve_canonical_regions() {
    const H: &str = "fn row(a:&mut [[i32;1+1];2])->&mut [i32;2] from a[2-1]{return &mut a[1];} fn first(a:&mut [i32;2])->&mut i32 from a[1-1]{return &mut a[0];} fn get(a:&mut [[i32;2];2])->&mut i32 from a[1][0]{return first(row(move a));} fn update(a:&mut i32)->i32{*a=22;return 20;}";
    for body in [
        "let x:&mut i32=&mut a[2-1][0+0];let y:&mut i32=&mut a[1][2-1];*x=20;*y=22;return a[1][0]+a[1][1];",
        "a[2-1][0+0]=update(&mut a[1][2-1]);return a[1][0]+a[1][1];",
        "let r:&mut i32=get(&mut a);*r=20;let b:[i32;2]=a[2-1];return b[0]+b[1];",
        "let p:&mut [[i32;2];2]=&mut a;let r:&mut [i32;2]=&mut p[0+0];let b:[i32;2]=p[2-1];r[0]=1;return b[0]+b[1];",
        "let p:&i32;if true{p=&a[0+0][1-1];}else{p=&a[2-1][2-1];}return *p;",
        "var i:i32=0;while i<2{let p:&mut i32=get(&mut a);*p=*p+1;i=i+1;}return a[2-1][0];",
    ] {
        accepts(&format!(
            "{H} fn f()->i32{{var a:[[i32;2];2]=[[20,22],[20,22]];{body}}}"
        ));
    }
    for (body, reason) in [
        (
            "let x:&mut i32=&mut a[1+0][0];let y:&mut i32=&mut a[1][1-1];*x=1;*y=2;return 0;",
            "conflicting access",
        ),
        (
            "a[1+0][0]=update(&mut a[1][1-1]);return 0;",
            "protected destination",
        ),
        (
            "let p:&mut [[i32;2];2]=&mut a;let r:&i32=&p[1][0];let b:[i32;2]=a[1-1];return *r+b[0];",
            "conflicting access",
        ),
        (
            "let r:&mut i32=&mut a[1][0];let b:[i32;2]=a[2-1];*r=1;return b[0];",
            "conflicting access",
        ),
        ("let b:[i32;2]=move a[1+0];return 0;", "whole"),
        ("a[1+0]=[1,2];return 0;", "replacement"),
    ] {
        rejects(
            &format!("{H} fn f()->i32{{var a:[[i32;2];2]=[[20,22],[20,22]];{body}}}"),
            reason,
        );
    }
    accepts("fn f(a:&[i32;2+2])->&i32 from a[1+1]{return &a[4/2];}");
    accepts(
        "fn f(a:&[i32;2],n:i32)->&i32 from a[2-1]{if n==0{return &a[1];}return g(a,n-1);} fn g(a:&[i32;2],n:i32)->&i32 from a[1]{return f(a,n);}",
    );
    rejects(
        "fn f(a:&[i32;4])->&i32 from a[1+1]{return &a[3];}",
        "declared origin",
    );
    for (index, reason) in [
        ("2+2", "out of bounds"),
        ("1-2", "negative final"),
        ("true", "integer result"),
        ("n+1", "runtime-dependent"),
        ("1/0", "division by zero"),
    ] {
        rejects(
            &format!("fn f(a:&[i32;4],n:i32)->&i32 from a[{index}]{{loop{{}}}}"),
            reason,
        );
        let read = format!("fn f(a:&[i32;4],n:i32)->i32{{return a[{index}];}}");
        if index == "n+1" {
            accepts(&read);
        } else {
            rejects(&read, reason);
        }
    }
    rejects("fn f(a:&[i32;1-1])->i32{return a[0+0];}", "out of bounds");
    accepts("fn f(a:&[i32;2])->i32{return a[a.len-1];}");
    rejects(
        "fn f()->i32{let outer:[i32;1]=[0];var r:&i32=&outer[0];loop{let a:[i32;2-1]=[42];if true{r=&a[1-1];}else{return *r;}}}",
        "conflicting access",
    );
    let p = accepts("fn f(a:&[i32;2+2])->&i32 from a[1+1]{return &a[4/2];}");
    assert_eq!(
        p.signatures[0].borrowed_return.unwrap().field,
        cernic::aggregate::ProjectionPath::index(2)
    );
    let ir = lowering::lower(&p).unwrap();
    let text = ir.to_string();
    assert!(text.contains("[2]"));
    assert!(!text.contains("Binary"));
}

fn balanced(depth: usize) -> String {
    if depth == 0 {
        "0".into()
    } else {
        let child = balanced(depth - 1);
        format!("({child}+{child})")
    }
}
#[test]
fn required_parsing_and_compilation_work_are_bounded() {
    let small = balanced(10);
    accepts(&format!("fn f(a:[i32;{small}])->unit{{return;}}"));
    for expression in [
        format!("{}0{}", "(".repeat(140), ")".repeat(140)),
        format!("{}0", "-".repeat(140)),
        std::iter::repeat_n("0", 150).collect::<Vec<_>>().join("+"),
        format!("{}0{}{}", "(".repeat(95), ")".repeat(95), "+0".repeat(45)),
        balanced(11),
        format!("false && ({} == 0)", balanced(11)),
    ] {
        let text = format!("fn f(a:[i32;{expression}])->unit{{return;}}");
        let error = check(&Source::new("limit", &text)).unwrap_err();
        assert!(error.message.contains("limit"), "{error:?}");
        let d = cernic::backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
        let p = d.path().join("limit.cernic");
        std::fs::write(&p, &text).unwrap();
        for command in ["check", "ast"] {
            let out = std::process::Command::new(env!("CARGO_BIN_EXE_cernic"))
                .arg(command)
                .arg(&p)
                .output()
                .unwrap();
            assert_eq!(
                out.status.code(),
                Some(1),
                "{command}: {} chars {}: {out:?}",
                expression.len(),
                &expression[..expression.len().min(70)]
            );
            assert!(String::from_utf8_lossy(&out.stderr).contains("limit"));
        }
    }
    for text in [
        format!(
            "fn f(a:[i32;{}])->unit{{return;}}",
            std::iter::repeat_n("0", 126).collect::<Vec<_>>().join("+")
        ),
        format!(
            "fn f()->unit{{{}let a:[i32;{}0{}];{}return;}}",
            "{".repeat(25),
            "(".repeat(25),
            ")".repeat(25),
            "}".repeat(25)
        ),
    ] {
        accepts(&text);
        let d = cernic::backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
        let p = d.path().join("near-limit.cernic");
        std::fs::write(&p, text).unwrap();
        for command in ["check", "ast"] {
            let out = std::process::Command::new(env!("CARGO_BIN_EXE_cernic"))
                .arg(command)
                .arg(&p)
                .output()
                .unwrap();
            assert!(out.status.success(), "{command}: {out:?}");
        }
    }
    let compile = |count: usize| {
        (0..count)
            .map(|i| format!("fn f{i}(a:[i32;{small}])->unit{{return;}} "))
            .collect::<String>()
    };
    accepts(&compile(42));
    rejects(&compile(43), "cumulative required constant work");
    rejects(
        &format!("fn f(a:[i32;{}])->unit{{return;}}", "9".repeat(10000)),
        "out of range",
    );
    rejects("fn f(a:[i32;1+])->unit{return;}", "expected expression");
    let mut ty = "i32".to_string();
    for _ in 0..70 {
        ty = format!("[{ty};1-1]");
    }
    rejects(
        &format!("fn f(a:{ty})->unit{{return;}}"),
        "nesting resource limit",
    );
    let mut mixed = format!("[i32;{}1{}]", "(".repeat(60), ")".repeat(60));
    for _ in 0..60 {
        mixed = format!("[{mixed};0]");
    }
    rejects(
        &format!(
            "fn f()->unit{{{}let a:{mixed};{}return;}}",
            "{".repeat(60),
            "}".repeat(60)
        ),
        "limit",
    );
    rejects(
        &format!(
            "fn f(a:[i32;{}0{}])->unit{{return;}}",
            "call(".repeat(100),
            ")".repeat(100)
        ),
        "limit",
    );
    accepts("fn f(a:[i32;2+2])->unit{return;}");
}
