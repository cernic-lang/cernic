use cernic::{
    ast::{BinaryOp, Expr, ExprKind, StatementKind},
    diagnostics::Phase,
    lexer::{self, Kind},
    parser,
    semantic::{Resolution, Type},
    source::{Source, Span},
};
use std::path::Path;

fn fixture(path: &str) -> Source {
    Source::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
}
fn checked(text: &str) -> cernic::semantic::CheckedProgram {
    cernic::check(&Source::new("test.cernic", text)).unwrap()
}

#[test]
fn valid_literal() {
    cernic::check(&fixture("tests/fixtures/valid/literal.cernic")).unwrap();
}

#[test]
fn valid_forward() {
    cernic::check(&fixture("tests/fixtures/valid/forward.cernic")).unwrap();
}

#[test]
fn valid_bindings() {
    cernic::check(&fixture("tests/fixtures/valid/bindings.cernic")).unwrap();
}

#[test]
fn valid_precedence() {
    cernic::check(&fixture("tests/fixtures/valid/precedence.cernic")).unwrap();
}

#[test]
fn valid_booleans() {
    cernic::check(&fixture("tests/fixtures/valid/booleans.cernic")).unwrap();
}

#[test]
fn valid_boundaries() {
    cernic::check(&fixture("tests/fixtures/valid/boundaries.cernic")).unwrap();
}

#[test]
fn valid_unit() {
    cernic::check(&fixture("tests/fixtures/valid/unit.cernic")).unwrap();
}

#[test]
fn valid_widening() {
    cernic::check(&fixture("tests/fixtures/valid/widening.cernic")).unwrap();
}

#[test]
fn valid_defaults() {
    cernic::check(&fixture("tests/fixtures/valid/defaults.cernic")).unwrap();
}

#[test]
fn valid_no_execution() {
    cernic::check(&fixture("tests/fixtures/valid/no_execution.cernic")).unwrap();
}

