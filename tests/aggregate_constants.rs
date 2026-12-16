use cernic::{check, const_eval::ConstValue, lowering, semantic::CheckedProgram, source::Source};
fn accepts(text: &str) -> CheckedProgram {
    let p =
        check(&Source::new("aggregate-constant", text)).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    lowering::lower(&p).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    p
}
fn rejects(text: &str, reason: &str) {
    let e = check(&Source::new("aggregate-constant", text)).unwrap_err();
    assert!(
        e.message.contains(reason),
        "{e:?}; expected {reason}\n{text}"
    );
    assert!(!e.message.contains("implementation error"), "{e:?}");
    assert!(e.span.end <= text.len());
    let dir = cernic::backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let file = dir.path().join("invalid.cernic");
    std::fs::write(&file, text).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_cernic"))
        .arg("check")
        .arg(file)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(reason),
        "{out:?}"
    );
}
const POINT: &str = "struct P{x:i32,y:i64}const O:P=P{x:20,y:22};";
#[test]
fn unit_literal_keeps_existing_type_and_representation() {
    let p = accepts(
        "const U:unit=();struct S{u:unit}const V:S=S{u:U};const A:[unit;2]=[();2];fn pass(u:unit)->unit{return u;}fn f()->unit{let u:unit=pass(());let a:[unit;0]=[u;0];return V.u;}",
    );
    assert_eq!(p.constants[0].value, ConstValue::Unit);
    for (text, reason) in [
        ("const X:bool=()==();", "integer operands"),
        ("fn f()->i32{return ();}", "incompatible return"),
        ("const X:unit=1;", "incompatible constant"),
        ("const X:unit=((),());", "RParen"),
        ("const X:unit=~();", "integer"),
    ] {
        rejects(text, reason);
    }
}
#[test]
fn materialization_eligibility_is_independent_of_copy() {
    accepts(&format!(
        "{POINT}fn f()->unit{{var a:P=O;let b:P=O;let c:P=move a;a=O;let r:&P=&b;let n:i32=r.x;drop c;let d:P=O;return;}}"
    ));
    rejects(
        &format!("{POINT}fn f()->unit{{let a:P=O;let b:P=a;return;}}"),
        "non-Copy owner",
    );
    accepts("copy struct P{x:i32}const O:P=P{x:42};fn f()->i32{let a:P=O;let b:P=a;return b.x;}");
    let p = accepts(
        "struct P{x:i32}const A:[P;2]=[P{x:20},P{x:22}];const B:[P;0]=[];fn f()->[P;2]{return A;}",
    );
    assert!(p.functions[0].locals.is_empty());
    assert!(
        lowering::lower(&p).unwrap().program().functions[0]
            .places
            .is_empty()
    );
}
#[test]
fn recursive_materialization_excludes_destructors_even_in_empty_arrays() {
    for source in [
        "struct R{x:i32}const X:R=R{x:0};drop R(self){}",
        "struct R{x:i32}struct S{r:R}const X:S=S{r:R{x:0}};drop R(self){}",
        "struct R{x:i32}const X:[R;0]=[];drop R(self){}",
        "struct R{x:i32}struct S{r:[R;0]}const X:S=S{r:[]};drop R(self){}",
        "const X:&i32=42;",
    ] {
        rejects(source, "ineligible constant materialization");
    }
    rejects("struct S{r:&i32}const X:[S;0]=[];", "reference fields");
    accepts("struct R{x:i32}drop R(self){}fn f()->unit{let a:[R;0]=[];return;}");
}
#[test]
fn mixed_type_value_prerequisites_allow_forward_and_unrelated_shapes() {
    let p = accepts(
        "struct B{a:[i32;D[0]]}const C:B=B{a:[7;D[0]]};const D:[i32;2]=[2,4];const N:i32=C.a[1];const_assert(N==7);fn f()->B{return C;}",
    );
    assert_eq!(p.constants[2].value, ConstValue::I32(7));
    accepts(
        "const N:i32=Q.x;struct P{a:[i32;N]}const Q:S=S{x:2};struct S{x:i32}const Z:P=P{a:[20,22]};fn f()->i32{return Z.a[0]+Z.a[1];}",
    );
    accepts("const X:i32=P{a:[20,22]}.a[1];struct P{a:[i32;2]}const_assert(X==22);");
    accepts("const X:P=Y;const Y:P=P{x:42};struct P{x:i32}const Z:P=Y;const_assert(X.x==Z.x);");
}
#[test]
fn mixed_and_conservative_cycles_are_rejected_deterministically() {
    for source in [
        "const N:i32=A[0];const A:[i32;N]=[1];",
        "struct S{a:[i32;N]}const N:i32=V.a[0];const V:S=S{a:[1]};",
        "const A:[i32;0]=[B[0];0];const B:[i32;1]=[A[0]];",
        "const A:bool=false&&B.x;const B:S=S{x:A};struct S{x:bool}",
        "const N:i32=A[0];const A:[i32;1]=[0;N];",
    ] {
        rejects(source, "dependency cycle");
        let a = check(&Source::new("a", source)).unwrap_err();
        let b = check(&Source::new("a", source)).unwrap_err();
        assert_eq!(a.message, b.message);
        assert_eq!(a.span, b.span);
    }
    rejects("struct S{a:[S;0]}", "recursive by-value");
    rejects("struct S{t:T}struct T{s:S}", "recursive by-value");
}
#[test]
fn aggregate_construction_checks_fields_shapes_and_adaptation() {
    let p = accepts(
        "struct P{x:i64,y:u64}const A:u32=4294967295;const P0:P=P{y:A,x:A};const A0:[[P;1];1]=[[P0]];const X:u64=A0[0][0].y;const_assert(X==4294967295);",
    );
    assert_eq!(p.constants[3].value, ConstValue::U64(4294967295));
    for (source, reason) in [
        (
            "struct P{x:i32,y:i32}const O:P=P{x:1};",
            "missing initializer",
        ),
        (
            "struct P{x:i32}const O:P=P{x:1,x:2};",
            "duplicate initializer",
        ),
        ("struct P{x:i32}const O:P=P{y:1};", "unknown initializer"),
        (
            "struct P{x:i32}const O:P=P{x:true};",
            "incompatible constant",
        ),
        (
            "struct P{x:i32}struct Q{x:i32}const O:P=Q{x:1};",
            "incompatible constant",
        ),
        ("const A:[i32;2]=[1];", "initializer count"),
        ("const A:[i32;2]=[1,true];", "incompatible constant"),
        (
            "const A:[i32;1]=[1];const B:[i64;1]=A;",
            "incompatible constant",
        ),
    ] {
        rejects(source, reason);
    }
    // Failure order follows written initializers, not declaration layout.
    rejects(
        "struct P{x:i32,y:i32}const O:P=P{y:1%0,x:1/0};",
        "remainder by zero",
    );
    rejects("const A:[i32;2]=[1%0,1/0];", "remainder by zero");
}
#[test]
fn constant_projections_materialize_only_selected_typed_values() {
    let p = accepts(
        "struct P{x:i32}struct L{a:P,b:P}const L0:L=L{a:P{x:20},b:P{x:22}};const A:[L;1]=[L0];fn f()->P{return ((A)[0]).b;}",
    );
    let ir = lowering::lower(&p).unwrap();
    let instructions = &ir.program().functions[0].blocks[0].instructions;
    assert_eq!(
        instructions
            .iter()
            .filter(|i| matches!(i.kind, cernic::ir::InstructionKind::Construct { .. }))
            .count(),
        1
    );
    assert_eq!(p.functions[0].materializations.len(), 1);
    for (source, reason) in [
        ("const A:[i32;1]=[42];const B:i32=A[1];", "out of bounds"),
        ("const A:[i32;1]=[42];const B:i32=A[-1];", "negative final"),
        (
            "const A:[i32;1]=[42];const B:i32=A[true];",
            "integer result",
        ),
        (
            "struct P{x:i32}const A:P=P{x:42};const B:i32=A.y;",
            "unknown field",
        ),
        ("const A:i32=42;const B:i32=A.x;", "requires a struct"),
        (
            "const A:[i32;1]=[42];const B:u64=A.len;",
            "requires a struct",
        ),
    ] {
        rejects(source, reason);
    }
    accepts(
        "struct P{len:i32}const A:P=P{len:42};const_assert(A.len==42);fn f()->i32{return A.len;}",
    );
}
#[test]
fn aggregate_eligibility_and_static_projection_checks_cover_skipped_branches() {
    accepts("struct P{x:i32}const B:bool=false&&(P{x:1/0}.x==0);const_assert(!B);");
    rejects(
        "struct P{x:i32}const B:bool=false&&(P{x:1}.missing==0);",
        "unknown field",
    );
    rejects(
        "const A:[i32;1]=[1];const B:bool=false&&(A[2]==0);",
        "out of bounds",
    );
    rejects("const A:[i32;0]=[unknown();0];", "function calls");
    rejects("const A:[i32;0]=[true;0];", "incompatible constant");
    accepts("const A:[i32;0]=[1/0;0];const B:[i32;1]=[42;1];const_assert(B[0]==42);");
    rejects("const A:[i32;1]=[1/0;1];", "division by zero");
}
#[test]
fn constant_places_and_wrapped_projections_remain_forbidden() {
    for body in [
        "O=P{x:0,y:0};",
        "O.x=0;",
        "(O.x)=0;",
        "let a:P=move (O);",
        "let n:i32=move ((O).x);",
        "drop (O);",
        "drop ((O).x);",
        "let r:&P=&O;",
        "let r:&i32=&((O).x);",
        "let r:&mut i32=&mut O.x;",
    ] {
        let reason = match body {
            "let n:i32=move ((O).x);" => "move requires a whole local or parameter place",
            "drop ((O).x);" => "drop requires a whole local or parameter",
            _ => "named constant is a value, not a local place",
        };
        rejects(&format!("{POINT}fn f()->unit{{{body}return;}}"), reason);
    }
    accepts(&format!(
        "{POINT}fn f()->i32{{var O:P=O;O.x=42;let r:&i32=&O.x;return *r;}}"
    ));
    rejects(
        &format!("{POINT}fn f()->i32{{let O:P=O;let a:[i32;O.x];return 0;}}"),
        "runtime-dependent",
    );
    rejects(
        "struct P{x:i32}fn f()->i32{return P{x:42}.x;}",
        "local or parameter owner",
    );
}
#[test]
fn repetition_requires_copy_at_zero_one_and_many() {
    for n in [0, 1, 2] {
        rejects(&format!("{POINT}const A:[P;{n}]=[O;{n}];"), "Copy element");
        rejects(
            &format!("{POINT}fn f()->unit{{let a:[P;{n}]=[O;{n}];return;}}"),
            "Copy element",
        );
    }
    accepts(&format!(
        "{POINT}const A:[P;2]=[O,O];fn f()->[P;2]{{return [O,O];}}"
    ));
    accepts(
        "copy struct P{x:i32}const O:P=P{x:42};const A:[[P;2];2]=[[O;2];2];fn f()->[P;2]{return [A[0][0];2];}",
    );
    for (source, reason) in [
        (
            "fn f()->unit{let a:[i32;2]=[1;1];return;}",
            "count does not match",
        ),
        ("const A:[i32;0]=[1;-1];", "negative final"),
        ("const A:[i32;0]=[1;true];", "integer result"),
        (
            "fn f(n:i32)->unit{let a:[i32;2]=[1;n];return;}",
            "runtime-dependent",
        ),
    ] {
        rejects(source, reason);
    }
}
#[test]
fn zero_repetition_checks_ownership_without_propagating_executed_effects() {
    accepts(
        "fn take(x:i32)->i32{return x;}fn f()->i32{let x:i32=42;let a:[i32;0]=[take(move x);0];return x;}",
    );
    accepts(
        "fn touch(x:&mut i32)->i32{*x=1;return 0;}fn f()->i32{var x:i32=42;let a:[i32;0]=[touch(&mut x);0];let p:&mut i32=&mut x;return *p;}",
    );
    for (source, reason) in [
        (
            "fn f()->unit{let x:i32;let a:[i32;0]=[x;0];return;}",
            "uninitialized",
        ),
        (
            "fn f()->unit{let x:i32=42;drop x;let a:[i32;0]=[x;0];return;}",
            "destroyed",
        ),
        (
            "fn f()->unit{let x:i32=42;let y:i32=move x;let a:[i32;0]=[x;0];return;}",
            "moved",
        ),
        (
            "fn touch(x:&mut i32,y:&i32)->i32{return *x+*y;}fn f()->i32{var x:i32=42;let r:&i32=&x;let a:[i32;0]=[touch(&mut x,r);0];return *r;}",
            "conflicting access",
        ),
        (
            "fn f()->unit{let a:[i32;0]=[missing();0];return;}",
            "undefined function",
        ),
    ] {
        rejects(source, reason);
    }
}
#[test]
fn projected_constants_keep_canonical_regions_and_return_contracts() {
    let head = "const D:[u64;2]=[0,1];const I:i32=0;";
    accepts(&format!(
        "{head}fn get(a:&[i32;2])->&i32 from a[D[1]]{{return &a[1];}}fn f()->i32{{var a:[i32;2]=[20,22];let p:&mut i32=&mut a[I];let q:&mut i32=&mut a[D[1]];*p=20;*q=22;let r:&i32=get(&a);return *r+a[0];}}"
    ));
    rejects(
        &format!(
            "{head}fn f()->i32{{var a:[i32;2]=[20,22];let p:&mut i32=&mut a[I];let q:&mut i32=&mut a[D[0]];*p=1;return *q;}}"
        ),
        "conflicting access",
    );
    rejects(
        &format!("{head}fn get(a:&[i32;2])->&i32 from a[D[0]]{{return &a[1];}}"),
        "declared origin",
    );
    let helper = "fn update(p:&mut i32)->i32{*p=1;return 22;}";
    rejects(
        &format!(
            "{head}{helper}fn f()->i32{{var a:[i32;2]=[20,22];a[I]=update(&mut a[D[0]]);return 0;}}"
        ),
        "protected destination",
    );
    accepts(&format!(
        "{head}{helper}fn f()->i32{{var a:[i32;2]=[20,22];a[I]=update(&mut a[D[1]]);return a[0];}}"
    ));
    rejects(
        &format!(
            "{head}fn f()->i32{{var a:[i32;2]=[20,22];let p:&mut [i32;2]=&mut a;let c:&i32=&p[D[0]];return a[D[1]]+*c;}}"
        ),
        "conflicting access",
    );
}
#[test]
fn aggregate_materialization_example_checks_and_lowers() {
    accepts(include_str!("../examples/aggregate_constants.cernic"));
}

