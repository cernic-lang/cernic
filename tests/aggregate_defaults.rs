use cernic::{
    backend::TemporaryDirectory,
    check,
    const_eval::ConstValue,
    ir::{InstructionKind, ValidatedProgram},
    lowering, parser,
    semantic::{CheckedProgram, FieldInitializer},
    source::Source,
};
use std::process::Command;

fn accepts(text: &str) -> CheckedProgram {
    let p = check(&Source::new("defaults", text)).unwrap_or_else(|e| panic!("{e:?}"));
    lowering::lower(&p).unwrap();
    p
}
fn cli(text: &str, commands: &[&str], expected: i32, reason: &str) {
    let dir = TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("defaults.cernic");
    std::fs::write(&path, text).unwrap();
    for command in commands {
        let out = Command::new(env!("CARGO_BIN_EXE_cernic"))
            .arg(command)
            .arg(&path)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(expected), "{command}: {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(reason),
            "{out:?}"
        );
    }
}
fn rejects(text: &str, reason: &str) {
    let Err(e) = check(&Source::new("defaults", text)) else {
        panic!("expected controlled source rejection");
    };
    assert!(e.message.contains(reason), "{e:?}; expected {reason}");
    assert!(e.span.end <= text.len());
    cli(text, &["check"], 1, reason);
}
fn native(text: &str) {
    cli(text, &["check", "ir"], 0, "");
    if cfg!(all(
        target_arch = "x86_64",
        any(
            all(target_os = "windows", target_env = "msvc"),
            all(target_os = "linux", target_env = "gnu")
        )
    )) {
        cli(text, &["run"], 42, "");
    }
}
#[test]
fn dedicated_field_syntax_preserves_spans_and_required_types() {
    let text = "copy struct S{a:i32=42,b:unit=(),c:bool,}";
    let p = parser::parse(text).unwrap();
    let fields = &p.structs[0].fields;
    assert_eq!(
        &text[fields[0].default.as_ref().unwrap().span.start
            ..fields[0].default.as_ref().unwrap().span.end],
        "42"
    );
    assert!(fields[1].default.is_some());
    assert!(fields[2].default.is_none());
    assert!(p.required_constants.is_empty());
    for text in [
        "struct S{x=1}",
        "struct S{x:i32=}",
        "struct S{x:i32=1 y:i32=2}",
        "fn f(x:i32=1)->unit{return;}",
    ] {
        assert!(parser::parse(text).is_err(), "{text}");
        cli(text, &["check"], 1, "Syntax");
    }
}
#[test]
fn defaults_resolve_in_module_context_and_keep_nominal_field_identity() {
    let source = "struct A{x:i32=N}struct B{x:i32=N+1}const N:i32=20;fn main()->i32{let N:i32=999;let a:A=A{};let b:B=B{};return a.x+b.x+1;}";
    let p = accepts(source);
    assert_eq!(p.defaults[&(0, 0)], ConstValue::I32(20));
    assert_eq!(p.defaults[&(1, 0)], ConstValue::I32(21));
    native(source);
    for text in [
        "struct A{x:i32=1,y:i32=x}",
        "struct A{x:i32=self.x}",
        "struct A{x:i32=local}fn f()->unit{let local:i32=42;let a:A=A{};return;}",
    ] {
        rejects(text, "unresolved constant name");
    }
    accepts("const x:i32=42;struct A{x:i32=1,y:i32=x}const A0:A=A{};const_assert(A0.y==42);");
}
#[test]
fn field_eligibility_is_independent_of_copy_and_enclosing_destruction() {
    native(
        "struct P{x:i32=42}struct R{p:P=P{},u:unit=()}drop R(self){}fn main()->i32{let r:R=R{};return r.p.x;}",
    );
    rejects(
        "struct R{x:i32=42}drop R(self){}const C:R=R{};",
        "ineligible constant materialization",
    );
    for ty in ["R", "[R;0]", "[[R;0];0]"] {
        let value = if ty == "R" { "R{x:0}" } else { "[]" };
        rejects(
            &format!("struct R{{x:i32}}drop R(self){{}}struct S{{r:{ty}={value}}}"),
            "ineligible field default",
        );
    }
    rejects("struct S{x:&i32=42}", "reference fields");
    rejects("copy struct S{x:P=P{}}struct P{x:i32=42}", "Copy");
}
#[test]
fn unused_and_overridden_defaults_are_always_evaluated() {
    for tail in [
        "",
        "fn f()->i32{let a:S=S{x:42};return a.x;}",
        "fn f()->unit{return;let a:S=S{x:42};}",
    ] {
        let source = format!("struct S{{x:i32=1/0}}{tail}");
        let e = check(&Source::new("default", &source)).unwrap_err();
        assert!(e.span.end <= source.find('}').unwrap());
        rejects(&source, "division by zero");
    }
    accepts("struct S{x:bool=false&&(1/0==0)}const A:S=S{};const_assert(!A.x);");
    for (value, reason) in [
        ("false&&f()", "unsupported in required constants"),
        ("false&&(missing==0)", "unresolved"),
        ("false&&(1==true)", "incompatible"),
    ] {
        rejects(
            &format!("struct S{{x:bool={value}}}fn f()->bool{{return true;}}"),
            reason,
        );
    }
}
#[test]
fn contextual_typing_exact_intermediates_and_full_width_values() {
    native(
        "const U:u32=4294967295;struct S{x:i64=U,y:u64=18446744073709551615,z:i64=-9223372036854775808,u:unit=(),a:[u64;2]=[U,42]}fn main()->i32{let s:S=S{};if s.x==4294967295&&s.y==18446744073709551615&&s.z== -9223372036854775808&&s.a[0]==4294967295{return 42;}return 0;}",
    );
    for (text, reason) in [
        (
            "const N:i32=2147483647;struct S{x:i64=N+1}",
            "addition overflow",
        ),
        ("const N:i64=42;struct S{x:i32=N}", "incompatible"),
        ("struct S{x:unit=0}", "incompatible"),
        ("struct S{x:[i32;2]=[1]}", "initializer count"),
    ] {
        rejects(text, reason);
    }
}
#[test]
fn precise_omission_edges_accept_d08_override_and_reject_actual_cycle() {
    let p = accepts(
        "struct Config{port:u32=STANDARD.port}const STANDARD:Config=Config{port:8080};const OTHER:Config=Config{};const_assert(OTHER.port==8080);",
    );
    assert_eq!(p.defaults[&(0, 0)], ConstValue::U32(8080));
    let text = "struct Config{port:u32=STANDARD.port}const STANDARD:Config=Config{};";
    rejects(text, "mixed type/value/default dependency cycle");
    let e = check(&Source::new("cycle", text)).unwrap_err();
    assert!(e.message.contains("Config.port") && e.message.contains("STANDARD"));
    assert_eq!(
        e.message,
        check(&Source::new("cycle", text)).unwrap_err().message
    );
}
#[test]
fn forward_mixed_dependencies_and_shared_diamonds_resolve() {
    accepts(
        "struct Buffer{a:[i32;C.n]=[42;C.n]}const B:Buffer=Buffer{};const C:Count=Count{};struct Count{n:i32=N}const N:i32=2;const_assert(B.a[1]==42);",
    );
    accepts(
        "struct S{x:i32=C.x,y:i32=C.x}const C:T=T{};struct T{x:i32=N}const N:i32=42;const S0:S=S{};const_assert(S0.x==S0.y);",
    );
    // Forming S's shape needs a value whose explicit override breaks the default dependency.
    accepts(
        "struct S{a:[i32;N]=[42;N]}const N:i32=C.n;struct T{n:i32=S0.a[0]}const C:T=T{n:1};const S0:S=S{};const_assert(T{}.n==42);",
    );
}
#[test]
fn default_cycles_include_skipped_and_zero_count_constructions() {
    for text in [
        "struct S{x:i32=T{}.x}struct T{x:i32=S{}.x}",
        "struct S{x:bool=false&&S{}.x}",
        "copy struct P{x:i32=S{}.n}struct S{n:i32=42,a:[P;0]=[P{};0]}",
        "struct S{a:[i32;N]=[42;N]}const N:i32=C.a[0];const C:S=S{};",
    ] {
        rejects(text, "dependency cycle");
    }
    accepts("copy struct P{x:i32=S{}.n}struct S{n:i32=42,a:[P;0]=[P{x:0};0]}const S0:S=S{};");
    accepts("struct S{x:bool=false&&S{x:true}.x}const S0:S=S{};");
}
#[test]
fn construction_requires_exactly_one_initializer_for_each_field() {
    accepts(
        "struct S{x:i32=20,y:i32,z:unit=()}const A:S=S{y:22};const_assert(A.x+A.y==42);fn f()->S{return S{y:42,x:0};}",
    );
    for (source, reason) in [
        (
            "struct S{x:i32=1,y:i32}const A:S=S{};",
            "missing initializer field 'y'",
        ),
        (
            "struct S{x:i32=1}const A:S=S{x:1,x:2};",
            "duplicate initializer",
        ),
        (
            "struct S{x:i32=1}fn f()->S{return S{bad:1};}",
            "unknown initializer",
        ),
        (
            "struct S{x:i32=1}fn f()->S{return S{x:true};}",
            "incompatible field",
        ),
        (
            "struct A{x:i32=1}struct B{x:i32=1}struct S{a:A=B{}}",
            "incompatible constant",
        ),
        (
            "struct I{x:i32=1}struct O{i:I}const C:O=O{};",
            "missing initializer",
        ),
        ("struct S{u:unit}const C:S=S{};", "missing initializer"),
    ] {
        rejects(source, reason);
    }
}
#[test]
fn checked_plan_and_ir_preserve_completion_order_and_suppress_overrides() {
    let p =
        accepts("struct S{a:i32=101,b:i32=102,c:i32=103,d:i32=104}fn f()->S{return S{d:4,b:2};}");
    let plan = p.functions[0].constructions.values().next().unwrap();
    assert_eq!(plan.nominal, 0);
    assert_eq!(
        plan.fields.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
        [3, 1, 0, 2]
    );
    assert!(matches!(plan.fields[0].1, FieldInitializer::Explicit(0)));
    assert!(matches!(plan.fields[1].1, FieldInitializer::Explicit(1)));
    assert!(matches!(
        plan.fields[2].1,
        FieldInitializer::Default(ConstValue::I32(101))
    ));
    let ir = lowering::lower(&p).unwrap();
    let dump = ir.program().to_string();
    assert!(!dump.contains("102") && !dump.contains("104"), "{dump}");
    assert!(dump.find("101").unwrap() < dump.find("103").unwrap());
    assert_eq!(ir.program().functions.len(), 1);
    let p = accepts("struct P{x:i32=1}struct S{p:P=P{}}fn f()->S{return S{p:P{x:42}};}");
    let ir = lowering::lower(&p).unwrap();
    let n = ir.program().functions[0]
        .blocks
        .iter()
        .flat_map(|b| &b.instructions)
        .filter(|i| matches!(i.kind, InstructionKind::Construct { .. }))
        .count();
    assert_eq!(n, 2);
}
#[test]
fn explicit_runtime_order_survives_calls_moves_short_circuit_and_replacement() {
    native(
        "struct P{x:i32=1}struct S{a:i32=100,b:i32=200,p:P=P{},yes:bool=true}fn tick(n:&mut i32)->i32{*n=*n+1;return *n;}fn main()->i32{var n:i32=0;let p:P=P{};var s:S=S{b:tick(&mut n),p:move p,a:tick(&mut n),yes:false&&(tick(&mut n)==0)};if s.b!=1||s.a!=2||n!=2{return 0;}s=S{b:tick(&mut n),a:tick(&mut n)};if s.b==3&&s.a==4&&s.p.x==1&&s.yes{return 42;}return 0;}",
    );
    rejects(
        "struct S{x:i32=42}fn t(s:&mut S)->i32{s.x=1;return 2;}fn f()->unit{var s:S=S{};s=S{x:t(&mut s)};return;}",
        "protected destination",
    );
}
#[test]
fn required_explicit_failure_order_is_written_order() {
    rejects(
        "struct S{a:i32=1,b:i32=2}const C:S=S{b:1/0,a:2147483647+1};",
        "division by zero",
    );
    rejects(
        "struct S{a:i32=1,b:i32=2}const C:S=S{a:2147483647+1,b:1/0};",
        "addition overflow",
    );
}
#[test]
fn fresh_noncopy_materialization_covers_all_ordinary_value_contexts() {
    native(
        "struct P{x:i32=42}struct S{p:P=P{},a:[i32;2]=[20,22]}fn make()->S{return S{};}fn take(s:S)->S{return move s;}fn main()->i32{var a:S=make();let b:S=take(S{});let c:S=move a;a=S{};a.p.x=99;let r:&i32=&b.p.x;let t:&i32=&c.p.x;let d:[S;2]=[S{},S{p:P{x:7}}];drop a;let again:S=S{};if *r==42&&*t==42&&d[0].p.x==42&&d[1].p.x==7&&again.a[0]+again.a[1]==42{return 42;}return 0;}",
    );
    rejects(
        "struct P{x:i32=42}fn f()->unit{let a:P=P{};let b:P=a;return;}",
        "non-Copy owner",
    );
    rejects(
        "struct P{x:i32=42}fn f()->i32{var a:P=P{};let r:&i32=&a.x;a.x=1;return *r;}",
        "conflicting access",
    );
}
#[test]
fn required_default_values_keep_numeric_region_and_return_identities() {
    let head = "copy struct D{a:i32=0,b:u64=1,n:i32=2}const D0:D=D{};const_assert(D{}.n==2);";
    native(&format!(
        "{head}fn get(a:&[i32;D0.n])->&i32 from a[D0.b]{{return &a[1];}}fn main()->i32{{var a:[i32;2]=[20,22];let p:&mut i32=&mut a[D0.a];let q:&mut i32=&mut a[D0.b];*p=20;*q=22;let r:&i32=get(&a);return *r+a[0];}}"
    ));
    rejects(
        &format!(
            "{head}fn f()->i32{{var a:[i32;2]=[20,22];let p:&mut i32=&mut a[D0.a];let q:&mut i32=&mut a[0];*p=1;return *q;}}"
        ),
        "conflicting access",
    );
    rejects(
        &format!("{head}fn f()->unit{{let D0:i32=2;let a:[i32;D0.n]=[0,0];return;}}"),
        "runtime-dependent",
    );
}
#[test]
fn repetition_of_defaulted_values_preserves_copy_and_execution_rules() {
    native(
        "copy struct P{x:i32=42}struct S{a:[P;2]=[P{};2],z:[P;0]=[P{};0]}fn tick(n:&mut i32)->P{*n=*n+1;return P{};}fn main()->i32{var n:i32=0;let a:[P;3]=[tick(&mut n);3];let z:[P;0]=[tick(&mut n);0];let s:S=S{};if n==1&&a[2].x==42&&s.a[1].x==42{return 42;}return 0;}",
    );
    for count in [0, 1, 2] {
        rejects(
            &format!("struct P{{x:i32=42}}struct S{{a:[P;{count}]=[P{{}};{count}]}}"),
            "Copy",
        );
        rejects(
            &format!(
                "struct P{{x:i32=42}}fn f()->unit{{let a:[P;{count}]=[P{{}};{count}];return;}}"
            ),
            "Copy",
        );
    }
}
#[test]
fn independent_ir_still_requires_complete_defaulted_constructions() {
    let p = accepts("struct P{x:i32=42,y:unit=()}fn f()->P{return P{};}");
    let mut raw = lowering::lower(&p).unwrap().program().clone();
    ValidatedProgram::new(raw.clone()).unwrap();
    let instruction = raw.functions[0]
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.instructions)
        .find(|i| matches!(i.kind, InstructionKind::Construct { .. }))
        .unwrap();
    let InstructionKind::Construct { fields, .. } = &mut instruction.kind else {
        unreachable!()
    };
    fields.pop();
    let error = ValidatedProgram::new(raw).unwrap_err();
    assert!(
        error.to_string().contains("incomplete aggregate"),
        "{error}"
    );
}
#[test]
fn end_to_end_defaults_example_supports_every_cli_view() {
    let text = include_str!("../examples/aggregate_defaults.cernic");
    cli(text, &["tokens", "ast", "check", "ir"], 0, "");
    native(text);
}

