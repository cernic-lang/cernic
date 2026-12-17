//! Exercise the normal compiler executable's stack, not a larger test-thread stack.
use cernic::{backend::TemporaryDirectory, check, lowering, source::Source};
use std::{
    path::Path,
    process::{Command, Output},
};

fn cli(command: &str, path: &Path) -> Output {
    // output drains both pipes while the child runs, including large IR dumps.
    Command::new(env!("CARGO_BIN_EXE_cernic"))
        .arg(command)
        .arg(path)
        .output()
        .unwrap()
}
fn accepts(text: &str, native: bool) {
    let dir = TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("nested.cernic");
    std::fs::write(&path, text).unwrap();
    for command in ["check", "ir"] {
        let out = cli(command, &path);
        assert!(out.status.success(), "{command}: {out:?}\n{text}");
    }
    if native
        && cfg!(all(
            target_arch = "x86_64",
            any(
                all(target_os = "windows", target_env = "msvc"),
                all(target_os = "linux", target_env = "gnu")
            )
        ))
    {
        let out = cli("run", &path);
        assert_eq!(out.status.code(), Some(42), "native: {out:?}\n{text}");
    }
}
fn rejects(text: &str, reason: &str) {
    let dir = TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("invalid.cernic");
    std::fs::write(&path, text).unwrap();
    for command in ["check", "ir"] {
        let out = cli(command, &path);
        assert_eq!(out.status.code(), Some(1), "{command}: {out:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(reason), "{stderr}");
        assert!(!stderr.contains("implementation error"), "{stderr}");
    }
}
fn nest(mut expr: String, count: usize, open: &str, close: &str) -> String {
    for _ in 0..count {
        expr = format!("{open}{expr}{close}");
    }
    expr
}
fn program(prefix: &str, expr: &str) -> String {
    format!("{prefix}fn main()->i32{{return {expr};}}")
}
const ID: &str = "fn id(a:i32)->i32{return a;}";
const ZERO: &str = "fn take(a:[i32;0])->i32{return 42;}";
#[test]
fn cli_original_nested_zero_repetition_and_call_stack_regressions() {
    accepts(
        &program(ZERO, &nest("42".into(), 16, "take([", ";0])")),
        true,
    );
    accepts(&program(ID, &nest("42".into(), 32, "id(", ")")), true);
}
#[test]
fn cli_positive_mixed_aggregate_and_grouped_nesting() {
    let one = "fn one(a:[i32;1])->i32{return a[0];}";
    accepts(&program(one, &nest("42".into(), 30, "one([", ";1])")), true);
    accepts(
        &program(
            &format!("{ID}{one}"),
            &nest("42".into(), 20, "id(one([", ";1]))"),
        ),
        true,
    );
    accepts(
        &program(
            "copy struct S{x:i32}fn take(a:S)->i32{return a.x;}",
            &nest("42".into(), 30, "take(S{x:", "})"),
        ),
        true,
    );
    accepts(&program(ID, &nest("42".into(), 30, "(id(", "))")), true);
    // Repeated ordinary array constructors use the same contextual element rules.
    accepts(&program(one, &nest("42".into(), 30, "one([", "])")), true);
}
#[test]
fn cli_combined_scope_expression_and_parser_boundaries() {
    accepts(&program(ID, &nest("42".into(), 62, "id(", ")")), true);
    accepts(
        &program(ZERO, &nest("42".into(), 30, "take([", ";0])")),
        true,
    );
    for (operator, literal, ty) in [
        ("+", "0", "i32"),
        ("&&", "true", "bool"),
        ("||", "false", "bool"),
    ] {
        let expr = vec![literal; 127].join(operator);
        let source = format!(
            "fn f()->{ty}{{{}return {expr};{}}}fn main()->i32{{f();return 42;}}",
            "{".repeat(60),
            "}".repeat(60)
        );
        accepts(&source, true);
    }
    let source = format!(
        "fn main()->i32{{{}return 42;{}return 0;}}",
        "if true {".repeat(60),
        "}".repeat(60)
    );
    accepts(&source, true);
    let expr = nest(vec!["0"; 67].join("+"), 60, "id(", ")");
    accepts(&program(ID, &expr), false);
}
#[test]
fn cli_nested_short_circuit_and_repetition_evaluate_once() {
    let expr = nest("true".into(), 30, "yes([", ";1])");
    accepts(
        &format!(
            "fn yes(a:[bool;1])->bool{{return a[0];}}fn main()->i32{{if {expr} && (false || true) {{return 42;}}return 0;}}"
        ),
        true,
    );
    accepts(
        "fn tick(n:&mut i32)->i32{*n=*n+1;return 42;}fn take(a:[i32;0])->i32{return 42;}fn main()->i32{var n:i32=0;let a:[i32;3]=[tick(&mut n);3];let b:[i32;0]=[take([tick(&mut n);0]);0];if n==1{return a[2];}return 0;}",
        true,
    );
}
#[test]
fn cli_excessive_nesting_and_nodes_are_controlled_rejections() {
    rejects(
        &program(ID, &nest("42".into(), 63, "id(", ")")),
        "combined parser nesting resource limit",
    );
    rejects(
        &program(ZERO, &nest("42".into(), 32, "take([", ";0])")),
        "combined parser nesting resource limit",
    );
    rejects(
        &program("", &vec!["0"; 129].join("+")),
        "expression AST depth exceeds the frontend limit (128)",
    );
    fn balanced(n: usize) -> String {
        if n == 1 {
            "0".into()
        } else {
            format!("({}+{})", balanced(n / 2), balanced(n - n / 2))
        }
    }
    accepts(&program("", &format!("{}+42", balanced(169))), true);
    rejects(
        &program("", &balanced(257)),
        "expression exceeds the frontend size limit (512 nodes)",
    );
}
fn cleanup_source(functions: usize) -> String {
    let mut body = (0..32)
        .map(|i| format!("let r{i}:R=R{{u:()}};"))
        .collect::<String>();
    body.push_str(
        &(0..64)
            .map(|i| format!("if n=={i}{{return 42;}}"))
            .collect::<String>(),
    );
    body.push_str("return 42;");
    format!(
        "struct R{{u:unit}}drop R(self){{}}{}",
        (0..functions)
            .map(|i| format!("fn f{i}(n:i32)->i32{{{body}}}"))
            .collect::<String>()
    )
}
#[test]
fn cli_cleanup_expansion_uses_compilation_wide_budget() {
    rejects(
        &cleanup_source(100),
        "generated IR instruction resource limit exceeded (262144)",
    );
}
#[test]
fn cleanup_expansion_valid_counterparts_have_bounded_final_ir() {
    for (functions, expected) in [(1, 2820), (2, 5639)] {
        let text = cleanup_source(functions);
        let checked = check(&Source::new("cleanup", &text)).unwrap();
        let ir = lowering::lower(&checked).unwrap();
        let count: usize = ir
            .program()
            .functions
            .iter()
            .flat_map(|f| &f.blocks)
            .map(|b| b.instructions.len())
            .sum();
        assert_eq!(count, expected);
        assert!(count <= 262_144);
        accepts(&format!("{text}fn main()->i32{{return f0(0);}}"), true);
    }
}

// Nominal declarations keep type syntax shallow while varying semantic projection
// depth. Constants provide native inputs without a deeply nested source initializer.
fn field_fixture(depth: usize) -> String {
    let mut text = "struct R0{x:i32}const C0:R0=R0{x:42};".to_owned();
    for i in 1..depth {
        text.push_str(&format!(
            "struct R{i}{{x:R{}}}const C{i}:R{i}=R{i}{{x:C{}}};",
            i - 1,
            i - 1
        ));
    }
    text
}
fn field_program(depth: usize, expression: &str, body: Option<String>) -> String {
    let last = depth - 1;
    format!(
        "{}fn id(a:i32)->i32{{return a;}}fn zero(a:[i32;0])->i32{{return 42;}}fn one(a:[i32;1])->i32{{return a[0];}}copy struct Boxed{{x:i32}}fn unbox(a:Boxed)->i32{{return a.x;}}fn f(a:&R{last})->i32{{{}}}fn main()->i32{{let a:R{last}=C{last};return f(&a);}}",
        field_fixture(depth),
        body.unwrap_or_else(|| format!("return {expression};"))
    )
}
// Inspect the parsed function's expression, independently of compiler-private
// traversal helpers. The parser itself enforces its combined nesting budget.
fn expression_shape(e: &cernic::ast::Expr) -> (usize, usize) {
    use cernic::ast::{ExprKind, ProjectionKind};
    let mut pending = vec![(e, 1)];
    let (mut nodes, mut depth) = (0, 0);
    while let Some((e, d)) = pending.pop() {
        nodes += 1;
        depth = depth.max(d);
        match &e.kind {
            ExprKind::Group(e) | ExprKind::Unary { operand: e, .. } => pending.push((e, d + 1)),
            ExprKind::Call { arguments, .. } | ExprKind::Array(arguments) => {
                pending.extend(arguments.iter().map(|e| (e, d + 1)))
            }
            ExprKind::Construct { fields, .. } => {
                pending.extend(fields.iter().map(|(_, e)| (e, d + 1)))
            }
            ExprKind::Repeat { value, count } => {
                pending.push((value, d + 1));
                pending.push((count, d + 1));
            }
            ExprKind::Binary { left, right, .. } => {
                pending.push((left, d + 1));
                pending.push((right, d + 1));
            }
            ExprKind::Field { owner, field } => {
                pending.push((owner, d + 1));
                if let ProjectionKind::Index(e) = &field.kind {
                    pending.push((e, d + 1));
                }
            }
            ExprKind::Integer(_) | ExprKind::Name(_) | ExprKind::Boolean(_) => {}
            _ => panic!("unexpected matrix expression"),
        }
    }
    (nodes, depth)
}
#[test]
fn cli_reported_projection_stack_regressions() {
    let leaf = format!("a{}", ".x".repeat(60));
    for (expr, expected_nodes) in [
        (nest(leaf.clone(), 60, "id(", ")"), 121),
        (nest(leaf.clone(), 30, "zero([", ";0])"), 151),
        (nest(leaf.clone(), 30, "one([", ";1])"), 151),
    ] {
        let text = field_program(60, &expr, None);
        let parsed = cernic::parser::parse(&text).unwrap();
        let f = parsed
            .functions
            .iter()
            .find(|f| f.name.text == "f")
            .unwrap();
        let cernic::ast::StatementKind::Return(Some(e)) = &f.body[0].kind else {
            panic!()
        };
        assert_eq!(expression_shape(e), (expected_nodes, 121));
        accepts(&text, true);
    }
    let body = format!("{}return {leaf};{}", "{".repeat(60), "}".repeat(60));
    accepts(&field_program(60, &leaf, Some(body)), true);
}
#[test]
fn cli_projection_combined_boundary_matrix() {
    // (projections, calls, repetitions, groups, constructors, arithmetic terms).
    // These are combined cases, not an assertion that all maxima can coexist.
    for (p, c, r, g, a, b) in [
        (63, 62, 0, 0, 0, 0),
        (60, 20, 10, 10, 5, 0),
        (48, 10, 8, 8, 8, 20),
        (32, 16, 8, 8, 8, 30),
        (60, 0, 0, 60, 0, 0),
        (60, 0, 0, 0, 30, 0),
    ] {
        let mut expr = format!("a{}", ".x".repeat(p));
        expr = nest(expr, a, "unbox(Boxed{x:", "})");
        expr = nest(expr, r, "one([", ";1])");
        expr = nest(expr, g, "(", ")");
        expr = nest(expr, c, "id(", ")");
        expr.push_str(&"+0".repeat(b));
        let text = field_program(p, &expr, None);
        let parsed = cernic::parser::parse(&text).unwrap();
        let f = parsed
            .functions
            .iter()
            .find(|f| f.name.text == "f")
            .unwrap();
        let cernic::ast::StatementKind::Return(Some(e)) = &f.body[0].kind else {
            panic!()
        };
        let (nodes, depth) = expression_shape(e);
        assert!(nodes <= 512 && depth <= 128, "{nodes} {depth}");
        accepts(&text, true);
    }
    let leaf = format!("a{}", ".x".repeat(60));
    accepts(
        &field_program(60, &format!("{}{leaf}", "~".repeat(62)), None),
        true,
    );
    let grouped = format!("(a{} ){}", ".x".repeat(30), ".x".repeat(30));
    accepts(
        &field_program(60, &nest(grouped, 60, "id(", ")"), None),
        true,
    );
    for scope in ["loop{", "if true {"] {
        let body = format!(
            "{}return {leaf};{}{}",
            scope.repeat(60),
            "}".repeat(60),
            if scope == "loop{" { "" } else { "return 0;" }
        );
        accepts(&field_program(60, &leaf, Some(body)), true);
    }
    let boolean = format!(
        "{} && (a{}==42)",
        vec!["true"; 60].join("&&"),
        ".x".repeat(60)
    );
    accepts(
        &field_program(60, "", Some(format!("if {boolean}{{return 42;}}return 0;"))),
        true,
    );
}
#[test]
fn cli_index_and_mixed_projection_chains() {
    let (mut ty, mut value) = ("i32".to_owned(), "42".to_owned());
    for _ in 0..60 {
        ty = format!("[{ty};1]");
        value = format!("[{value}]");
    }
    let expr = nest(format!("a{}", "[0]".repeat(60)), 60, "id(", ")");
    for parameter in [format!("&{ty}"), ty.clone()] {
        let arg = if parameter.starts_with('&') {
            "&a"
        } else {
            "a"
        };
        accepts(
            &format!(
                "{ID}fn f(a:{parameter})->i32{{return {expr};}}fn main()->i32{{let a:{ty}={value};return f({arg});}}"
            ),
            true,
        );
    }
    let mut text = "struct M0{x:i32}const K0:M0=M0{x:42};".to_owned();
    for i in 1..30 {
        text.push_str(&format!(
            "struct M{i}{{x:[M{};1]}}const K{i}:M{i}=M{i}{{x:[K{}]}};",
            i - 1,
            i - 1
        ));
    }
    let path = format!("{}.x", ".x[1-1]".repeat(29));
    let expr = nest(format!("a{path}"), 60, "id(", ")");
    accepts(
        &format!(
            "{text}{ID}fn f(a:&M29)->i32{{return {expr};}}fn main()->i32{{let a:M29=K29;return f(&a);}}"
        ),
        true,
    );
}
#[test]
fn cli_constant_projection_materialization_and_shadowing() {
    let prefix = field_fixture(60);
    let path = ".x".repeat(60);
    let expr = nest(format!("C59{path}"), 60, "id(", ")");
    accepts(&program(&format!("{prefix}{ID}"), &expr), true);
    let selected = format!("C59{}", ".x".repeat(30));
    let tail = ".x".repeat(30);
    accepts(
        &format!(
            "{prefix}fn main()->i32{{let p:R29=(({selected}));var q:R29={selected};q{tail}=0;let moved:R29=move q;let fresh:R29={selected};let r:&i32=&p{tail};if *r==42 && moved{tail}==0 && fresh{tail}==42{{return 42;}}return 0;}}"
        ),
        true,
    );
    let expr = nest(format!("a{path}"), 60, "id(", ")");
    accepts(
        &format!(
            "{prefix}const a:R59=C59;{ID}fn f(a:&R59)->i32{{return {expr};}}fn main()->i32{{var a:R59=C59;a{path}=43;if f(&a)==43{{return 42;}}return 0;}}"
        ),
        true,
    );
    let wide = prefix
        .replace("x:i32", "x:i64")
        .replace("x:42", "x:4294967338");
    accepts(
        &format!(
            "{wide}fn f(a:&R59)->i64{{return a{path};}}fn main()->i32{{let a:R59=C59;if f(&a)==4294967338 && C59{path}==4294967338{{return 42;}}return 0;}}"
        ),
        true,
    );
}
#[test]
fn cli_required_projection_combinations_and_repetition_effects() {
    let prefix = field_fixture(60);
    let path = ".x".repeat(60);
    accepts(
        &format!(
            "{prefix}const Q:i32=C59{path}{};const_assert(Q==42);fn main()->i32{{let a:[i32;Q-41]=[42;Q-41];return a[Q-42];}}",
            "+0".repeat(60)
        ),
        true,
    );
    let mut constructed = "R0{x:42}".to_owned();
    for i in 1..60 {
        constructed = format!("R{i}{{x:{constructed}}}");
    }
    accepts(
        &format!("{prefix}const Q:i32={constructed}{path};fn main()->i32{{return Q;}}"),
        true,
    );
    // Constructor frames and arithmetic frames must also compose safely in the
    // required checker, independently of projection-chain flattening.
    let mut constructed = format!("R0{{x:42{}}}", "+0".repeat(60));
    for i in 1..60 {
        constructed = format!("R{i}{{x:{constructed}}}");
    }
    let source = format!("{prefix}const Q:R59={constructed};fn main()->i32{{return Q{path};}}");
    let parsed = cernic::parser::parse(&source).unwrap();
    assert_eq!(
        expression_shape(&parsed.constants.last().unwrap().value),
        (181, 121)
    );
    accepts(&source, true);
    for (name, count, expected) in [("zero", 0, 0), ("one", 1, 1)] {
        let expr = nest(
            format!("tick(&mut *n,a{path})"),
            28,
            &format!("{name}(["),
            &format!(";{count}])"),
        );
        accepts(
            &format!(
                "{prefix}fn tick(n:&mut i32,v:i32)->i32{{*n=*n+1;return v;}}fn {name}(a:[i32;{count}])->i32{{return 42;}}fn f(a:&R59,n:&mut i32)->i32{{return {expr};}}fn main()->i32{{let a:R59=C59;var n:i32=0;let result:i32=f(&a,&mut n);if result==42 && n=={expected}{{return 42;}}return 0;}}"
            ),
            true,
        );
    }
}
#[test]
fn cli_invalid_projection_components_and_limits() {
    accepts(
        "struct S{x:[i32;2]}fn f(a:&S)->i32{let i:i32=0;return a.x[i];}",
        false,
    );
    rejects(
        &format!("fn f(a:i32)->i32{{return a{};}}", ".x".repeat(65)),
        "projection path resource limit exceeded (64)",
    );
    rejects(
        &format!(
            "fn f(a:i32)->i32{{return {}a{};}}",
            "id(".repeat(63),
            ")".repeat(63)
        ),
        "combined parser nesting resource limit",
    );
    rejects(
        &field_program(
            60,
            &format!("a{}{}", ".x".repeat(60), "+0".repeat(68)),
            None,
        ),
        "expression AST depth exceeds the frontend limit (128)",
    );
    for (body, reason) in [
        ("return a.missing;", "unknown field"),
        (
            "return 42.x;",
            "field access requires a local or parameter owner",
        ),
        ("return a.x[2];", "out of bounds"),
        (
            "let p:P=a.p;return 0;",
            "non-Copy aggregate field extraction",
        ),
        (
            "let p:P=move ((C).p);return 0;",
            "move requires a whole local or parameter place",
        ),
        (
            "let r:&i32=&((C).x[0]);return 0;",
            "named constant is a value, not a local place",
        ),
    ] {
        rejects(
            &format!(
                "struct P{{v:i32}}struct S{{x:[i32;2],p:P}}const C:S=S{{x:[20,22],p:P{{v:42}}}};fn f(a:&S)->i32{{{body}}}"
            ),
            reason,
        );
    }
}
#[test]
fn cli_equivalent_projection_loans_keep_authorization() {
    let prefix = "struct S{x:[i32;2]}const I:[i32;1]=[0];";
    rejects(
        &format!(
            "{prefix}fn main()->i32{{var a:S=S{{x:[20,22]}};let r:&mut i32=&mut a.x[I[0]];let s:&mut i32=&mut a.x[1-1];*r=20;*s=22;return 42;}}"
        ),
        "conflict",
    );
    accepts(
        &format!(
            "{prefix}fn main()->i32{{var a:S=S{{x:[0,0]}};let r:&mut i32=&mut a.x[I[0]];let s:&mut i32=&mut a.x[1];*r=20;*s=22;return a.x[0]+a.x[1];}}"
        ),
        true,
    );
}
