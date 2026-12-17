use cernic::{backend::TemporaryDirectory, check, lowering, source::Source};
use std::process::{Command, Output};

const TYPES: [(&str, u32, bool); 8] = [
    ("i8", 8, true),
    ("u8", 8, false),
    ("i16", 16, true),
    ("u16", 16, false),
    ("i32", 32, true),
    ("u32", 32, false),
    ("i64", 64, true),
    ("u64", 64, false),
];
fn range(bits: u32, signed: bool) -> (i128, i128) {
    if signed {
        (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)
    } else {
        (0, (1i128 << bits) - 1)
    }
}
// Independent oracle: wrapping uses a bit mask and explicit sign-bit decoding.
fn expected(n: i128, bits: u32, signed: bool, policy: &str) -> Option<i128> {
    let (lo, hi) = range(bits, signed);
    match policy {
        "checked" => (lo..=hi).contains(&n).then_some(n),
        "saturating" => Some(if n < lo {
            lo
        } else if n > hi {
            hi
        } else {
            n
        }),
        "wrapping" => {
            let raw = n & ((1i128 << bits) - 1);
            Some(if signed && raw & (1i128 << (bits - 1)) != 0 {
                raw - (1i128 << bits)
            } else {
                raw
            })
        }
        _ => unreachable!(),
    }
}
fn cli(text: &str, command: &str) -> Output {
    let dir = TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("integers.cernic");
    std::fs::write(&path, text).unwrap();
    Command::new(env!("CARGO_BIN_EXE_cernic"))
        .arg(command)
        .arg(path)
        .output()
        .unwrap()
}
fn accepts(text: &str) {
    let p = check(&Source::new("integer tests", text)).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    lowering::lower(&p).unwrap();
}
fn rejects(text: &str, reason: &str) {
    let e = check(&Source::new("integer rejection", text)).unwrap_err();
    assert!(
        e.message.contains(reason),
        "{e:?}; expected {reason}\n{text}"
    );
}
fn native(text: &str) {
    accepts(text);
    if cfg!(all(
        target_arch = "x86_64",
        any(
            all(target_os = "windows", target_env = "msvc"),
            all(target_os = "linux", target_env = "gnu")
        )
    )) {
        let out = cli(text, "run");
        assert_eq!(out.status.code(), Some(42), "{out:?}\n{text}");
    }
}
fn panics(text: &str, reason: &str) {
    accepts(text);
    if cfg!(all(
        target_arch = "x86_64",
        any(
            all(target_os = "windows", target_env = "msvc"),
            all(target_os = "linux", target_env = "gnu")
        )
    )) {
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

#[test]
fn exhaustive_small_integer_conversion_values_against_independent_oracle() {
    use cernic::{integer::ConversionPolicy, semantic::Type};
    let destinations = [
        Type::I8,
        Type::U8,
        Type::I16,
        Type::U16,
        Type::I32,
        Type::U32,
        Type::I64,
        Type::U64,
    ];
    for (_, bits, signed) in &TYPES[..4] {
        let (lo, hi) = range(*bits, *signed);
        for n in lo..=hi {
            for ((_, bits, signed), ty) in TYPES.iter().zip(destinations) {
                for (name, policy) in [
                    ("checked", ConversionPolicy::Checked),
                    ("wrapping", ConversionPolicy::Wrapping),
                    ("saturating", ConversionPolicy::Saturating),
                ] {
                    assert_eq!(
                        ty.integer().unwrap().convert(n, policy),
                        expected(n, *bits, *signed, name),
                        "{n} {ty} {name}"
                    );
                }
            }
        }
    }
}

#[test]
fn full_conversion_matrix_required_and_native_boundary_values() {
    for (source, sbits, ssigned) in TYPES {
        let (slo, shi) = range(sbits, ssigned);
        for policy in ["checked", "wrapping", "saturating"] {
            let mut program = String::new();
            let mut main = String::from("fn main()->i32{");
            for (destination, bits, signed) in TYPES {
                let (lo, hi) = range(bits, signed);
                let mut values = vec![slo, shi, 0, 1, -1, lo, hi, lo - 1, hi + 1, lo + 1, hi - 1];
                values.retain(|n| (slo..=shi).contains(n));
                values.sort();
                values.dedup();
                let name = format!("to_{destination}");
                program += &format!(
                    "fn {name}(x:{source})->{destination}{{return {destination}.{policy}(x);}}"
                );
                for (i, n) in values.into_iter().enumerate() {
                    if let Some(want) = expected(n, bits, signed, policy) {
                        let constant = format!("c_{destination}_{i}");
                        program += &format!(
                            "const {constant}:{source}={n};const_assert({destination}.{policy}({constant})=={want});"
                        );
                        main += &format!("if {name}({n})!={want}{{return 0;}}");
                    } else {
                        rejects(
                            &format!(
                                "const C:{source}={n};const X:{destination}={destination}.checked(C);"
                            ),
                            "checked integer conversion out of range",
                        );
                    }
                }
            }
            main += "return 42;}";
            native(&(program + &main));
        }
    }
}

#[test]
fn checked_runtime_rejections_cover_every_noncontaining_pair() {
    for (source, sbits, ssigned) in TYPES {
        let (slo, shi) = range(sbits, ssigned);
        for (dest, bits, signed) in TYPES {
            let (lo, hi) = range(bits, signed);
            for n in [slo, shi] {
                if n < lo || n > hi {
                    panics(
                        &format!(
                            "fn f(x:{source})->{dest}{{return {dest}.checked(x);}}fn main()->i32{{let x:{dest}=f({n});return 42;}}"
                        ),
                        "checked integer conversion out of range",
                    );
                }
            }
        }
    }
}

#[test]
fn universal_widening_matrix_and_exact_reference_identity() {
    // Explicit independent list, not inferred from the compiler's metadata.
    let allowed: [&[&str]; 8] = [
        &["i16", "i32", "i64"],
        &["u16", "u32", "u64", "i16", "i32", "i64"],
        &["i32", "i64"],
        &["u32", "u64", "i32", "i64"],
        &["i64"],
        &["u64", "i64"],
        &[],
        &[],
    ];
    for (i, (src, _, _)) in TYPES.iter().enumerate() {
        for (dst, _, _) in TYPES {
            let text = format!("fn f(x:{src})->{dst}{{return x;}}");
            if src == &dst || allowed[i].contains(&dst) {
                accepts(&text);
            } else {
                rejects(&text, "expected");
            }
            if src != &dst {
                rejects(
                    &format!("fn f(x:&{src})->&{dst} from x{{return x;}}"),
                    "referent",
                );
            }
        }
    }
}

#[test]
fn literal_ranges_direct_minima_and_conversion_operand_context() {
    for (ty, bits, signed) in TYPES {
        let (lo, hi) = range(bits, signed);
        accepts(&format!("const MIN:{ty}={lo};const MAX:{ty}={hi};"));
        rejects(&format!("const BAD:{ty}={};", hi + 1), "out of range");
        if signed {
            rejects(&format!("const BAD:{ty}={};", lo - 1), "out of range");
            rejects(&format!("const BAD:{ty}=-({});", -lo), "out of range");
        }
    }
    accepts("const X:u8=u8.wrapping(300);const_assert(X==44);");
    rejects(
        "const X:u64=u64.checked(18446744073709551615);",
        "out of range for i32",
    );
    rejects(
        "const A:u8=255;const B:u8=1;const X:u16=u16.checked(A+B);",
        "addition overflow",
    );
    panics(
        "fn main()->i32{let a:u8=255;let b:u8=1;let c:u16=u16.saturating(a+b);return 42;}",
        "addition overflow",
    );
    rejects(
        "fn f(a:i8,b:u8)->i32{return a+b;}",
        "no unambiguous lossless widening",
    );
    rejects("fn f(a:u8,b:u16)->u16{return a|b;}", "bitwise");
    native(
        "fn f(a:u8,b:i16)->i16{return a+b;}fn main()->i32{if f(255,-213)==42{return 42;}return 0;}",
    );
}

#[test]
fn conversion_syntax_resolution_and_ineligible_operands() {
    native(
        "struct S{checked:i32,wrapping:i32,saturating:i32}fn checked()->i32{return 42;}fn main()->i32{let u8:S=S{checked:7,wrapping:8,saturating:9};let wrapping:u8=u8.checked(42);if u8.checked==7&&wrapping==42{return checked();}return 0;}",
    );
    for text in ["u8.checked()", "u8.checked(1,2)", "u8.unknown(42)"] {
        let out = cli(&format!("fn main()->i32{{return {text};}}"), "check");
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(!out.stderr.is_empty());
    }
    for text in ["u8.checked(true)", "u8.wrapping(())", "u8.saturating([1])"] {
        // Arrays require context before they can become an operand type.
        let out = cli(&format!("fn main()->i32{{return {text};}}"), "check");
        assert_eq!(out.status.code(), Some(1), "{out:?}");
    }
    rejects("const X:bool=bool.checked(1);", "integer type");
    rejects(
        "const_assert(true||u8.checked(false)==0);",
        "integer operand",
    );
    accepts("const_assert(true||u8.checked(300)==0);");
    rejects(
        "const_assert(false||u8.checked(300)==0);",
        "checked integer conversion",
    );
    rejects("const A:u8=u8.wrapping(B);const B:i32=A;", "cycle");
}

#[test]
fn narrow_checked_arithmetic_bitwise_and_comparisons() {
    for (ty, bits, signed) in &TYPES[..4] {
        let (lo, hi) = range(*bits, *signed);
        let mut prefix = format!("const MAX:{ty}={hi};const MIN:{ty}={lo};const ONE:{ty}=1;");
        prefix += "const_assert((MAX&ONE)==1);const_assert((ONE|ONE)==1);const_assert((ONE^ONE)==0);const_assert(~MAX==MIN);";
        accepts(&prefix);
        native(&format!(
            "fn f(x:{ty},y:{ty})->{ty}{{return (x+y)*2/2-y;}}fn main()->i32{{let max:{ty}={hi};let min:{ty}={lo};if f(42,1)==42&&~max==min&&max>min&&min<=max&&max>=min&&min<max&&max!=min{{return 42;}}return 0;}}"
        ));
        for (a, op, b, reason) in [
            (hi, "+", 1, "addition overflow"),
            (lo, "-", 1, "subtraction overflow"),
            (hi, "*", 2, "multiplication overflow"),
            (1, "/", 0, "division by zero"),
            (1, "%", 0, "remainder by zero"),
        ] {
            rejects(
                &format!("const A:{ty}={a};const B:{ty}={b};const C:{ty}=A{op}B;"),
                reason,
            );
            panics(
                &format!(
                    "fn f(a:{ty},b:{ty})->{ty}{{return a{op}b;}}fn main()->i32{{let x:{ty}=f({a},{b});return 42;}}"
                ),
                reason,
            );
        }
        if *signed {
            accepts(&format!(
                "const MIN:{ty}={lo};const NEG:{ty}=-1;const_assert(MIN%NEG==0);"
            ));
            native(&format!(
                "fn f(x:{ty},y:{ty})->{ty}{{return x%y;}}fn main()->i32{{if f({lo},-1)==0{{return 42;}}return 0;}}"
            ));
            panics(
                &format!(
                    "fn f(x:{ty})->{ty}{{return -x;}}fn main()->i32{{let x:{ty}=f({lo});return 42;}}"
                ),
                "negation overflow",
            );
            panics(
                &format!(
                    "fn f(x:{ty},y:{ty})->{ty}{{return x/y;}}fn main()->i32{{let x:{ty}=f({lo},-1);return 42;}}"
                ),
                "signed division overflow",
            );
        }
    }
}

#[test]
fn conversion_required_contexts_and_all_runtime_index_widths() {
    native(
        "const N:u8=u8.checked(2);struct S{a:[u16;u64.checked(N)]=[u16.checked(42);u8.checked(2)]}static DATA:S=S{};fn get()->&u16 from DATA.a[u8.checked(1)]{return &DATA.a[u16.checked(1)];}fn main()->i32{let p:&u16=get();return i32.checked(*p);}",
    );
    for (ty, _, signed) in TYPES {
        native(&format!(
            "fn f(a:&[i32;2],i:{ty})->i32{{return a[i];}}fn main()->i32{{let a:[i32;2]=[0,42];return f(&a,{ty}.checked(1));}}"
        ));
        panics(
            &format!("fn main()->i32{{let a:[i32;2]=[0,42];let i:{ty}=2;return a[i];}}"),
            "array index out of bounds",
        );
        if signed {
            panics(
                &format!("fn main()->i32{{let a:[i32;2]=[0,42];let i:{ty}=-1;return a[i];}}"),
                "array index out of bounds",
            );
        }
    }
    rejects(
        "fn f()->i32{let a:[i32;2]=[1,2];return a[u8.checked(300)];}",
        "checked integer conversion",
    );
}

#[test]
fn decoder_full_width_pairs_and_example_commands() {
    let decoder = "fn decode(bytes:&[u8;2])->u16{let high:u16=bytes[0];let low:u16=bytes[1];return high*256+low;}";
    let mut main = String::from("fn main()->i32{");
    for n in [0, 255, 256, 4660, 32768, 65535] {
        main += &format!(
            "{{let bytes:[u8;2]=[{},{}];if decode(&bytes)!={n}{{return 0;}}}}",
            n / 256,
            n % 256
        );
    }
    main += "return 42;}";
    native(&(decoder.to_string() + &main));
    let text = include_str!("../examples/integer_conversions.cernic");
    for command in ["check", "tokens", "ast", "ir"] {
        let out = cli(text, command);
        assert_eq!(out.status.code(), Some(0), "{out:?}");
    }
    native(text);
}

#[test]
fn executable_conversion_nesting_preserves_limits_and_operand_evaluation() {
    let mut e = "42".to_string();
    for _ in 0..60 {
        e = format!("i32.checked({e})");
    }
    let text = format!("const X:i32={e};fn main()->i32{{return {e};}}");
    for command in ["check", "ir"] {
        let out = cli(&text, command);
        assert_eq!(out.status.code(), Some(0), "{out:?}");
    }
    native(&text);
    let mut e = "42".to_string();
    for _ in 0..12 {
        e = format!("i32.checked(id([u8.checked(({e}));1]))");
    }
    native(&format!(
        "fn id(a:[u8;1])->u8{{return a[0];}}fn main()->i32{{return {e};}}"
    ));
    let over = format!(
        "fn main()->i32{{return {}42{};}}",
        "i32.checked(".repeat(65),
        ")".repeat(65)
    );
    let out = cli(&over, "check");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("nesting"),
        "{out:?}"
    );
}

#[test]
fn combined_static_projection_defaults_calls_and_conversion_depth() {
    let mut text = "copy struct Leaf{a:[u8;2]=[u8.checked(41+1);u16.checked(2)]}".to_string();
    let mut ty = "Leaf".to_string();
    let mut value = "Leaf{}".to_string();
    let mut path = String::new();
    for n in 0..30 {
        let next = format!("S{n}");
        text += &format!("copy struct {next}{{v:[{ty};1]}}");
        value = format!("{next}{{v:[{value}]}}");
        path += ".v[0]";
        ty = next;
    }
    path += ".a[1]";
    text += &format!(
        "static DATA:{ty}={value};fn get()->&u8 from DATA{path}{{return &DATA{path};}}fn id(p:&u8)->&u8 from p{{return p;}}"
    );
    let mut pointer = "get()".to_string();
    for _ in 0..28 {
        pointer = format!("id({pointer})");
    }
    let mut expression = "*p".to_string();
    for _ in 0..28 {
        expression = format!("i32.checked({expression})");
    }
    text += &format!("fn main()->i32{{let p:&u8={pointer};return {expression};}}");
    for command in ["check", "ir"] {
        let out = cli(&text, command);
        assert_eq!(out.status.code(), Some(0), "{out:?}");
    }
    native(&text);
}

#[test]
fn conversion_nodes_obey_existing_ordinary_and_required_budgets() {
    fn tree(depth: usize) -> String {
        if depth == 0 {
            "i32.checked(1)".into()
        } else {
            let child = tree(depth - 1);
            format!("({child}+{child})")
        }
    }
    // 510 and 4094 AST nodes, including grouping; no limit changes.
    native(&format!(
        "fn main()->i32{{if {}==128{{return 42;}}return 0;}}",
        tree(7)
    ));
    for (depth, required, limit) in [(8, false, "512"), (11, true, "4096")] {
        let text = if required {
            format!("const C:i32={};", tree(depth))
        } else {
            format!("fn f()->i32{{return {};}}", tree(depth))
        };
        let out = cli(&text, "check");
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(limit),
            "{out:?}"
        );
    }
    let text = format!(
        "const C:i32={};const_assert(C==1024);fn main()->i32{{return 42;}}",
        tree(10)
    );
    let out = cli(&text, "check");
    assert_eq!(out.status.code(), Some(0), "{out:?}");
}

