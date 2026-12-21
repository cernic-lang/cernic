use cernic::{
    ast::{Expr, ExprKind, StatementKind},
    backend::TemporaryDirectory,
    check, lowering,
    semantic::Type,
    source::Source,
};
use std::process::{Command, Output};
const TYPES: [(&str, u32, bool, Type); 8] = [
    ("i8", 8, true, Type::I8),
    ("u8", 8, false, Type::U8),
    ("i16", 16, true, Type::I16),
    ("u16", 16, false, Type::U16),
    ("i32", 32, true, Type::I32),
    ("u32", 32, false, Type::U32),
    ("i64", 64, true, Type::I64),
    ("u64", 64, false, Type::U64),
];
fn range(bits: u32, signed: bool) -> (i128, i128) {
    if signed {
        (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)
    } else {
        (0, (1i128 << bits) - 1)
    }
}
// Independent mathematical oracle: modulo multiplication and Euclidean division,
// rather than the implementation's machine-bit shifts.
fn expected(n: i128, bits: u32, signed: bool, count: u32, right: bool) -> i128 {
    let scale = 2i128.pow(count);
    if right {
        return n.div_euclid(scale);
    }
    let modulus = 2i128.pow(bits);
    let raw = (n.rem_euclid(modulus) * scale) % modulus;
    if signed && raw >= modulus / 2 {
        raw - modulus
    } else {
        raw
    }
}
fn cli(text: &str, command: &str) -> Output {
    let d = TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let p = d.path().join("shifts.cernic");
    std::fs::write(&p, text).unwrap();
    Command::new(env!("CARGO_BIN_EXE_cernic"))
        .arg(command)
        .arg(p)
        .output()
        .unwrap()
}
fn accepts(text: &str) {
    let p = check(&Source::new("shifts", text)).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    lowering::lower(&p).unwrap();
}
fn rejects(text: &str, reason: &str) {
    let out = cli(text, "check");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(reason),
        "{out:?}"
    );
}
fn native(text: &str) {
    accepts(text);
    if native_host() {
        let out = cli(text, "run");
        assert_eq!(out.status.code(), Some(42), "{out:?}\n{text}");
    }
}
fn native_host() -> bool {
    cfg!(all(
        target_arch = "x86_64",
        any(
            all(target_os = "windows", target_env = "msvc"),
            all(target_os = "linux", target_env = "gnu")
        )
    ))
}
fn panics(text: &str, reason: &str) {
    accepts(text);
    if native_host() {
        let out = cli(text, "run");
        assert_eq!(
            out.status.code(),
            Some(if cfg!(windows) {
                0xE043434Eu32 as i32
            } else {
                134
            }),
            "{out:?}"
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(&format!("Cernic panic: {reason}")),
            "{out:?}"
        );
    }
}
fn shape(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Name(n) => n.text.clone(),
        ExprKind::Integer(n) => n.clone(),
        ExprKind::Boolean(b) => b.to_string(),
        ExprKind::Group(e) => shape(e),
        ExprKind::Binary { op, left, right } => {
            format!("({op:?} {} {})", shape(left), shape(right))
        }
        ExprKind::Unary { op, operand } => format!("({op:?} {})", shape(operand)),
        _ => panic!("unexpected shape"),
    }
}
#[test]
fn shift_precedence_and_left_association_are_structural() {
    for (text, want) in [
        ("a+b<<c", "(ShiftLeft (Add a b) c)"),
        ("a<<b+c", "(ShiftLeft a (Add b c))"),
        ("a<<b<<c", "(ShiftLeft (ShiftLeft a b) c)"),
        ("a>>b<<c", "(ShiftLeft (ShiftRight a b) c)"),
        ("a<<b==c", "(Equal (ShiftLeft a b) c)"),
        ("a<<b|c", "(BitOr (ShiftLeft a b) c)"),
        ("a&b>>c", "(BitAnd a (ShiftRight b c))"),
        (
            "-a* b + c>>d<e==f&g^h|i&&true||false",
            "(ShortCircuitOr (ShortCircuitAnd (BitOr (BitXor (BitAnd (Equal (Less (ShiftRight (Add (Multiply (Negate a) b) c) d) e) f) g) h) i) true) false)",
        ),
        ("a<<(b>>c)", "(ShiftLeft a (ShiftRight b c))"),
    ] {
        let p = cernic::parser::parse(&format!("fn f()->i32{{return {text};}}")).unwrap();
        let StatementKind::Return(Some(e)) = &p.functions[0].body[0].kind else {
            panic!()
        };
        assert_eq!(shape(e), want);
    }
    for e in ["1<<=2", "1>>=2", "1>>>2"] {
        rejects(&format!("fn f()->i32{{return {e};}}"), "expected");
    }
}
#[test]
fn exhaustive_small_width_shifts_match_independent_arithmetic_oracle() {
    let mut cases = 0;
    for (_, bits, signed, ty) in &TYPES[..4] {
        let (lo, hi) = range(*bits, *signed);
        for n in lo..=hi {
            for count in 0..*bits {
                for right in [false, true] {
                    assert_eq!(
                        ty.integer().unwrap().shift(n, i128::from(count), right),
                        Some(expected(n, *bits, *signed, count, right))
                    );
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 4_202_496);
}
#[test]
fn all_shift_type_pairs_preserve_identity_in_required_and_native_execution() {
    let mut cases = 0;
    for (left, bits, signed, _) in TYPES {
        for right in [false, true] {
            let op = if right { ">>" } else { "<<" };
            let mut text = String::new();
            let mut main = String::from("fn main()->i32{");
            let (lo, hi) = range(bits, signed);
            let mut values = vec![lo, hi, 0, 1, hi / 3];
            if signed {
                values.extend([-1, -3]);
            }
            values.sort();
            values.dedup();
            for (count_ty, _, _, _) in TYPES {
                text +=
                    &format!("fn f_{count_ty}(x:{left},n:{count_ty})->{left}{{return x{op}n;}}");
                let mut body = format!("fn test_{count_ty}()->bool{{");
                for (i, n) in values.iter().enumerate() {
                    for c in [0, 1, bits - 1] {
                        let want = expected(*n, bits, signed, c, right);
                        let name = format!("V_{count_ty}_{i}_{c}");
                        text += &format!(
                            "const {name}:{left}={n};const N_{name}:{count_ty}={c};const_assert(({name}{op}N_{name})=={want});"
                        );
                        body += &format!("if f_{count_ty}({n},{c})!={want}{{return false;}}");
                        cases += 1;
                    }
                }
                text += &(body + "return true;}");
                main += &format!("if !test_{count_ty}(){{return 0;}}");
            }
            native(&(text + &main + "return 42;}"));
        }
    }
    assert_eq!(cases, 2112);
}
#[test]
fn full_width_shifts_cover_every_valid_count_and_pattern() {
    for (ty, bits, signed, _) in &TYPES[4..] {
        let (lo, hi) = range(*bits, *signed);
        let mut values = vec![lo, hi, 0, 1, hi / 3, hi - 1];
        if *signed {
            values.extend([-1, -3]);
        }
        values.sort();
        values.dedup();
        let mut text = format!(
            "fn l(x:{ty},n:u64)->{ty}{{return x<<n;}}fn r(x:{ty},n:i8)->{ty}{{return x>>n;}}"
        );
        let mut main = String::from("fn main()->i32{");
        for (i, n) in values.into_iter().enumerate() {
            for right in [false, true] {
                for chunk in (0..*bits).step_by(16) {
                    let name = format!("test_{i}_{right}_{chunk}");
                    let mut body = format!("fn {name}()->bool{{");
                    for c in chunk..(chunk + 16).min(*bits) {
                        let op = if right { ">>" } else { "<<" };
                        let f = if right { "r" } else { "l" };
                        let want = expected(n, *bits, *signed, c, right);
                        text += &format!(
                            "const V_{i}_{c}_{f}:{ty}={n};const_assert((V_{i}_{c}_{f}{op}{c})=={want});"
                        );
                        body += &format!("if {f}({n},{c})!={want}{{return false;}}");
                    }
                    text += &(body + "return true;}");
                    main += &format!("if !{name}(){{return 0;}}");
                }
            }
        }
        native(&(text + &main + "return 42;}"));
    }
}
#[test]
fn invalid_shift_counts_keep_full_width_and_panic_at_runtime() {
    for (left, bits, _, _) in TYPES {
        for (count, cbits, csigned, _) in TYPES {
            for op in ["<<", ">>"] {
                let (lo, hi) = range(cbits, csigned);
                let mut bad = vec![i128::from(bits), i128::from(bits) + 1, hi];
                if csigned {
                    bad.extend([-1, lo]);
                }
                bad.sort();
                bad.dedup();
                for n in bad {
                    let reason = if n < 0 {
                        "negative shift count"
                    } else {
                        "left operand width"
                    };
                    rejects(
                        &format!("const X:{left}=1;const N:{count}={n};const R:{left}=X{op}N;"),
                        reason,
                    );
                }
                panics(
                    &format!(
                        "fn f(x:{left},n:{count})->{left}{{return x{op}n;}}fn main()->i32{{let x:{left}=f(1,{bits});return 42;}}"
                    ),
                    "shift count out of range",
                );
            }
        }
    }
    for (ty, n) in [
        ("i8", "-1"),
        ("i16", "-32768"),
        ("i32", "-2147483648"),
        ("i64", "-9223372036854775808"),
        ("u32", "4294967295"),
        ("u64", "4294967297"),
        ("u64", "18446744073709551615"),
    ] {
        for op in ["<<", ">>"] {
            panics(
                &format!(
                    "fn f(n:{ty})->u64{{return 1{op}n;}}fn main()->i32{{let x:u64=f({n});return 42;}}"
                ),
                "shift count out of range",
            );
        }
    }
}
#[test]
fn contextual_left_and_independent_counts_preserve_intermediate_widths() {
    native(
        "fn main()->i32{let mask:u64=1<<63;let v:u8=0x80;let a:u16=v<<1;let b:u16=u16.checked(v<<1);let c:u16=u16.checked(v)<<1;let count:u8=2;let x:u64=1;let y:u64=x<<(count+1);if mask==0x8000_0000_0000_0000&&a==0&&b==0&&c==256&&y==8&&(-3>>1)==-2&&(-3/2)==-1{return 42;}return 0;}",
    );
    accepts(
        "const MASK:u64=1<<63;const V:u8=0x80;const A:u16=V<<1;const B:u16=u16.checked(V<<1);const C:u16=u16.checked(V)<<1;const_assert(MASK==0x8000_0000_0000_0000&&A==0&&B==0&&C==256);",
    );
    panics(
        "fn main()->i32{let one:u8=1;let m:u64=one<<8;return 42;}",
        "shift count out of range",
    );
    rejects(
        "const N:u64=40;const_assert((1<<N)==0);",
        "left operand width",
    );
    rejects("const X:u64=1<<4294967296;", "out of range for i32");
}

#[test]
fn count_typing_is_independent_in_ir_and_nonintegers_reject() {
    let checked = check(&Source::new("count type", "fn f()->u64{return 1<<2;}")).unwrap();
    let p = lowering::lower(&checked).unwrap();
    let instructions: Vec<_> = p.program().functions[0]
        .blocks
        .iter()
        .flat_map(|b| &b.instructions)
        .collect();
    let op = instructions
        .iter()
        .find(|i| {
            matches!(
                i.kind,
                cernic::ir::InstructionKind::Binary {
                    op: cernic::ir::BinaryOp::ShiftLeft,
                    ..
                }
            )
        })
        .unwrap();
    let cernic::ir::InstructionKind::Binary { left, right, .. } = op.kind else {
        panic!()
    };
    let ty = |id| {
        instructions
            .iter()
            .find_map(|i| i.result.filter(|v| v.id == id))
            .unwrap()
            .ty
    };
    assert_eq!(
        (ty(left), ty(right), op.result.unwrap().ty),
        (Type::U64, Type::I32, Type::U64)
    );
    for (ty, value) in [
        ("bool", "true"),
        ("unit", "()"),
        ("S", "S{x:1}"),
        ("[i32;1]", "[1]"),
    ] {
        for (expr, reason) in [("a<<1", "shift left operand"), ("1>>a", "shift count")] {
            rejects(
                &format!("copy struct S{{x:i32}}fn f()->i32{{let a:{ty}={value};return {expr};}}"),
                reason,
            );
        }
    }
    rejects("fn f(a:&u8)->u8{return a<<1;}", "shift left operand");
    rejects("fn f(a:&u8)->u8{return 1<<a;}", "shift count");
    native(
        "fn f(a:&u8,n:&i16)->u8{return *a<<*n;}fn main()->i32{let a:u8=21;let n:i16=1;return i32.checked(f(&a,&n));}",
    );
}
#[test]
fn required_shifts_defaults_statics_dependencies_and_canonical_indices() {
    native(
        "const N:u16=1<<2;struct S{a:[u8;N]=[0x2A;N]}static DATA:S=S{};fn get()->&u8 from DATA.a[1<<1]{return &DATA.a[0b10];}fn main()->i32{let r:&u8=get();return i32.checked(*r);}",
    );
    accepts(
        "struct P{x:u8}const P0:P=P{x:0x15<<1};const_assert((P0.x>>0)==42);const A:u8=B>>1;const B:u8=0x54;const_assert(A==0o52);const_assert(true||(1<<32)==0);const_assert(!(false&&(1>>-1)==0));",
    );
    rejects("const A:i32=1<<B;const B:i32=A;", "cycle");
    rejects(
        "const A:bool=true||(1<<B)==0;const B:i32=i32.checked(A);",
        "cycle",
    );
    rejects("const_assert(true||(1<<missing)==0);", "unresolved");
    rejects(
        "fn runtime()->i32{return 1;}const_assert(true||(1<<runtime())==0);",
        "unsupported in required constants",
    );
    rejects("const_assert(true||(1<<false)==0);", "shift count");
    rejects("const_assert(true||(1<<0xFFFF_FFFF)==0);", "out of range");
    rejects("static S:u8=42;const_assert(true||(S<<1)==0);", "static");
    rejects(
        "fn f()->i32{let a:[i32;1]=[42];return a[1<<32];}",
        "left operand width",
    );
    rejects(
        "fn f()->i32{var a:[u8;4]=[0;4];let x:&mut u8=&mut a[1<<1];let y:&mut u8=&mut a[0x2];return i32.checked(*x)+i32.checked(*y);}",
        "conflict",
    );
    native(
        "fn main()->i32{var a:[u8;4]=[0;4];let x:&mut u8=&mut a[1<<1];let y:&mut u8=&mut a[0b11];*x=20;*y=22;return i32.checked(*x)+i32.checked(*y);}",
    );
}
#[test]
fn shifts_in_indices_preserve_bounds_and_protected_destinations() {
    native(
        "fn change(n:&mut u8)->u8{*n=0;return 0x15<<1;}fn main()->i32{var a:[u8;4]=[17,0,0,31];var n:u8=1;a[1<<n]=change(&mut n);if n==0&&a[0]==17&&a[2]==42&&a[3]==31{return 42;}return 0;}",
    );
    native(
        "struct S{a:[u16;4]}static DATA:S=S{a:[0,0,42,0]};fn main()->i32{let p:&S=&DATA;let n:u8=1;return i32.checked(p.a[1<<n]);}",
    );
    for (left, count, reason) in [
        ("1", "2", "array index out of bounds"),
        ("-3", "1", "array index out of bounds"),
        ("1", "32", "shift count out of range"),
    ] {
        panics(
            &format!("fn main()->i32{{let a:[i32;1]=[42];let n:i16={count};return a[{left}<<n];}}"),
            reason,
        );
    }
    rejects(
        "fn take(a:[u8;4])->u8{return a[0];}fn main()->i32{var a:[u8;4]=[1;4];let n:u8=1;a[1<<n]=take(move a);return 42;}",
        "invalidate storage",
    );
}
#[test]
fn decoders_cover_full_width_values_and_example_cli_views() {
    let mut text = String::new();
    for (ty, n) in [("u16", 2), ("u32", 4), ("u64", 8)] {
        text += &format!("fn d{n}(a:&[u8;{n}])->{ty}{{");
        for i in 0..n {
            text += &format!("let b{i}:{ty}=a[{i}];");
        }
        text += "return ";
        text += &(0..n)
            .map(|i| format!("(b{i}<<{})", (n - i - 1) * 8))
            .collect::<Vec<_>>()
            .join("|");
        text += ";}";
    }
    let mut main = String::from("fn main()->i32{");
    for (n, values) in [
        (2, vec![0u64, 65535, 32768, 0x1234, 0xAA55]),
        (
            4,
            vec![0, 0xFFFF_FFFF, 0x8000_0000, 0x89AB_CDEF, 0xAA55_AA55],
        ),
        (
            8,
            vec![
                0,
                u64::MAX,
                1u64 << 63,
                0x0123_4567_89AB_CDEF,
                0xAA55_AA55_AA55_AA55,
            ],
        ),
    ] {
        for v in values {
            let bytes = v.to_be_bytes();
            let init = bytes[8 - n..]
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(",");
            main += &format!("{{let a:[u8;{n}]=[{init}];if d{n}(&a)!={v}{{return 0;}}}}");
        }
    }
    native(&(text + &main + "return 42;}"));
    let example = include_str!("../examples/bitwise_shifts.cernic");
    for command in ["check", "tokens", "ast", "ir"] {
        let out = cli(example, command);
        assert!(out.status.success(), "{out:?}");
    }
    native(example);
}
#[test]
fn shifts_execute_once_in_indices_arguments_and_repetition() {
    native(
        "fn step(n:&mut i32,label:i32,value:i32)->i32{*n=*n*10+label;return value;}fn sum(a:i32,b:i32)->i32{return a+b;}fn main()->i32{var n:i32=0;var a:[i32;1]=[0];a[step(&mut n,1,0)<<step(&mut n,2,0)]=step(&mut n,3,21)<<step(&mut n,4,1);if n!=1234||a[0]!=42{return 0;}n=0;let value:i32=sum(step(&mut n,1,20)<<step(&mut n,2,1),step(&mut n,3,4)>>step(&mut n,4,1));if n!=1234||value!=42{return 0;}n=0;let z:[i32;0]=[step(&mut n,9,1)<<32;0];if false&&(step(&mut n,8,1)>>-1)==0{return 0;}let repeated:[i32;3]=[step(&mut n,1,21)<<step(&mut n,2,1);3];if n==12&&repeated[0]==42&&repeated[2]==42{return 42;}return 0;}",
    );
}
#[test]
fn shifted_values_preserve_storage_copy_move_and_aggregate_calls() {
    native(
        "copy struct P{a:u8,b:i8,c:u16,d:i16,e:u64}fn relay(p:P)->P{return p;}fn main()->i32{var p:P=P{a:17,b:-3,c:0x8000,d:-32768,e:0xFEDC_BA98_7654_3210};let old:P=p;let moved:P=move p;p=relay(moved);let r:&mut P=&mut p;r.b=r.b>>1;r.c=r.c<<1;r.d=r.d>>15;var a:[u8;3]=[19,0,31];let i:u8=1;a[i]=0x15<<1;if p.a==17&&p.b==-2&&p.c==0&&p.d==-1&&p.e==0xFEDC_BA98_7654_3210&&old.b==-3&&old.c==32768&&a[0]==19&&a[1]==42&&a[2]==31{return 42;}return 0;}",
    );
    native(
        "fn f(n:u8,a:i8,b:u16,c:i16,d:u64)->i32{if n==0{if a>>1==-2&&b>>15==1&&c>>15==-1&&d>>63==1{return 42;}return 0;}return f(n-1,a,b,c,d);}fn main()->i32{return f(4,-3,65535,-32768,18446744073709551615);}",
    );
}
#[test]
fn executable_shift_nesting_composes_with_calls_indices_and_projection_depth() {
    // The existing chain guard includes the active parser frame.
    let flat = format!("42{}", "<<0".repeat(126));
    let text = format!("const C:i32={flat};fn main()->i32{{return {flat};}}");
    for command in ["check", "ir"] {
        let out = cli(&text, command);
        assert!(out.status.success(), "{out:?}");
    }
    native(&text);
    let mut text = "struct S0{x:u8=0x2A>>0}const C0:S0=S0{};".to_string();
    for n in 1..63 {
        text += &format!(
            "struct S{n}{{x:S{}}}const C{n}:S{n}=S{n}{{x:C{}}};",
            n - 1,
            n - 1
        );
    }
    let path = ".x".repeat(63);
    text += &format!(
        "static DATA:S62=C62;fn main()->i32{{let p:&S62=&DATA;return p{path}{};}}",
        "<<0".repeat(62)
    );
    // 63 projected steps plus 62 binary nodes: AST depth 126, 188 nodes.
    for command in ["check", "ir"] {
        let out = cli(&text, command);
        assert!(out.status.success(), "{out:?}");
    }
    native(&text);
    let mut expr = "42".to_owned();
    for _ in 0..10 {
        expr = format!("i32.checked(id([({expr}>>0);1]))");
    }
    native(&format!(
        "fn id(a:[i32;1])->i32{{return a[0];}}fn main()->i32{{return {expr};}}"
    ));
    let mut expr = "i".to_owned();
    for _ in 0..20 {
        expr = format!("a[{expr}<<0]");
    }
    native(&format!(
        "fn main()->i32{{let a:[u8;1]=[0];let i:u8=0;if {expr}==0{{return 42;}}return 0;}}"
    ));
    native(&format!(
        "fn main()->i32{{{}var a:[u8;1]=[21];let n:u8=0;a[n<<0]=a[n>>0]<<1;if false&&(1<<32)==0{{return 0;}}return i32.checked(a[0]);{}}}",
        "{".repeat(48),
        "}".repeat(48)
    ));
    rejects(
        &format!("fn f()->i32{{return 42{};}}", "<<0".repeat(128)),
        "AST depth",
    );
    rejects(
        &format!(
            "fn f()->i32{{return {}42{};}}",
            "(".repeat(65),
            ")".repeat(65)
        ),
        "nesting",
    );
}
#[test]
fn shift_nodes_keep_ordinary_required_and_compilation_budgets() {
    fn tree(depth: usize) -> String {
        if depth == 0 {
            "i32.checked(0)".into()
        } else {
            let c = tree(depth - 1);
            format!("({c}<<{c})")
        }
    }
    native(&format!("fn main()->i32{{return {}+42;}}", tree(7)));
    accepts(&format!("const C:i32={};const_assert(C==0);", tree(10)));
    rejects(&format!("fn f()->i32{{return {};}}", tree(8)), "512");
    rejects(&format!("const C:i32={};", tree(11)), "4096");
    let e = format!("0{}", "<<0".repeat(100));
    let source = |count| {
        (0..count)
            .map(|n| format!("fn f{n}()->i32{{return {e};}}"))
            .collect::<String>()
    };
    accepts(&source(2));
    rejects(&source(800), "generated IR instruction resource limit");
}