#[test]
fn empty_construction_does_not_steal_empty_control_flow_bodies() {
    native(
        "struct S{yes:bool=true}fn pass(s:S)->bool{return s.yes;}fn main()->i32{let flag:bool=false;var n:i32=0;let r:&mut i32=&mut n;if flag{}*r=1;while flag{}*r=2;if flag{}else{}if true&&flag{}while flag{}if pass(S{})&&pass(S{}){return 42;}return 0;}",
    );
    accepts("struct S{n:i32=0}fn f(b:bool)->unit{if b{}{}while b{}{}return;}");
    accepts(
        "copy struct S{n:i32=0}fn pass(a:[bool;0])->bool{return true;}fn f(b:bool)->unit{if b&&pass([true;S{}.n]){}return;}",
    );
}
fn defaults_count(count: usize) -> String {
    (0..count.div_ceil(1024))
        .map(|s| {
            let fields = (s * 1024..count.min((s + 1) * 1024))
                .map(|f| format!("f{f}:unit=(),"))
                .collect::<String>();
            format!("struct S{s}{{{fields}}}")
        })
        .collect()
}
#[test]
fn default_node_limit_accepts_4096_and_rejects_4097_before_expansion() {
    let p = accepts(&defaults_count(4096));
    assert_eq!(p.defaults.len(), 4096);
    cli(&defaults_count(4096), &["check"], 0, "");
    rejects(
        &defaults_count(4097),
        "field default declaration resource limit exceeded (4096)",
    );
}
#[test]
fn cached_default_results_share_the_declared_value_budget_with_constants() {
    let source = |count| {
        format!(
            "const A:[unit;1024]=[();1024];{}struct S{{a:[unit;1024]=A}}",
            (0..count)
                .map(|i| format!("const C{i}:[unit;1024]=A;"))
                .collect::<String>()
        )
    };
    // 255 results of 1025 subobjects fit; the 256th cached default still pays.
    let p = accepts(&source(253));
    assert_eq!(p.defaults[&(0, 0)], p.constants[0].value);
    rejects(
        &source(254),
        "expanded declared constant values resource limit",
    );
}
#[test]
fn omitted_runtime_defaults_pay_expansion_and_overrides_do_not() {
    let source = |count, override_all| {
        format!(
            "struct S{{a:[unit;1024]=[();1024]}}fn f(a:&[unit;1024])->unit{{{}return;}}",
            (0..count)
                .map(|i| if override_all {
                    format!("let s{i}:S=S{{a:*a}};")
                } else {
                    format!("let s{i}:S=S{{}};")
                })
                .collect::<String>()
        )
    };
    accepts(&source(63, false));
    rejects(
        &source(64, false),
        "cumulative constant materialization/repetition resource limit",
    );
    // Existing runtime Copy is not constant materialization. No omitted-default charge.
    accepts(&source(64, true));
    let nested = "struct P{x:[unit;512]=[();512]}struct S{p:P=P{}}";
    let text = format!(
        "{nested}fn f()->unit{{{}return;}}",
        (0..128)
            .map(|i| format!("let s{i}:S=S{{}};"))
            .collect::<String>()
    );
    rejects(
        &text,
        "cumulative constant materialization/repetition resource limit",
    );
}
fn balanced(mut expressions: Vec<String>, op: &str) -> String {
    while expressions.len() > 1 {
        expressions = expressions
            .chunks(2)
            .map(|c| {
                if c.len() == 1 {
                    c[0].clone()
                } else {
                    format!("({}{}{})", c[0], op, c[1])
                }
            })
            .collect();
    }
    expressions.pop().unwrap()
}
#[test]
fn required_default_parsing_and_work_are_shared_and_bounded() {
    // Balanced syntax permits more than the ordinary 512-node expression limit.
    let expression = balanced(vec!["1".into(); 600], "+");
    accepts(&format!(
        "struct S{{x:i32={expression}}}const_assert(S{{}}.x==600);"
    ));
    let expression = balanced(vec!["1".into(); 1500], "+");
    rejects(&format!("struct S{{x:i32={expression}}}"), "4096");
    let expression = balanced(vec!["1".into(); 512], "+");
    let source = |count| {
        format!(
            "struct S{{{}}}",
            (0..count)
                .map(|i| format!("x{i}:i32={expression},"))
                .collect::<String>()
        )
    };
    accepts(&source(30));
    rejects(&source(70), "cumulative required constant work limit");
    rejects(
        &source(172),
        "cumulative required constant parsing work limit",
    );
}
#[test]
fn omitted_field_edges_share_the_mixed_prerequisite_budget() {
    // Each S{} contributes one shape and 32 omitted-field prerequisites; the
    // Boolean && tree conservatively visits every written construction.
    let fields = (0..32)
        .map(|i| format!("f{i}:bool=true,"))
        .collect::<String>();
    let expression = balanced(vec!["S{}.f0".into(); 128], "&&");
    let source = |count| {
        format!(
            "struct S{{{fields}}}struct T{{{}}}",
            (0..count)
                .map(|i| format!("f{i}:bool={expression},"))
                .collect::<String>()
        )
    };
    accepts(&source(7));
    rejects(&source(8), "mixed dependency edge resource limit");
}
#[test]
fn default_construction_expansion_charges_shared_arena_values() {
    let atom = "P{a:[true;512],b:[true;512]}.a[0]".to_string();
    let source = |count| {
        format!(
            "struct P{{a:[bool;512],b:[bool;512]}}struct S{{x:bool={}}}",
            balanced(vec![atom.clone(); count], "&&")
        )
    };
    accepts(&source(127));
    rejects(
        &source(128),
        "expanded aggregate constant construction resource limit",
    );
}
#[test]
fn defaults_cannot_hide_generated_ir_or_cleanup_expansion() {
    let fields = (0..100).map(|i| format!("f{i}:i32=1,")).collect::<String>();
    let arithmetic = balanced(vec!["0".into(); 120], "+");
    let source = format!(
        "struct S{{{fields}}}{}",
        (0..600)
            .map(|i| format!(
                "fn f{i}()->S{{let x:i32={arithmetic};let y:i32={arithmetic};return S{{}};}}"
            ))
            .collect::<String>()
    );
    rejects(&source, "generated IR instruction resource limit");
    let body = format!(
        "{}{}return 42;",
        (0..32)
            .map(|i| format!("let r{i}:R=R{{}};"))
            .collect::<String>(),
        (0..64)
            .map(|i| format!("if n=={i}{{return 42;}}"))
            .collect::<String>()
    );
    let source = |count| {
        format!(
            "struct R{{u:unit=()}}drop R(self){{}}{}",
            (0..count)
                .map(|i| format!("fn f{i}(n:i32)->i32{{{body}}}"))
                .collect::<String>()
        )
    };
    let p = accepts(&source(1));
    let ir = lowering::lower(&p).unwrap();
    let count: usize = ir
        .program()
        .functions
        .iter()
        .flat_map(|f| &f.blocks)
        .map(|b| b.instructions.len())
        .sum();
    assert_eq!(count, 2820);
    rejects(&source(100), "generated IR instruction resource limit");
}
#[test]
fn cli_deep_default_graph_is_iterative_and_cache_values_are_reused() {
    let chain = |count| {
        format!(
            "{}struct S{count}{{x:i32=42}}",
            (0..count)
                .map(|i| format!("struct S{i}{{x:i32=S{}{{}}.x}}", i + 1))
                .collect::<String>()
        )
    };
    let p = accepts(&chain(1000));
    assert_eq!(p.defaults.len(), 1001);
    assert!(p.defaults.values().all(|v| *v == ConstValue::I32(42)));
    cli(&chain(1000), &["check", "ir"], 0, "");
    // Adding one closing edge creates a genuine cycle, independently of depth.
    let cyclic = (0..1000)
        .map(|i| format!("struct S{i}{{x:i32=S{}{{}}.x}}", (i + 1) % 1000))
        .collect::<String>();
    rejects(&cyclic, "dependency cycle");
}
#[test]
fn cli_combined_default_nesting_and_existing_boundaries() {
    // 60 nominal levels plus a leaf: depth <64, projection length 61 <=64.
    let mut text = "struct S0{x:i32=42}".to_string();
    for i in 1..=60 {
        text += &format!("struct S{i}{{v:S{}=S{}{{}}}}", i - 1, i - 1);
    }
    let path = format!("{}x", "v.".repeat(60));
    text += &format!(
        "const C:S60=S60{{}};struct Result{{n:i32=(((C.{path})))+0,ok:bool=true&&(C.{path}==42)}}fn main()->i32{{let r:Result=Result{{}};if r.ok{{return r.n;}}return 0;}}"
    );
    native(&text);
    let mut expr = "S{}".to_string();
    for _ in 0..60 {
        expr = format!("id({expr})");
    }
    native(&format!(
        "struct S{{x:i32=42}}fn id(s:S)->S{{return move s;}}fn main()->i32{{let s:S={expr};return s.x;}}"
    ));
    let group = format!("{}42{}", "(".repeat(63), ")".repeat(63));
    native(&format!(
        "struct S{{x:i32={group}}}fn main()->i32{{let s:S=S{{}};return s.x;}}"
    ));
    rejects(
        &format!("struct S{{x:i32=({group})}}"),
        "combined parser nesting",
    );
    let chain = vec!["0"; 127].join("+");
    accepts(&format!("struct S{{x:i32={chain}}}"));
    rejects(
        &format!("struct S{{x:i32={chain}+0}}"),
        "expression AST depth",
    );
    let mut expr = "42".to_string();
    for _ in 0..20 {
        expr = format!("take([S{{x:{expr}}};1])");
    }
    native(&format!(
        "copy struct S{{x:i32=42,u:unit=()}}fn take(a:[S;1])->i32{{return a[0].x;}}fn main()->i32{{return {expr};}}"
    ));
}