#[test]
fn narrow_value_sites_and_strict_container_compatibility() {
    for (small, wide, value) in [
        ("i8", "i16", "-42"),
        ("u8", "u16", "42"),
        ("i16", "i32", "-42"),
        ("u16", "i64", "42"),
    ] {
        native(&format!(
            "struct S{{v:{wide}}}fn take(v:{wide})->{wide}{{return v;}}fn main()->i32{{let small:{small}={value};var result:{wide}=small;result=small;let s:S=S{{v:small}};let a:[{wide};1]=[small];if result=={value}&&s.v=={value}&&a[0]=={value}&&take(small)=={value}&&small==result{{return 42;}}return 0;}}"
        ));
        rejects(
            &format!("fn f(a:[{small};1])->[{wide};1]{{return a;}}"),
            "expected",
        );
        rejects(
            &format!("fn f(a:&mut {small})->&mut {wide} from a{{return move a;}}"),
            "referent",
        );
    }
    rejects(
        "fn f(a:&u8)->i32{return i32.checked(a);}",
        "integer operand",
    );
    rejects(
        "struct S{v:u8}fn f(a:S)->i32{return i32.checked(move a);}",
        "integer operand",
    );
    accepts(
        "const A:u8=u8.checked(B.v);const B:S=S{};struct S{v:i16=i16.checked(42)}const_assert(A==42);",
    );
}

