use cernic::{backend::TemporaryDirectory, check, lowering, source::Source};
use std::process::{Command, Output};
#[path = "support/process.rs"]
mod process;
fn cli(text: &str, command: &str) -> Output {
    let dir = TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("payload.cernic");
    std::fs::write(&path, text).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_cernic"));
    cmd.arg(command).arg(path).current_dir(dir.path());
    process::bounded(cmd)
}
fn accepts(text: &str) {
    lowering::lower(
        &check(&Source::new("payload", text)).unwrap_or_else(|e| panic!("{e:?}\n{text}")),
    )
    .unwrap();
}
fn rejects(text: &str, reason: &str) {
    let out = cli(text, "check");
    assert_eq!(out.status.code(), Some(1), "{out:?}\n{text}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(reason),
        "{out:?}"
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
#[test]
fn positional_named_unit_and_fieldless_alternatives() {
    native(
        "enum E{A,B(i64),C{x:u8,y:bool},U(unit)}fn main()->i32{let e:E=E::C{y:true,x:42};return match e{E::A=>0,E::B(n)=>i32.checked(n),E::C{x,y}=>match E::U(()){E::A=>0,E::B(v)=>0,E::C{x,y}=>0,E::U(u)=>i32.checked(x)},E::U(u)=>0};}",
    );
}
#[test]
fn readonly_borrowed_indexed_and_static_places() {
    native(
        "enum E{A,B(i32)}static S:E=E::B(42);fn get()->&E from S{return &S;}fn main()->i32{let a:[E;2]=[E::A,E::B(42)];let i:u8=1;let p:&E=get();let x:i32=match a[i]{E::A=>0,E::B(n)=>n};let y:i32=match *p{E::B(n)=>n,_=>0};if x==y{return x;}return 0;}",
    );
}
#[test]
fn consuming_noncopy_payload_transfer_and_return() {
    native(
        "struct R{x:i32}enum E{A,R(R)}fn take(e:E)->R{return match move e{E::A=>R{x:0},E::R(r)=>move r};}fn main()->i32{let r:R=take(E::R(R{x:42}));return r.x;}",
    );
}
#[test]
fn matches_join_definite_initialization_and_loop_control() {
    native(
        "enum E{A,B(i32)}fn main()->i32{let e:E=E::B(42);let out:i32;match e{E::A=>{out=0;},E::B(n)=>{out=n;},}var i:i32=0;loop{match e{E::A=>{break;},E::B(n)=>{i=i+1;if i==1{continue;}break;},}}return out;}",
    );
    rejects(
        "enum E{A,B}fn f(e:E)->i32{let x:i32;match e{E::A=>{x=1;},E::B=>{},}return x;}",
        "initialized",
    );
}
#[test]
fn all_copy_bindings_capture_before_mutating_original() {
    native(
        "enum E{A,B(i32,i32)}fn main()->i32{var e:E=E::B(20,22);match e{E::A=>{return 0;},E::B(a,b)=>{e=E::A;return a+b;},}}",
    );
}
#[test]
fn readonly_ignored_noncopy_has_no_extraction() {
    native(
        "struct R{x:i32}enum E{A,B(R,i32)}fn main()->i32{let e:E=E::B(R{x:7},42);return match e{E::A=>0,E::B(_,n)=>n};}",
    );
    rejects(
        "struct R{x:i32}enum E{B(R)}fn f(e:E)->i32{return match e{E::B(r)=>r.x};}",
        "non-Copy",
    );
}
#[test]
fn consuming_wildcards_transfer_hidden_owners_but_borrowed_consumption_rejects() {
    for pattern in ["_", "E::B(_)"] {
        // v0.23 assigns ignored consuming payloads to hidden arm-local owners.
        accepts(&format!(
            "enum E{{B(i32)}}fn f(e:E)->i32{{return match move e{{{pattern}=>0}};}}"
        ));
    }
    rejects(
        "enum E{B(i32)}fn f(e:&E)->i32{return match move *e{E::B(n)=>n};}",
        "whole local",
    );
}
#[test]
fn invalid_patterns_forms_coverage_and_bindings() {
    for (arms, reason) in [
        ("E::A=>0", "non-exhaustive"),
        ("E::A=>0,E::A=>1,_=>2", "duplicate variant"),
        ("_=>0,E::A=>1", "wildcard"),
        ("E::B()=>0,E::A=>1", "arity"),
        ("E::B(x,x)=>0,E::A=>1", "duplicate pattern"),
        ("F::A=>0,_=>1", "different enum"),
    ] {
        rejects(
            &format!(
                "enum E{{A,B(i32,i32)}}enum F{{A}}fn f(e:E)->i32{{return match e{{{arms}}};}}"
            ),
            reason,
        );
    }
    rejects(
        "enum E{N{a:i32,b:i32}}fn f(e:E)->i32{return match e{E::N{a}=>a};}",
        "missing named",
    );
}
#[test]
fn construction_forms_types_and_written_order() {
    native(
        "enum E{N{a:i32,b:i32}}fn next(p:&mut i32)->i32{*p=*p+1;return *p;}fn main()->i32{var n:i32=0;let e:E=E::N{b:next(&mut n),a:next(&mut n)};return match e{E::N{b,a}=>match E::N{a:a,b:b}{E::N{a,b}=>a*20+b+1}};}",
    );
    for (source, reason) in [
        ("enum E{A()}", "empty"),
        ("enum E{A{}}", "empty"),
        ("enum E{A(&i32)}", "reference payload"),
        ("enum E{A{n:i32,n:i32}}", "duplicate"),
        ("enum E{A(E)}", "recursive by-value"),
        ("enum E{A([E;0])}", "recursive by-value"),
    ] {
        rejects(source, reason);
    }
    rejects("enum E{A(i32)}fn f()->E{return E::A;}", "syntax");
    rejects(
        "enum E{A{n:i32}}fn f()->E{return E::A{n:1,n:2};}",
        "duplicate",
    );
}
#[test]
fn structural_copy_and_type_wide_materialization() {
    native(
        "copy enum E{A,B(i32)}fn main()->i32{var e:E=E::B(42);let copy:E=e;e=E::A;return match copy{E::A=>0,E::B(n)=>n};}",
    );
    rejects("struct R{x:i32}copy enum E{A,B(R)}", "Copy");
    rejects(
        "struct R{x:i32}drop R(self){}enum E{A,B(R)}const C:E=E::A;",
        "materialization",
    );
    rejects(
        "struct R{x:i32}drop R(self){}enum E{A,B([R;0])}static C:E=E::A;",
        "materialization",
    );
    rejects(
        "enum E{A,B(i32)}fn f(e:E)->bool{return e==E::A;}",
        "payload",
    );
}
#[test]
fn required_matches_select_only_one_arm_but_validate_every_arm() {
    native(
        "enum E{A,B(i32)}const V:E=E::B(42);const N:i32=match V{E::A=>1/0,E::B(n)=>n};struct S{x:i32=N}static S:S=S{};fn main()->i32{let p:&S=&S;return p.x;}",
    );
    rejects(
        "enum E{A,B(i32)}const X:i32=match E::A{E::A=>42,E::B(n)=>missing};",
        "unresolved",
    );
    rejects(
        "enum E{A,B(i32)}const X:i32=match E::A{E::A=>42,E::B(n)=>n+true};",
        "type",
    );
    rejects(
        "enum E{A,B(i32)}const X:i32=match E::A{E::A=>42,E::B(n)=>X};",
        "cycle",
    );
}
#[test]
fn required_match_binding_shadowing_and_nested_scopes() {
    native(
        "enum E{B(i32)}const n:i32=99;const N:i32=match E::B(40){E::B(n)=>n+match E::B(2){E::B(n)=>n}};fn main()->i32{return N;}",
    );
}
#[test]
fn match_results_remain_established_operands_in_outer_expressions() {
    native(
        "enum E{A,B(u64)}const C:E=E::B(18446744073709551615);const_assert((match C{E::A=>0,E::B(n)=>n})==18446744073709551615);fn main()->i32{let e:E=C;if (match e{E::A=>0,E::B(n)=>n})==18446744073709551615{return 42;}return 0;}",
    );
    native(
        "enum E{A,B(i64)}fn main()->i32{let e:E=E::B(42);return i32.checked((match e{E::A=>0,E::B(n)=>match e{E::A=>0,E::B(m)=>m}})+0);}",
    );
}
#[test]
fn required_binding_indices_counts_and_canonical_borrow_paths() {
    native(
        "enum E{V(u64)}const A:[i32;2]=[7,42];const V:E=E::V(1);const N:i32=match V{E::V(i)=>A[i]};const B:[i32;2]=match E::V(2){E::V(n)=>[N;n]};fn main()->i32{let a:[i32;2]=B;let r:&i32=&a[match V{E::V(i)=>i}];return *r;}",
    );
    native(
        "enum E{V(u8)}fn main()->i32{let e:E=E::V(1);let a:[i32;2]=[7,42];return match e{E::V(i)=>a[i]};}",
    );
    rejects(
        "enum E{V(u64)}const A:[i32;1]=[0];const N:i32=match E::V(1){E::V(i)=>A[i]};",
        "out of bounds",
    );
    rejects(
        "enum E{V(u64)}const A:[i32;2]=match E::V(3){E::V(n)=>[0;n]};",
        "declared length",
    );
}
#[test]
fn aggregate_match_results_and_contextual_widening() {
    native(
        "enum E{A,B}struct R{x:i64}fn f(e:E)->R{return match move e{E::A=>R{x:0},E::B=>R{x:42}};}fn main()->i32{let r:R=f(E::B);return i32.checked(r.x);}",
    );
    native(
        "enum E{A,B}fn f(e:E,x:i16)->i64{return match e{E::A=>x,E::B=>42};}fn main()->i32{return i32.checked(f(E::B,0));}",
    );
    rejects(
        "enum E{A,B}fn f(e:E,a:i64,b:u64)->i32{let x:i32=match e{E::A=>a,E::B=>b};return x;}",
        "incompatible",
    );
    rejects(
        "enum E{A}fn f(e:E,p:&i32)->&i32 from p{return match e{E::A=>p};}",
        "reference-valued",
    );
}
#[test]
fn initialized_moved_borrowed_and_destination_states_remain_enforced() {
    rejects(
        "enum E{A,B(i32)}fn f()->i32{let e:E;return match e{E::A=>0,E::B(n)=>n};}",
        "initialized",
    );
    rejects(
        "enum E{A,B(i32)}fn f(e:E)->i32{let x:E=move e;return match e{E::A=>0,E::B(n)=>n};}",
        "moved-from",
    );
    rejects(
        "enum E{A,B(i32)}fn f()->i32{var e:E=E::A;e=match move e{E::A=>E::A,E::B(n)=>E::B(n)};return 0;}",
        "protected",
    );
    rejects(
        "enum E{A,B(i32)}fn f()->i32{var e:E=E::B(42);let p:&mut E=&mut e;let x:i32=match e{E::A=>0,E::B(n)=>n};let q:&E=&*p;return x;}",
        "exclusive",
    );
}
#[test]
fn borrowed_static_return_composition_and_noncopy_identity() {
    native(
        "enum E{A,B(i32)}static S:E=E::B(42);fn id(p:&E)->&E from p{return p;}fn get()->&E from S{return id(&S);}fn main()->i32{let r:&E=get();return match *r{E::A=>0,E::B(n)=>n};}",
    );
}
#[test]
fn approved_example_cli_views_and_native_result() {
    let text = include_str!("../examples/payload_enums.cernic");
    for command in ["check", "tokens", "ast", "ir"] {
        let out = cli(text, command);
        assert!(out.status.success(), "{out:?}");
    }
    native(text);
}
#[test]
fn contextual_match_identifier_and_redundant_final_wildcard() {
    native(
        "enum E{A}fn match(match:i32)->i32{return match;}fn main()->i32{let e:E=E::A;match e{E::A=>{return match(42);},_=>{},}}",
    );
}
#[test]
fn fresh_constant_and_nested_aggregate_materializations_are_independent() {
    native(
        "enum E{A,B(i32)}const V:E=E::B(42);struct S{e:E=V}fn id(e:E)->E{return move e;}fn main()->i32{var first:E=V;let second:E=V;first=E::A;let third:E=id(V);let s:S=S{};let x:i32=match move third{E::A=>0,E::B(n)=>n};let y:i32=match second{E::A=>0,E::B(n)=>n};let z:i32=match s.e{E::A=>0,E::B(n)=>n};if x==y&&y==z{return z;}return 0;}",
    );
}
#[test]
fn cli_combined_matching_calls_defaults_and_required_nesting() {
    let mut text = "copy enum E0{V(i32)}".to_owned();
    for i in 1..24 {
        text += &format!("copy enum E{i}{{V(E{})}}", i - 1);
    }
    let mut construct = "E0::V(42)".to_owned();
    for i in 1..24 {
        construct = format!("E{i}::V({construct})");
    }
    let mut expression = "match e0{E0::V(n)=>n}".to_owned();
    for i in 1..24 {
        expression = format!("match e{i}{{E{i}::V(e{})=>{expression}}}", i - 1);
    }
    text += &format!(
        "const C:E23={construct};struct S{{e:E23=C}}static S:S=S{{}};const N:i32=match C{{E23::V(e22)=>{}}};",
        {
            let mut e = "match e0{E0::V(n)=>n}".to_owned();
            for i in 1..23 {
                e = format!("match e{i}{{E{i}::V(e{})=>{e}}}", i - 1);
            }
            e
        }
    );
    text += &format!(
        "fn id(n:i32)->i32{{return n;}}fn main()->i32{{let s:&S=&S;let e23:E23=s.e;return {};}}",
        format_args!("{}{}{}", "id(".repeat(12), expression, ")".repeat(12))
    );
    for command in ["check", "ir"] {
        let out = cli(&text, command);
        assert!(out.status.success(), "{out:?}");
    }
    native(&text);
    let mut deep = "42".to_owned();
    for _ in 0..62 {
        deep = format!("id({deep})");
    }
    native(&format!(
        "fn id(n:i32)->i32{{return n;}}fn main()->i32{{return {deep};}}"
    ));
    rejects(
        &format!("fn id(n:i32)->i32{{return n;}}fn main()->i32{{return id(id({deep}));}}"),
        "combined parser nesting",
    );
}
#[test]
fn match_dispatch_metadata_and_cleanup_expansion_are_bounded() {
    let variants = (0..4096)
        .map(|i| format!("V{i}"))
        .collect::<Vec<_>>()
        .join(",");
    let fixture = |n| {
        format!(
            "enum E{{{variants}}}fn main()->i32{{let e:E=E::V4095;{}return 42;}}",
            "match e{_=>{},}".repeat(n)
        )
    };
    accepts(&fixture(63));
    rejects(&fixture(64), "match selection metadata resource limit");
    let alternatives = (0..100)
        .map(|i| format!("V{i}(R)"))
        .collect::<Vec<_>>()
        .join(",");
    let prefix = format!("struct R{{u:unit}}drop R(self){{}}enum E{{{alternatives}}}");
    let body = |owners| {
        format!(
            "{}{}return 42;",
            (0..owners)
                .map(|i| format!("let e{i}:E=E::V0(R{{u:()}});"))
                .collect::<String>(),
            (0..32)
                .map(|i| format!("if n=={i}{{return 42;}}"))
                .collect::<String>()
        )
    };
    accepts(&format!("{prefix}fn f(n:i32)->i32{{{}}}", body(1)));
    rejects(
        &format!("{prefix}fn f(n:i32)->i32{{{}}}", body(32)),
        "enum transport/dispatch/cleanup expansion resource limit",
    );
}
#[test]
fn cli_parser_boundary_matches_and_excessive_counterpart() {
    let mut expr = "42".to_owned();
    for _ in 0..63 {
        expr = format!("match V{{E::V(n)=>{expr}}}");
    }
    native(&format!(
        "enum E{{V(i32)}}const V:E=E::V(42);const N:i32={expr};fn main()->i32{{return N;}}"
    ));
    rejects(
        &format!("enum E{{V(i32)}}const V:E=E::V(42);const N:i32=match V{{E::V(n)=>{expr}}};"),
        "combined parser nesting",
    );
    // A function body consumes one additional level of the same parser budget.
    let runtime = expr.strip_prefix("match V{E::V(n)=>").unwrap();
    let runtime = runtime.strip_suffix('}').unwrap();
    native(&format!(
        "enum E{{V(i32)}}fn main()->i32{{let V:E=E::V(42);return {runtime};}}"
    ));
    rejects(
        &format!("enum E{{V(i32)}}fn main()->i32{{let V:E=E::V(42);return {expr};}}"),
        "combined parser nesting",
    );
}
#[test]
fn zero_repetition_keeps_match_consumption_nonexecuting_and_statically_checked() {
    native(
        "struct R{x:i32}enum E{R(R)}fn main()->i32{let e:E=E::R(R{x:42});let a:[i32;0]=[match move e{E::R(r)=>r.x};0];return match e{E::R(_)=>42};}",
    );
    rejects(
        "enum E{B(i32)}fn f()->i32{let e:E;let a:[i32;0]=[match e{E::B(n)=>n};0];return 42;}",
        "initialized",
    );
    rejects(
        "enum E{B(i32)}fn f()->i32{let e:E=E::B(42);let a:[i32;1]=[match move e{E::B(n)=>n};1];return match e{E::B(n)=>n};}",
        "moved-from",
    );
}

fn assignment_native(text: &str) {
    for command in ["check", "ir"] {
        let out = cli(text, command);
        assert!(out.status.success(), "{out:?}\n{text}");
    }
    native(text);
}
#[test]
fn match_rhs_preserves_local_and_projected_destinations() {
    for text in [
        "enum E{V(i32)}fn main()->i32{var x:i32=0;let e:E=E::V(42);x=match e{E::V(n)=>n};return x;}",
        "enum E{V(i32)}struct S{x:i32,y:i32}fn main()->i32{var s:S=S{x:0,y:7};s.x=match E::V(42){E::V(n)=>n};if s.y==7{return s.x;}return 0;}",
        "enum E{V(i32)}fn main()->i32{var x:i32=0;let p:&mut i32=&mut x;*p=match E::V(42){E::V(n)=>n};return *p;}",
        "enum E{V(i32)}struct S{x:i32,y:i32}fn main()->i32{var s:S=S{x:0,y:7};let p:&mut S=&mut s;p.x=match E::V(42){E::V(n)=>n};if p.y==7{return p.x;}return 0;}",
        "enum E{V(i32)}fn main()->i32{var a:[i32;2]=[7,0];a[1+0]=match E::V(42){E::V(n)=>n};if a[0]==7{return a[1];}return 0;}",
    ] {
        assignment_native(text);
    }
}
#[test]
fn match_rhs_keeps_captured_runtime_index_and_disjoint_authority() {
    for text in [
        "enum E{V(i32)}fn bump(p:&mut i32)->E{*p=1;return E::V(42);}fn main()->i32{var a:[i32;2]=[0,7];var i:i32=0;a[i]=match bump(&mut i){E::V(n)=>n};if i==1&&a[1]==7{return a[0];}return 0;}",
        "enum E{V(i32)}struct S{x:i32,y:i32}fn bump(p:&mut i32)->E{*p=7;return E::V(42);}fn main()->i32{var s:S=S{x:0,y:0};s.x=match bump(&mut s.y){E::V(n)=>n};if s.y==7{return s.x;}return 0;}",
        "enum E{V(i32)}fn main()->i32{var a:[i32;2]=[0,7];let p:&mut [i32;2]=&mut a;let i:i32=0;p[i]=match E::V(42){E::V(n)=>n};if p[1]==7{return p[0];}return 0;}",
    ] {
        assignment_native(text);
    }
}
#[test]
fn match_rhs_whole_copy_and_noncopy_aggregate_replacement() {
    assignment_native(
        "struct R{x:i32}drop R(self){}enum E{R(R)}fn main()->i32{var e:E;let flag:bool=true;if flag{e=E::R(R{x:0});}e=match E::R(R{x:42}){E::R(r)=>E::R(move r)};return match e{E::R(_)=>42};}",
    );

    for modifier in ["", "copy "] {
        assignment_native(&format!(
            "{modifier}struct S{{x:i32}}enum E{{A}}fn main()->i32{{var s:S=S{{x:0}};s=match E::A{{E::A=>S{{x:42}}}};return s.x;}}"
        ));
        assignment_native(&format!(
            "{modifier}struct S{{x:i32}}enum E{{A}}fn main()->i32{{var a:[S;1]=[S{{x:0}}];a=match E::A{{E::A=>[S{{x:42}}]}};return a[0].x;}}"
        ));
        assignment_native(&format!(
            "{modifier}enum E{{A,B}}fn main()->i32{{var e:E=E::A;e=match e{{E::A=>E::B,E::B=>E::A}};if e==E::B{{return 42;}}return 0;}}"
        ));
        assignment_native(&format!(
            "{modifier}enum E{{A,B(i32)}}fn main()->i32{{var e:E=E::A;e=match e{{E::A=>E::B(42),E::B(n)=>E::B(n)}};return match e{{E::A=>0,E::B(n)=>n}};}}"
        ));
    }
}
#[test]
fn match_rhs_nested_scopes_joins_and_loop_reentry() {
    assignment_native(
        "enum E{A,B(i32)}fn main()->i32{var x:i32=0;var i:i32=0;loop{{if i==0{x=match E::A{E::A=>match E::B(40){E::A=>0,E::B(n)=>n},E::B(n)=>n};}else{x=match E::B(x+1){E::A=>0,E::B(n)=>n};}}i=i+1;if i==3{break;}}return x;}",
    );
}
#[test]
fn match_rhs_protection_rejects_move_calls_and_descriptor_invalidation() {
    for (text, reason) in [
        (
            "enum E{V(i32)}fn main()->i32{var x:i32=42;x=match E::V(0){E::V(n)=>move x};return x;}",
            "cannot move protected",
        ),
        (
            "struct S{x:i32}enum E{A}fn take(s:S)->i32{return s.x;}fn main()->i32{var s:S=S{x:42};s.x=match E::A{E::A=>take(move s)};return s.x;}",
            "cannot move protected",
        ),
        (
            "enum E{A}fn touch(p:&mut i32)->i32{return *p;}fn main()->i32{var x:i32=42;x=match E::A{E::A=>touch(&mut x)};return x;}",
            "protected",
        ),
        (
            "enum E{A}fn touch(p:&mut i32)->i32{return *p;}fn main()->i32{var x:i32=42;let p:&mut i32=&mut x;*p=match E::A{E::A=>touch(move p)};return x;}",
            "cannot move protected",
        ),
        (
            "enum E{A}fn touch(p:&mut i32)->i32{return *p;}fn main()->i32{var a:[i32;2]=[42,0];let i:i32=0;a[i]=match E::A{E::A=>touch(&mut a[1])};return a[0];}",
            "protected",
        ),
        (
            "enum E{A,B}fn take(x:i32)->i32{return x;}fn main()->i32{var x:i32=42;x=match E::A{E::A=>42,E::B=>take(move x)};return x;}",
            "cannot move protected",
        ),
        (
            "enum E{A,B}struct S{e:E}fn main()->i32{var s:S=S{e:E::A};s.e=match E::A{E::A=>E::B,E::B=>E::A};return 42;}",
            "replacement",
        ),
        (
            "enum E{A,B}fn main()->i32{var e:E=E::A;let p:&mut E=&mut e;*p=match E::A{E::A=>E::B,E::B=>E::A};return 42;}",
            "replacement",
        ),
    ] {
        rejects(text, reason);
    }
}
#[test]
fn match_rhs_cli_nesting_boundary_and_zero_validation_arm() {
    let mut value = "42".to_owned();
    for _ in 0..62 {
        value = format!("match e{{E::V(n)=>{value}}}");
    }
    assignment_native(&format!(
        "enum E{{V(i32)}}fn main()->i32{{let e:E=E::V(42);var x:i32=0;x={value};return x;}}"
    ));
    rejects(
        &format!(
            "enum E{{V(i32)}}fn main()->i32{{let e:E=E::V(42);var x:i32=0;x=match e{{E::V(n)=>{value}}};return x;}}"
        ),
        "combined parser nesting",
    );
    assignment_native(
        "enum E{V(i32)}fn take(a:[i32;0])->i32{return 42;}fn main()->i32{var x:i32=0;x=take([match E::V(1){E::V(n)=>n};0]);return x;}",
    );
}