#[test]
fn cached_defaults_are_not_reevaluated_per_required_construction() {
    let expr = balanced(vec!["true".into(); 256], "&&");
    let source = format!(
        "struct S{{x:bool={expr}}}{}",
        (0..1000)
            .map(|i| format!("const C{i}:S=S{{}};"))
            .collect::<String>()
    );
    let p = accepts(&source);
    assert_eq!(p.defaults.len(), 1);
    assert_eq!(p.defaults[&(0, 0)], ConstValue::Bool(true));
    assert_eq!(p.constants.len(), 1000);
    assert!(
        p.constants
            .iter()
            .all(|c| p.constant_arena.children(c.value) == [ConstValue::Bool(true)])
    );
    // Reexecuting the >700-node default at each use would exceed MAX_WORK.
    cli(&source, &["check"], 0, "");
}

#[test]
fn stored_default_values_share_arena_limits_with_named_values() {
    let source = |count| {
        format!(
            "{}struct S{{a:[unit;1024]=[();1024]}}",
            (0..count)
                .map(|i| format!("const C{i}:[unit;1024]=[();1024];"))
                .collect::<String>()
        )
    };
    accepts(&source(254));
    rejects(&source(255), "stored aggregate constant resource limit");
}
#[test]
fn unsupported_default_operations_do_not_gain_runtime_or_place_semantics() {
    for expression in ["move C", "&C", "*(&C)", "f()"] {
        rejects(
            &format!("const C:i32=42;struct S{{x:i32={expression}}}fn f()->i32{{return 42;}}"),
            "required constants",
        );
    }
    rejects(
        "const C:i32=42;struct S{x:i32=C}fn f()->unit{C=1;return;}",
        "constant",
    );
    accepts("const C:i32=42;struct S{x:i32=C}fn f()->i32{var C:S=S{};C.x=7;return C.x;}");
}