#[test]
fn narrow_runtime_indices_preserve_signedness_destinations_and_zero_sized_bounds() {
    native(
        "static A:[u8;256]=[42;256];fn main()->i32{let a:&[u8;256]=&A;let i:u8=255;return i32.checked(a[i]);}",
    );
    // A mistaken zero extension of negative i8 would otherwise be in bounds.
    for n in [-1, -128] {
        panics(
            &format!(
                "fn main()->i32{{let a:[u8;256]=[42;256];let i:i8={n};return i32.checked(a[i]);}}"
            ),
            "array index out of bounds",
        );
    }
    native(
        "fn bump(i:&mut u16)->u8{*i=0;return 42;}fn main()->i32{var a:[u8;2]=[7,0];var i:u16=1;a[u8.checked(i)]=bump(&mut i);let empty:[unit;1]=[()];let u:unit=empty[u16.checked(i)];if a[0]==7&&a[1]==42&&i==0{return 42;}return 0;}",
    );
    panics(
        "fn main()->i32{let a:[unit;0]=[];let i:u8=0;let u:unit=a[i];return 42;}",
        "array index out of bounds",
    );
    rejects(
        "fn f()->i32{var a:[u8;2]=[1,2];let x:&mut u8=&mut a[u8.checked(1)];let y:&mut u8=&mut a[u16.checked(1)];return i32.checked(*x)+i32.checked(*y);}",
        "conflict",
    );
    native(
        "fn main()->i32{var a:[u8;2]=[20,22];let x:&mut u8=&mut a[u8.checked(0)];let y:&mut u8=&mut a[u16.checked(1)];return i32.checked(*x)+i32.checked(*y);}",
    );
}

#[test]
fn narrow_signed_division_and_native_bitwise_results_are_exact() {
    for ty in ["i8", "i16"] {
        native(&format!(
            "fn q(a:{ty},b:{ty})->{ty}{{return a/b;}}fn r(a:{ty},b:{ty})->{ty}{{return a%b;}}fn main()->i32{{if q(-7,3)==-2&&r(-7,3)==-1&&q(7,-3)==-2&&r(7,-3)==1{{return 42;}}return 0;}}"
        ));
    }
    for (ty, _, _) in &TYPES[..4] {
        native(&format!(
            "fn f(a:{ty},b:{ty})->{ty}{{return ((a|b)&63)^1;}}fn main()->i32{{if f(40,3)==42{{return 42;}}return 0;}}"
        ));
    }
}
