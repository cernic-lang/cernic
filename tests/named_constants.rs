use cernic::{
    check,
    const_eval::ConstValue,
    lowering,
    semantic::{CheckedProgram, Resolution},
    source::Source,
};
fn accepts(text: &str) -> CheckedProgram {
    let p = check(&Source::new("named.cernic", text)).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    lowering::lower(&p).unwrap();
    p
}
fn rejects(text: &str, reason: &str) {
    let e = check(&Source::new("named.cernic", text)).unwrap_err();
    assert!(
        e.message.contains(reason),
        "{e:?}; expected {reason}\n{text}"
    );
    assert!(e.span.end <= text.len());
    let dir = cernic::backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("invalid.cernic");
    std::fs::write(&path, text).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_cernic"))
        .arg("check")
        .arg(path)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(reason),
        "{out:?}"
    );
}
#[test]
fn declarations_materialize_typed_values_without_places() {
    let p = accepts(
        "const A:i32=42; fn f()->i32{return A;} const B:i64=A; struct A{x:i32} const C:u32=4294967295; const D:u64=C; const yes:bool=true; const_assert(yes);",
    );
    assert_eq!(
        p.constants.iter().map(|c| c.value).collect::<Vec<_>>(),
        vec![
            ConstValue::I32(42),
            ConstValue::I64(42),
            ConstValue::U32(u32::MAX),
            ConstValue::U64(u32::MAX.into()),
            ConstValue::Bool(true)
        ]
    );
    assert!(p.functions[0].locals.is_empty());
    assert!(
        p.functions[0]
            .uses
            .iter()
            .any(|u| u.target == Resolution::Constant(0))
    );
    let ir = lowering::lower(&p).unwrap();
    assert!(ir.program().functions[0].places.is_empty());
    assert_eq!(ir.program().functions.len(), 1);
    for (text, reason) in [
        ("const A=1;", "Colon"),
        ("const A:i32;", "Eq"),
        ("const A:i32=1", "Semi"),
        ("const A:i32=1;const A:i32=2;", "duplicate constant"),
        ("fn A()->i32{return 1;}const A:i32=1;", "constant/function"),
        ("const A:i32=1;fn A()->i32{return 1;}", "constant/function"),
        ("const A:i32=MISSING;", "unresolved constant"),
        ("fn f()->i32{return 0;}const A:i32=f;", "function identity"),
        ("const A:unit=1;", "incompatible constant operand"),
        ("const A:[i32;1]=[1,2];", "initializer count"),
        ("const A:&i32=&B;const B:i32=1;", "ownership and reference"),
        ("fn f()->unit{const A:i32=1;return;}", "expected expression"),
        (
            "fn f()->unit{const_assert(true);return;}",
            "expected expression",
        ),
    ] {
        rejects(text, reason);
    }
}
#[test]
fn lexical_resolution_is_shared_by_required_and_ordinary_expressions() {
    accepts("const N:i32=2;fn f()->i32{let N:i32=N+1;{let N:i32=N+1;}return N;}");
    accepts(
        "const N:i32=2;fn f()->i32{{let N:i32=5;let a:i32=N;}let a:[i32;N]=[20,22];return a[0]+a[1];}",
    );
    accepts("const N:i32=2;fn f()->unit{let N:[i32;N]=[1,2];return;}");
    accepts("const N:i32=2;fn f(N:i32)->i32{return N;}");
    accepts("const N:i32=2;fn f()->unit{let N:i32=0;let a:[i32;2]=[0,0];let v:i32=a[N];return;}");
    for body in ["let a:[i32;N];", "return;let a:[i32;N];"] {
        rejects(
            &format!("const N:i32=2;fn f()->unit{{let N:i32=0;{body}return;}}"),
            "runtime-dependent binding",
        );
    }
    for text in [
        "const N:i32=2;fn f(N:i32,a:[i32;N])->unit{return;}",
        "const N:i32=2;fn f(a:[i32;N],N:i32)->unit{return;}",
        "const N:i32=2;fn f(N:i32)->[i32;N]{return [1,2];}",
        "const N:i32=0;fn f(a:&[i32;2],N:i32)->&i32 from a[N]{return &a[0];}",
        "const N:i32=2;fn f(N:i32)->unit{let a:[i32;N];return;}",
        "const N:i32=2;fn f()->unit{let N:i32=0;{let a:[i32;N];}return;}",
    ] {
        rejects(text, "runtime-dependent binding");
    }
    // Function bodies and required expressions both use the same function-local identities.
    let p = accepts("const N:i32=2;fn f()->i32{let N:i32=N;{let N:i32=N+1;}return N;}");
    assert_eq!(p.functions[0].locals.len(), 2);
    rejects(
        "const N:i32=2;fn f()->i32{return unknown;}",
        "undefined identifier",
    );
}
#[test]
fn conservative_dependencies_include_unused_and_skipped_branches() {
    let p = accepts(
        "const RESULT:i32=LEFT+RIGHT;const LEFT:i32=BASE;const RIGHT:i32=BASE;const BASE:i32=21;const SAFE:bool=false&&(1/0==0);",
    );
    assert_eq!(p.constants[0].value, ConstValue::I32(42));
    assert_eq!(p.constants[4].value, ConstValue::Bool(false));
    for text in [
        "const A:i32=A;",
        "const A:i32=B;const B:i32=A;",
        "const A:bool=false&&B;const B:bool=A;",
        "const A:bool=true||B;const B:bool=C;const C:bool=A;",
    ] {
        rejects(text, "dependency cycle");
        let a = check(&Source::new("cycle", text)).unwrap_err();
        let b = check(&Source::new("cycle", text)).unwrap_err();
        assert_eq!(a.message, b.message);
        assert_eq!(a.span, b.span);
    }
    rejects("const A:bool=false&&UNKNOWN;", "unresolved constant");
    rejects("const A:bool=true||unknown();", "function calls");
    // Graph validity precedes execution, including independent arithmetic failures.
    rejects("const BAD:i32=1/0;const A:i32=A;", "dependency cycle");
}
#[test]
fn established_constant_types_and_checked_intermediates_are_preserved() {
    accepts(
        "const A:i32=-2147483648;const B:i64=-9223372036854775808;const C:u64=18446744073709551615;const D:i32=A%-1;const E:i64=D;const_assert(D==0);",
    );
    for (text, reason) in [
        (
            "const A:i64=42;const B:i32=A;",
            "incompatible constant operand",
        ),
        (
            "const A:i32=2147483647;const B:i64=A+1;",
            "addition overflow",
        ),
        (
            "const A:i32=2147483647;const B:i64=1;const C:i64=(A+1)+B;",
            "addition overflow",
        ),
        ("const A:i32=1/0;", "division by zero"),
        ("const A:i32=1%0;", "remainder by zero"),
        ("const A:u32=0-1;", "underflow"),
        ("const A:i64=-9223372036854775808/-1;", "division overflow"),
        ("const A:i32=-(-2147483648);", "negation overflow"),
        ("const A:bool=1;", "incompatible constant operand"),
        ("const A:i32=true;", "incompatible constant operand"),
        ("const A:bool=false&&(true+1==0);", "integer operands"),
        (
            "const A:i32=1;const B:i32=move A;",
            "ownership and reference",
        ),
    ] {
        rejects(text, reason);
    }
    accepts(
        "const A:i32=1;const B:i64=2;const C:i64=A+B;const_assert(C==3);fn f()->i32{return 1/0;}",
    );
}
#[test]
fn compile_time_assertions_have_no_runtime_effects() {
    let p = accepts(
        "const_assert(A==42);const_assert(true||(1/0==0));const_assert(!(false&&(1/0==0)));const A:i32=42;fn main()->i32{return A;}",
    );
    let ir = lowering::lower(&p).unwrap();
    assert_eq!(ir.program().functions[0].blocks.len(), 1);
    for (text, reason) in [
        ("const_assert(false);", "assertion failed"),
        ("const_assert(1);", "incompatible constant operand"),
        ("const_assert(1/0==0);", "division by zero"),
        ("const_assert(true&&unknown());", "function calls"),
        ("const_assert(true||unknown);", "unresolved constant"),
        ("const_assert(true,1);", "RParen"),
        ("const_assert(true)", "Semi"),
    ] {
        rejects(text, reason);
    }
}
#[test]
fn bitwise_precedence_strict_types_and_result_adaptation() {
    accepts(
        "const A:i32=12&10;const B:i32=12|10;const C:i32=12^10;const D:i32=~0;const_assert(A==8&&B==14&&C==6&&D==-1);const_assert((1|2^3&4)==3);const_assert((1+2&6)==2);const_assert((7^3^1)==5);const_assert((1|2)==3||false&&false);",
    );
    accepts(
        "const M:u32=15;const R:u64=M|16;const C:u64=~M;const_assert(R==31);const_assert(C==4294967280);fn f(a:u32)->u64{return a|16;}",
    );
    for (text, reason) in [
        (
            "const A:u32=15;const B:u64=240;const C:u64=A|B;",
            "identical established",
        ),
        (
            "fn f(a:u32,b:u64)->u64{return a&b;}",
            "identical established",
        ),
        (
            "const A:i32=1;const B:u32=1;const C:i64=A^B;",
            "identical established",
        ),
        ("const A:bool=true&false;", "integer operands"),
        ("const A:i32=~true;", "requires an integer"),
        ("fn f(a:&i32)->i32{return a&1;}", "integer operands"),
        (
            "copy struct P{x:i32} fn f(a:P)->P{return a|a;}",
            "integer operands",
        ),
        ("const A:u32=15;const C:u64=A|4294967296;", "out of range"),
        ("const A:i32=1|2==3;", "integer operands"),
        ("const A:i32=1>>>2;", "expected expression"),
    ] {
        rejects(text, reason);
    }
    accepts("const A:i32=1<<2;const_assert(A==4);");
    accepts(
        "fn f()->i32{var x:i32=12;let r:&mut i32=&mut x;*r=*r&10;let q:&i32=&x;if (*q&8)==8&&true{return x;}return 0;}",
    );
}
#[test]
fn constant_values_cannot_be_used_as_declaration_places() {
    for operation in [
        "N=1;",
        "let x:i32=move N;",
        "drop N;",
        "let r:&i32=&N;",
        "let r:&mut i32=&mut N;",
    ] {
        rejects(
            &format!("const N:i32=42;fn f()->unit{{{operation}return;}}"),
            "named constant is a value",
        );
    }
    accepts(
        "const N:i32=42;fn f()->i32{var n:i32=N;let r:&mut i32=&mut n;*r=20;let p:i32=move n;n=N;drop p;return n;}",
    );
    rejects("const N:i32=42;fn f()->i32{return N();}", "not a callable");
}
#[test]
fn named_lengths_and_indices_keep_canonical_alias_and_return_identity() {
    let p = accepts(
        "const N:u64=2;const I:i32=1;const J:u32=1;fn f(a:&[i32;N])->&i32 from a[J]{return &a[I];}fn main()->i32{var a:[i32;1+1]=[20,22];let p:&mut i32=&mut a[0];let q:&mut i32=&mut a[I];*p=20;*q=22;let b:[i32;N]=a;let r:&i32=f(&b);return b[0]+*r;}",
    );
    assert_eq!(p.arrays.len(), 1);
    rejects(
        "const I:i32=1;const J:u64=1;fn f()->i32{var a:[i32;2]=[0,0];let p:&mut i32=&mut a[I];let q:&mut i32=&mut a[J];*p=20;*q=22;return a[0];}",
        "conflicting access",
    );
    rejects(
        "const I:i32=0;const J:i32=I;fn f(a:&[i32;2])->&i32 from a[I]{return &a[J+1];}",
        "declared origin",
    );
    for (declaration, reason) in [
        ("const I:i32=-1;", "negative final"),
        ("const I:u64=18446744073709551615;", "out of bounds"),
        ("const I:bool=true;", "integer result"),
    ] {
        rejects(
            &format!("{declaration}fn f(a:&[i32;2])->i32{{return a[I];}}"),
            reason,
        );
    }
    rejects("const N:i32=0;struct N{a:[N;N]}", "recursive by-value");
    rejects(
        "const N:i32=1048576;fn f(a:[i32;N])->unit{return;}",
        "array length resource limit",
    );
}
fn balanced(depth: usize) -> String {
    if depth == 0 {
        "0".into()
    } else {
        let c = balanced(depth - 1);
        format!("({c}+{c})")
    }
}
#[test]
fn dependency_and_cumulative_work_limits_are_controlled() {
    let chain = |count| {
        let mut s = "const C0:i32=1;".to_string();
        for i in 1..count {
            s += &format!("const C{i}:i32=C{};", i - 1);
        }
        s
    };
    let text = chain(4096);
    let dir = cernic::backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("chain.cernic");
    std::fs::write(&path, &text).unwrap();
    for command in ["check", "ast"] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_cernic"))
            .arg(command)
            .arg(&path)
            .output()
            .unwrap();
        assert!(out.status.success(), "{command}: {out:?}");
    }
    let p = accepts(&text);
    assert_eq!(p.constants.last().unwrap().value, ConstValue::I32(1));
    rejects(&chain(4097), "declaration resource limit");
    let edges = |n| {
        let mut s = "const A:i32=0;".to_string();
        for i in 0..n {
            s += &format!("const C{i}:i32=A|A|A|A|A|A|A|A;");
        }
        s
    };
    accepts(&edges(2048));
    rejects(&edges(2049), "dependency edge resource limit");
    let mut diamond = "const A0:bool=true;const B0:bool=false;".to_string();
    for i in 1..1000 {
        diamond += &format!(
            "const A{i}:bool=A{}||B{};const B{i}:bool=A{}&&B{};",
            i - 1,
            i - 1,
            i - 1,
            i - 1
        );
    }
    let p = accepts(&diamond);
    assert_eq!(p.constants.last().unwrap().value, ConstValue::Bool(false));
    let big = balanced(10);
    let initializers = |n| {
        (0..n)
            .map(|i| format!("const C{i}:i32={big};"))
            .collect::<String>()
    };
    accepts(&initializers(28));
    rejects(&initializers(29), "cumulative required constant work");
    let assertions = |n| format!("const_assert({big}==0);").repeat(n);
    accepts(&assertions(42));
    rejects(&assertions(43), "cumulative required constant work");
    rejects(&assertions(86), "cumulative required constant parsing");
    rejects(&format!("const A:i32={};", balanced(11)), "size limit");
    rejects(&format!("const_assert({}==0);", balanced(11)), "size limit");
    accepts("const A:i32=42;const_assert(A==42);");
}
