use cernic::{
    check,
    integer::literal_magnitude,
    lexer::{self, Kind},
    parser,
    source::Source,
};
use std::process::Command;
fn cli(text: &str, command: &str) -> std::process::Output {
    let d = cernic::backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = d.path().join("literal.cernic");
    std::fs::write(&path, text).unwrap();
    Command::new(env!("CARGO_BIN_EXE_cernic"))
        .args([command])
        .arg(path)
        .output()
        .unwrap()
}
fn accept(text: &str) {
    let p = check(&Source::new("literals", text)).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    cernic::lowering::lower(&p).unwrap();
}
fn reject(text: &str, reason: &str) {
    let out = cli(text, "check");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(reason),
        "{out:?}"
    );
}
fn spelling(n: u128, radix: u32) -> String {
    let s = match radix {
        16 => format!("{n:X}"),
        8 => format!("{n:o}"),
        2 => format!("{n:b}"),
        _ => n.to_string(),
    };
    let mut out = String::from(match radix {
        16 => "0x",
        8 => "0o",
        2 => "0b",
        _ => "",
    });
    for (i, c) in s.chars().enumerate() {
        if i != 0 && (s.len() - i).is_multiple_of(4) {
            out.push('_');
        }
        out.push(c);
    }
    out
}
#[test]
fn radix_tokens_preserve_spelling_boundaries_and_operator_spans() {
    let text =
        "/* é */0xFF+1 0b10<<1 0o52==42 0x10/*c*/>>2 0x10//c\n<= >= < > _100 _value value_100";
    let tokens = lexer::lex(text).unwrap();
    let integers: Vec<_> = tokens
        .iter()
        .filter(|t| t.kind == Kind::Integer)
        .map(|t| &text[t.span.start..t.span.end])
        .collect();
    assert_eq!(
        integers,
        ["0xFF", "1", "0b10", "1", "0o52", "42", "0x10", "2", "0x10"]
    );
    for (kind, spelling) in [
        (Kind::ShiftLeft, "<<"),
        (Kind::ShiftRight, ">>"),
        (Kind::Le, "<="),
        (Kind::Ge, ">="),
        (Kind::Lt, "<"),
        (Kind::Gt, ">"),
    ] {
        let t = tokens.iter().find(|t| t.kind == kind).unwrap();
        assert_eq!(&text[t.span.start..t.span.end], spelling);
    }
    let p = parser::parse("const X:u16=0xAB_cd;").unwrap();
    assert!(matches!(&p.constants[0].value.kind,cernic::ast::ExprKind::Integer(s) if s=="0xAB_cd"));
    accept("fn main()->i32{let _100:i32=20;let value_100:i32=22;return _100+value_100;}");
}
#[test]
fn malformed_literals_are_single_lexical_diagnostics() {
    for (text, reason) in [
        ("0x", "missing"),
        ("0b", "missing"),
        ("0o", "missing"),
        ("0xG1", "invalid digit"),
        ("0b102", "invalid digit"),
        ("0o89", "invalid digit"),
        ("0x_FF", "separator"),
        ("1__000", "separator"),
        ("100_", "separator"),
        ("0xFF_", "separator"),
        ("0b_1010", "separator"),
        ("0o7__55", "separator"),
        ("0x__", "separator"),
        ("0b1_2", "separator"),
        ("123abc", "suffix"),
        ("42u8", "suffix"),
        ("0XFF", "uppercase"),
        ("0B1010", "uppercase"),
        ("0O755", "uppercase"),
    ] {
        let e = lexer::lex(text).unwrap_err();
        assert_eq!(e.phase, cernic::diagnostics::Phase::Lexical);
        assert_eq!((e.span.start, e.span.end), (0, text.len()));
        assert!(e.message.contains(reason), "{e:?}");
        reject(&format!("const X:u64={text};"), reason);
    }
}
#[test]
fn all_integer_ranges_and_signed_minima_work_in_every_base() {
    for (ty, bits, signed) in [
        ("i8", 8, true),
        ("u8", 8, false),
        ("i16", 16, true),
        ("u16", 16, false),
        ("i32", 32, true),
        ("u32", 32, false),
        ("i64", 64, true),
        ("u64", 64, false),
    ] {
        let hi = (1u128 << (bits - u32::from(signed))) - 1;
        for radix in [10, 16, 8, 2] {
            for n in [0, 1, hi, hi / 2] {
                let s = spelling(n, radix);
                assert_eq!(literal_magnitude(&s).unwrap(), n as u64);
                accept(&format!("const A:{ty}={s};const_assert(A=={n});"));
            }
            reject(
                &format!("const A:{ty}={};", spelling(hi + 1, radix)),
                "out of range",
            );
            if signed {
                let minmag = 1u128 << (bits - 1);
                let s = spelling(minmag, radix);
                accept(&format!("const A:{ty}=-{s};const_assert(A==-{minmag});"));
                reject(&format!("const A:{ty}=-({s});"), "out of range");
                reject(
                    &format!("const A:{ty}=-{};", spelling(minmag + 1, radix)),
                    "out of range",
                );
                accept(&format!("const A:{ty}=-{};", spelling(1, radix)));
            } else {
                reject(
                    &format!("const A:{ty}=-{};", spelling(1, radix)),
                    "requires a signed integer",
                );
            }
        }
    }
}
#[test]
fn literal_context_defaulting_and_mathematical_identity_are_preserved() {
    accept(
        "const A:i32=00755;const B:i32=0o755;const_assert(A==755);const_assert(B==493);const_assert(0xFF==0b1111_1111);const_assert(0o377==255);const A0:i32=0_0;const B0:i32=0x0_0;",
    );
    reject("const A:i8=0xFF;", "out of range for i8");
    accept("const A:i8=i8.wrapping(0xFF);const_assert(A==-1);");
    reject(
        "const A:u64=u64.checked(0xFFFF_FFFF);",
        "out of range for i32",
    );
    reject("const_assert(true||0xFFFF_FFFF==0);", "out of range");
    accept(
        "const A:u64=0xFFFF_FFFF_FFFF_FFFF;const B:u64=0o1_777_777_777_777_777_777_777;const_assert(A==B);",
    );
}
#[test]
fn long_literals_have_linear_checked_processing_without_digit_caps() {
    for prefix in ["", "0x", "0b", "0o"] {
        let plain = format!("{prefix}{}1", "0".repeat(100_000));
        let separated = format!("{prefix}{}1", "0_".repeat(100_000));
        assert_eq!(literal_magnitude(&plain), Ok(1));
        assert_eq!(literal_magnitude(&separated), Ok(1));
        accept(&format!("const X:u64={separated};"));
        for tail in ["_", "__1"] {
            let bad = format!("{plain}{tail}");
            assert!(lexer::lex(&bad).unwrap_err().message.contains("separator"));
        }
    }
    for s in [
        "18446744073709551616",
        "0x10000000000000000",
        "0b10000000000000000000000000000000000000000000000000000000000000000",
        "0o2000000000000000000000",
    ] {
        assert!(lexer::lex(s).is_ok(), "range is checked after spelling");
        let source = Source::new("range", format!("const X:u64={s};"));
        assert_eq!(
            check(&source).unwrap_err().phase,
            cernic::diagnostics::Phase::Semantic
        );
        reject(&format!("const X:u64={s};"), "magnitude out of range");
    }
    let overflow_then_bad_digit = format!("0b{}2", "1".repeat(100_000));
    assert!(
        lexer::lex(&overflow_then_bad_digit)
            .unwrap_err()
            .message
            .contains("invalid digit")
    );
    reject(
        &format!("const X:u64={};", "9".repeat(100_000)),
        "magnitude out of range",
    );
    reject(
        &format!("const X:u64=0b{}2;", "0".repeat(100_000)),
        "invalid digit",
    );
}
#[test]
fn equivalent_radix_values_execute_with_full_width_comparisons() {
    let mut text = String::from("fn main()->i32{");
    for (ty, bits, signed) in [
        ("i8", 8, true),
        ("u8", 8, false),
        ("i16", 16, true),
        ("u16", 16, false),
        ("i32", 32, true),
        ("u32", 32, false),
        ("i64", 64, true),
        ("u64", 64, false),
    ] {
        let n = (1u128 << (bits - u32::from(signed))) - 1;
        for radix in [10, 16, 8, 2] {
            text += &format!(
                "{{let a:{ty}={};if a!={n}{{return 0;}}}}",
                spelling(n, radix)
            );
        }
    }
    text += "return 42;}";
    if cfg!(all(
        target_arch = "x86_64",
        any(
            all(target_os = "windows", target_env = "msvc"),
            all(target_os = "linux", target_env = "gnu")
        )
    )) {
        let out = cli(&text, "run");
        assert_eq!(out.status.code(), Some(42), "{out:?}");
    } else {
        accept(&text);
    }
}