#[test]
fn rejects_syntax() {
    let source = fixture("tests/fixtures/invalid/syntax.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Syntax);
    assert!(
        diagnostic.message.contains("expected Semi"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_eof() {
    let source = fixture("tests/fixtures/invalid/eof.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Syntax);
    assert!(
        diagnostic.message.contains("end of input"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_comment() {
    let source = fixture("tests/fixtures/invalid/comment.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Lexical);
    assert!(
        diagnostic.message.contains("unterminated"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_unknown_type() {
    let source = fixture("tests/fixtures/invalid/unknown_type.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("unknown or unsupported type"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_undefined() {
    let source = fixture("tests/fixtures/invalid/undefined.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("undefined identifier"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_duplicate_function() {
    let source = fixture("tests/fixtures/invalid/duplicate_function.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("duplicate function"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_duplicate_parameter() {
    let source = fixture("tests/fixtures/invalid/duplicate_parameter.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("duplicate declaration"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_duplicate_local() {
    let source = fixture("tests/fixtures/invalid/duplicate_local.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("duplicate declaration"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_self_reference() {
    let source = fixture("tests/fixtures/invalid/self_reference.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("undefined identifier"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_immutable() {
    let source = fixture("tests/fixtures/invalid/immutable.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(diagnostic.message.contains("immutable"), "{diagnostic:?}");
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_parameter_assignment() {
    let source = fixture("tests/fixtures/invalid/parameter_assignment.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(diagnostic.message.contains("immutable"), "{diagnostic:?}");
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_initializer() {
    let source = fixture("tests/fixtures/invalid/initializer.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("incompatible initializer"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_assignment() {
    let source = fixture("tests/fixtures/invalid/assignment.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("incompatible assignment"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_mixed() {
    let source = fixture("tests/fixtures/invalid/mixed.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("incompatible operand"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_boolean() {
    let source = fixture("tests/fixtures/invalid/boolean.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("Boolean operator"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_argument_count() {
    let source = fixture("tests/fixtures/invalid/argument_count.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("expects 0 arguments"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_argument_type() {
    let source = fixture("tests/fixtures/invalid/argument_type.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("incompatible argument"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_return_type() {
    let source = fixture("tests/fixtures/invalid/return_type.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("incompatible return"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_missing_return() {
    let source = fixture("tests/fixtures/invalid/missing_return.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("missing an explicit return"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_range() {
    let source = fixture("tests/fixtures/invalid/range.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("out of range"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_negative_unsigned() {
    let source = fixture("tests/fixtures/invalid/negative_unsigned.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("signed integer"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_unsupported() {
    let source = fixture("tests/fixtures/invalid/unsupported.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Syntax);
    assert!(
        diagnostic.message.contains("expression statements"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_narrowing() {
    let source = fixture("tests/fixtures/invalid/narrowing.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("no implicit conversion"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_signed_unsigned() {
    let source = fixture("tests/fixtures/invalid/signed_unsigned.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("no implicit conversion"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_default_range() {
    let source = fixture("tests/fixtures/invalid/default_range.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("out of range"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_negative_range() {
    let source = fixture("tests/fixtures/invalid/negative_range.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("out of range"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_huge_literal() {
    let source = fixture("tests/fixtures/invalid/huge_literal.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("out of range"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_undefined_call() {
    let source = fixture("tests/fixtures/invalid/undefined_call.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("undefined function"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_short_circuit() {
    let source = fixture("tests/fixtures/invalid/short_circuit.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("undefined identifier"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_unsupported_character() {
    let source = fixture("tests/fixtures/invalid/unsupported_character.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Lexical);
    assert!(
        diagnostic.message.contains("unsupported character"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_uninitialized() {
    let source = fixture("tests/fixtures/invalid/uninitialized.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("uninitialized"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_trailing_expression() {
    let source = fixture("tests/fixtures/invalid/trailing_expression.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Syntax);
    assert!(
        diagnostic.message.contains("expression statements"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn rejects_local_not_callable() {
    let source = fixture("tests/fixtures/invalid/local_not_callable.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(diagnostic.phase, Phase::Semantic);
    assert!(
        diagnostic.message.contains("not a callable"),
        "{diagnostic:?}"
    );
    assert!(
        diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end <= source.text.len()
    );
    assert!(diagnostic.render(&source).contains(&source.name));
}

#[test]
fn lexer_tracks_utf8_comments_and_exact_operator_spans() {
    let text = "/* 日本語 */\n// comment\nfn x() -> bool { return 12 <= 34 && !false != true; }";
    let tokens = lexer::lex(text).unwrap();
    let integer = tokens.iter().find(|t| t.kind == Kind::Integer).unwrap();
    assert_eq!(&text[integer.span.start..integer.span.end], "12");
    assert!(
        tokens
            .iter()
            .any(|t| t.kind == Kind::Le && &text[t.span.start..t.span.end] == "<=")
    );
    assert_eq!(
        tokens.last().unwrap().span,
        Span::new(text.len(), text.len())
    );
    let d = lexer::lex("/* é */ λ").unwrap_err();
    assert_eq!(d.phase, Phase::Lexical);
    assert_eq!(d.span, Span::new(9, 11));
}

fn shape(expr: &Expr) -> String {
    match &expr.kind {
        ExprKind::Integer(n) => n.clone(),
        ExprKind::Boolean(b) => b.to_string(),
        ExprKind::Binary { op, left, right } => {
            format!("({op:?} {} {})", shape(left), shape(right))
        }
        ExprKind::Group(inner) => shape(inner),
        ExprKind::Unary { op, operand } => format!("({op:?} {})", shape(operand)),
        _ => panic!("unexpected expression"),
    }
}
#[test]
fn parser_precedence_associativity_and_lazy_operators() {
    let program = parser::parse(
        "fn f() -> bool { return 10 - 3 - 2 + 4 * (5 + 6) < 99 == true && !false || false; }",
    )
    .unwrap();
    let StatementKind::Return(Some(expr)) = &program.functions[0].body[0].kind else {
        panic!()
    };
    assert_eq!(
        shape(expr),
        "(ShortCircuitOr (ShortCircuitAnd (Equal (Less (Add (Subtract (Subtract 10 3) 2) (Multiply 4 (Add 5 6))) 99) true) (Not false)) false)"
    );
}
#[test]
fn diagnostics_report_source_line_column_and_span() {
    let source = fixture("tests/fixtures/invalid/initializer.cernic");
    let d = cernic::check(&source).unwrap_err();
    assert_eq!(&source.text[d.span.start..d.span.end], "true");
    let rendered = d.render(&source);
    assert!(rendered.contains(":2:22"), "{rendered}");
    assert!(rendered.contains("^^^^"));
    assert!(rendered.contains("expected i32, found bool"));
    let source = Source::new("unicode.cernic", "/* é */ @\r\n");
    let d = lexer::lex(&source.text).unwrap_err();
    assert!(d.render(&source).contains(":1:9"));
    // Defensive rendering of an externally supplied, invalid byte boundary.
    let d = cernic::diagnostics::Diagnostic::new(Phase::Syntax, Span::new(4, usize::MAX), "test");
    assert!(d.render(&source).contains("test"));
}
#[test]
fn widening_records_preserve_inner_operation_type() {
    let result = checked("fn f(a: i32, b: i64) -> i64 { return (a + a) + b; }");
    let info = &result.functions[0];
    let inner = result.syntax.functions[0].body[0].clone();
    let StatementKind::Return(Some(Expr {
        kind: ExprKind::Binary { left, .. },
        ..
    })) = inner.kind
    else {
        panic!()
    };
    assert!(
        info.expressions
            .iter()
            .any(|e| e.span == left.span && e.ty == Type::I32)
    );
    assert!(
        info.widenings
            .iter()
            .any(|w| w.span == left.span && w.from == Type::I32 && w.to == Type::I64)
    );
    assert!(info.uses.iter().any(|u| u.target == Resolution::Local(0)));
}
#[test]
fn forward_call_has_resolved_function_identity() {
    let result = cernic::check(&fixture("tests/fixtures/valid/forward.cernic")).unwrap();
    assert!(
        result.functions[0]
            .uses
            .iter()
            .any(|u| u.target == Resolution::Function(1))
    );
}
#[test]
fn literals_use_operand_context_in_both_orders_and_call_context() {
    checked(
        "fn f(x: u64) -> bool { return 18446744073709551615 == x && x == 18446744073709551615; }",
    );
    checked("fn f(x: u64) -> u64 { return x; } fn g() -> u64 { return f(18446744073709551615); }");
    let source = Source::new("test", "fn f(x: i32) -> i64 { return x + 2147483648; }");
    assert!(
        cernic::check(&source)
            .unwrap_err()
            .message
            .contains("out of range for i32")
    );
}
#[test]
fn every_integer_boundary_and_lossless_conversion() {
    for (ty, valid, invalid) in [
        ("i32", "2147483647", "2147483648"),
        ("i32", "-2147483648", "-2147483649"),
        ("i64", "9223372036854775807", "9223372036854775808"),
        ("i64", "-9223372036854775808", "-9223372036854775809"),
        ("u32", "4294967295", "4294967296"),
        ("u64", "18446744073709551615", "18446744073709551616"),
    ] {
        checked(&format!("fn f() -> {ty} {{ return {valid}; }}"));
        let source = Source::new(
            "boundary",
            format!("fn f() -> {ty} {{ return {invalid}; }}"),
        );
        assert!(
            cernic::check(&source)
                .unwrap_err()
                .message
                .contains("out of range"),
            "{ty}: {invalid}"
        );
    }
    for from in [Type::I32, Type::I64, Type::U32, Type::U64] {
        for to in [Type::I32, Type::I64, Type::U32, Type::U64] {
            let source = Source::new(
                "conversion",
                format!("fn f(x: {from}) -> {to} {{ return x; }}"),
            );
            let allowed = from == to
                || matches!(
                    (from, to),
                    (Type::I32, Type::I64) | (Type::U32, Type::U64) | (Type::U32, Type::I64)
                );
            assert_eq!(cernic::check(&source).is_ok(), allowed, "{from} -> {to}");
        }
    }
}
#[test]
fn default_integer_type_is_i32_without_destination_context() {
    let result = checked("fn f() -> bool { return 1 == 2; }");
    assert_eq!(
        result.functions[0]
            .expressions
            .iter()
            .filter(|e| e.ty == Type::I32)
            .count(),
        2
    );
}
#[test]
fn malformed_inputs_and_excessive_nesting_are_diagnostics() {
    for text in [
        "fn",
        "fn f(",
        "fn f() ->",
        "fn f() -> unit { return",
        "fn f() -> i32 { return -; }",
        "fn f() -> unit { f(,); }",
    ] {
        assert!(parser::parse(text).is_err(), "{text}");
    }
    let deeply_nested = format!(
        "fn f() -> i32 {{ return {}1{}; }}",
        "(".repeat(1000),
        ")".repeat(1000)
    );
    assert!(
        parser::parse(&deeply_nested)
            .unwrap_err()
            .message
            .contains("nesting")
    );
    let chain = format!("fn f() -> i32 {{ return {}1; }}", "1+".repeat(1000));
    assert!(parser::parse(&chain).is_err());
}
#[test]
fn empty_file_needs_no_entry_point_and_unreachable_code_is_still_checked() {
    checked("");
    checked("// no main\nfn helper() -> unit { return; }");
    let source = Source::new("unreachable", "fn f() -> unit { return; absent(); }");
    assert!(cernic::check(&source).is_err());
}
#[test]
fn bool_comparisons_and_unary_operator_restrictions() {
    for expression in ["true + false", "true < false", "!1", "-true", "true == 1"] {
        let source = Source::new(
            "operators",
            format!("fn f() -> bool {{ return {expression}; }}"),
        );
        assert!(cernic::check(&source).is_err(), "{expression}");
    }
    checked("fn f() -> bool { return true != false; }");
    assert_ne!(BinaryOp::ShortCircuitAnd, BinaryOp::ShortCircuitOr);
}

#[test]
fn mixed_arithmetic_uses_only_an_existing_lossless_operand_type() {
    for a in [Type::I32, Type::I64, Type::U32, Type::U64] {
        for b in [Type::I32, Type::I64, Type::U32, Type::U64] {
            let common = if a == b || b.widens_to(a) {
                Some(a)
            } else if a.widens_to(b) {
                Some(b)
            } else {
                None
            };
            let result = common.unwrap_or(Type::I64);
            for expression in ["a + b", "b + a", "a - b", "a * b", "a / b", "a % b"] {
                let source = Source::new(
                    "mixed",
                    format!("fn f(a: {a}, b: {b}) -> {result} {{ return {expression}; }}"),
                );
                assert_eq!(
                    cernic::check(&source).is_ok(),
                    common.is_some(),
                    "{a}, {b}: {expression}"
                );
            }
            let source = Source::new(
                "comparison",
                format!("fn f(a: {a}, b: {b}) -> bool {{ return a < b; }}"),
            );
            assert_eq!(cernic::check(&source).is_ok(), common.is_some(), "{a}, {b}");
        }
    }
    // The destination must not make incompatible operands compatible.
    let source = Source::new(
        "third type",
        "fn f(a: i32, b: u32) -> i64 { return a + b; }",
    );
    assert!(cernic::check(&source).is_err());
}

#[test]
fn every_truncated_valid_fixture_is_handled_without_panicking() {
    let source = fixture("examples/hello.cernic");
    for (end, _) in source.text.char_indices() {
        let prefix = Source::new("truncated.cernic", &source.text[..end]);
        if let Err(diagnostic) = cernic::check(&prefix) {
            let rendered = diagnostic.render(&prefix);
            assert!(rendered.contains("truncated.cernic"));
        }
    }
}

#[test]
fn syntax_errors_point_at_missing_semicolon_and_end_of_input() {
    let source = fixture("tests/fixtures/invalid/syntax.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(
        &source.text[diagnostic.span.start..diagnostic.span.end],
        "return"
    );
    let source = fixture("tests/fixtures/invalid/eof.cernic");
    let diagnostic = cernic::check(&source).unwrap_err();
    assert_eq!(
        diagnostic.span,
        Span::new(source.text.len(), source.text.len())
    );
    assert!(diagnostic.render(&source).contains('^'));
}

#[test]
fn bitwise_tokens_precedence_and_left_association_are_explicit() {
    assert_eq!(
        lexer::lex("& && | || ^ ~")
            .unwrap()
            .iter()
            .map(|t| t.kind)
            .collect::<Vec<_>>(),
        vec![
            Kind::Amp,
            Kind::AndAnd,
            Kind::Pipe,
            Kind::OrOr,
            Kind::Caret,
            Kind::Tilde,
            Kind::Eof
        ]
    );
    let p = parser::parse("fn f()->i32{return 1|2^3&4;}").unwrap();
    let StatementKind::Return(Some(e)) = &p.functions[0].body[0].kind else {
        panic!()
    };
    let ExprKind::Binary {
        op: BinaryOp::BitOr,
        right,
        ..
    } = &e.kind
    else {
        panic!("{e:?}")
    };
    let ExprKind::Binary {
        op: BinaryOp::BitXor,
        right,
        ..
    } = &right.kind
    else {
        panic!()
    };
    assert!(matches!(
        right.kind,
        ExprKind::Binary {
            op: BinaryOp::BitAnd,
            ..
        }
    ));
    let p = parser::parse("fn f()->i32{return 1^2^3;}").unwrap();
    let StatementKind::Return(Some(e)) = &p.functions[0].body[0].kind else {
        panic!()
    };
    let ExprKind::Binary {
        op: BinaryOp::BitXor,
        left,
        ..
    } = &e.kind
    else {
        panic!()
    };
    assert!(matches!(
        left.kind,
        ExprKind::Binary {
            op: BinaryOp::BitXor,
            ..
        }
    ));
}

#[test]
fn unit_and_repetition_syntax_preserve_grouping_and_array_lists() {
    let p=parser::parse("const U:unit=();const A:[unit;2]=[U;2];const B:[unit;2]=[(),()];fn f()->unit{return (());}").unwrap();
    assert!(matches!(p.constants[0].value.kind, ExprKind::Unit));
    assert!(matches!(p.constants[1].value.kind, ExprKind::Repeat { .. }));
    assert!(matches!(p.constants[2].value.kind, ExprKind::Array(_)));
    let StatementKind::Return(Some(e)) = &p.functions[0].body[0].kind else {
        panic!()
    };
    assert!(matches!(e.kind, ExprKind::Group(_)));
    for source in [
        "const U:unit=(,);",
        "const U:unit=((),());",
        "const A:[i32;2]=[1;];",
        "const A:[i32;2]=[1;2,];",
        "const A:[i32;2]=[1,2;2];",
    ] {
        assert!(parser::parse(source).is_err(), "{source}");
    }
}