#[test]
fn zero_count_does_not_bypass_destination_protection() {
    rejects(
        "fn take(a:[i32;0])->i32{return 42;}fn mark(s:&mut i32)->i32{*s=0;return 1;}fn f()->i32{var x:i32=20;x=take([mark(&mut x);0]);return x;}",
        "protected destination",
    );
}
#[test]
fn aggregate_value_storage_and_expansion_have_independent_budgets() {
    let arrays = |count| {
        (0..count)
            .map(|i| format!("const A{i}:[unit;1024]=[();1024];"))
            .collect::<String>()
    };
    accepts(&arrays(255));
    rejects(&arrays(256), "stored aggregate constant resource limit");
    let shared = |count| {
        format!(
            "const L:[i32;512]=[1;512];{}",
            (0..count)
                .map(|i| format!("const A{i}:[[i32;512];2]=[L,L];"))
                .collect::<String>()
        )
    };
    accepts(&shared(254));
    rejects(
        &shared(255),
        "expanded aggregate constant construction resource limit",
    );
    rejects(
        "const A:[[i32;1024];2]=[[1;1024];2];",
        "aggregate component resource limit",
    );
    accepts("const A:[i32;1024]=[1;1024];const B:[i32;1024]=A;const_assert(B[1023]==1);");
}
#[test]
fn cached_values_and_repetitions_charge_runtime_expansion() {
    let source = |count| {
        format!(
            "const A:[unit;1024]=[();1024];fn f()->unit{{{}return;}}",
            (0..count)
                .map(|i| format!("let x{i}:[unit;1024]=A;"))
                .collect::<String>()
        )
    };
    accepts(&source(63));
    rejects(
        &source(64),
        "cumulative constant materialization/repetition resource limit",
    );
    let source = |count| {
        format!(
            "fn f()->unit{{{}return;}}",
            (0..count)
                .map(|i| format!("let x{i}:[unit;1024]=[();1024];"))
                .collect::<String>()
        )
    };
    accepts(&source(63));
    rejects(
        &source(64),
        "cumulative constant materialization/repetition resource limit",
    );
}
#[test]
fn mixed_dependency_and_projection_depth_are_bounded() {
    let chain = |count| {
        let mut text = format!("const C{count}:i32=1;");
        for i in 0..count {
            text += &format!(
                "const C{i}:i32=P{i}{{a:[C{}]}}.a[0];struct P{i}{{a:[i32;1]}}",
                i + 1
            );
        }
        text + "const_assert(C0==1);"
    };
    accepts(&chain(128));
    rejects(&chain(700), "aggregate type formation work resource limit");
    let mut text = "struct P0{x:i32}".to_string();
    let mut value = format!(
        "P0{{x:{}}}",
        std::iter::repeat_n("0", 70).collect::<Vec<_>>().join("+")
    );
    for i in 1..50 {
        text += &format!("struct P{i}{{p:P{}}}", i - 1);
        value = format!("P{i}{{p:{value}}}");
    }
    text += &format!(
        "const V:P49={value};const X:i32=V{}.x;const_assert(X==0);",
        ".p".repeat(49)
    );
    accepts(&text);
    let dir = cernic::backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("deep.cernic");
    std::fs::write(&path, &text).unwrap();
    for command in ["check", "ast"] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_cernic"))
            .arg(command)
            .arg(&path)
            .output()
            .unwrap();
        assert!(out.status.success(), "{command}: {out:?}");
    }
}

#[test]
fn cached_declaration_aliases_charge_expanded_semantic_values() {
    let source = |count| {
        format!(
            "const A:[unit;1024]=[();1024];{}",
            (0..count)
                .map(|i| format!("const B{i}:[unit;1024]=A;"))
                .collect::<String>()
        )
    };
    accepts(&source(254));
    rejects(
        &source(255),
        "expanded declared constant values resource limit",
    );
}
#[test]
fn generated_ir_exhaustion_is_a_source_diagnostic() {
    let expression = std::iter::repeat_n("0", 100).collect::<Vec<_>>().join("+");
    let source = |count| {
        (0..count)
            .map(|i| format!("fn f{i}()->i32{{return {expression};}}"))
            .collect::<String>()
    };
    accepts(&source(2));
    let text = source(800);
    rejects(&text, "generated IR instruction resource limit");
    let error = check(&Source::new("ir-limit", &text)).unwrap_err();
    assert!(error.span.start > 0);
}
