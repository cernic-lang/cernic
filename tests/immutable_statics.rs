use cernic::{
    backend::TemporaryDirectory,
    check,
    ir::{InstructionKind, ValidatedProgram},
    lowering, parser,
    source::Source,
};
use std::process::Command;

fn raw(text: &str) -> cernic::ir::Program {
    let checked = check(&Source::new("statics", text)).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    lowering::lower(&checked).unwrap().program().clone()
}
fn cli(text: &str, command: &str, code: i32, reason: &str) {
    let dir = TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("statics.cernic");
    std::fs::write(&path, text).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_cernic"))
        .arg(command)
        .arg(path)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(code), "{command}: {out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(reason),
        "{out:?}; expected {reason}"
    );
}
fn reject(text: &str, reason: &str) {
    let e = check(&Source::new("statics", text)).unwrap_err();
    assert!(e.message.contains(reason), "{e:?}; expected {reason}");
    cli(text, "check", 1, reason);
}
fn native(text: &str) {
    raw(text);
    cli(text, "check", 0, "");
    cli(text, "ir", 0, "");
    if cfg!(all(
        target_arch = "x86_64",
        any(
            all(target_os = "windows", target_env = "msvc"),
            all(target_os = "linux", target_env = "gnu")
        )
    )) {
        cli(text, "run", 42, "");
    }
}
#[test]
fn declaration_syntax_namespace_and_contextual_keyword() {
    let p = parser::parse("static A:i32=42; static U:unit=();").unwrap();
    assert_eq!(p.statics.len(), 2);
    assert!(p.constants.is_empty());
    assert!(p.required_constants.is_empty());
    for text in [
        "static A=42;",
        "static A:i32;",
        "static mut A:i32=42;",
        "fn f()->unit{static A:i32=42;return;}",
    ] {
        cli(text, "check", 1, "Syntax");
    }
    for text in [
        "static A:i32=1;static A:i32=2;",
        "const A:i32=1;static A:i32=2;",
    ] {
        reject(text, "duplicate");
    }
    reject("static f:i32=42;fn f()->i32{return 1;}", "collision");
    native(
        "struct static{x:i32}static static:static=static{x:42};fn main()->i32{let static:&static=&static;return static.x;}",
    );
}
#[test]
fn required_initialization_preserves_widths_unit_and_short_circuit() {
    native(
        "static A:u64=18446744073709551615;static B:i64=-9223372036854775808;static C:u32=4294967295;static D:i32=-2147483648;static E:bool=true||1/0==0;static U:unit=();fn main()->i32{let a:&u64=&A;let b:&i64=&B;let c:&u32=&C;let d:&i32=&D;let e:&bool=&E;let u:&unit=&U;let z:unit=*u;if *a==18446744073709551615&&*b== -9223372036854775808&&*c==4294967295&&*d== -2147483648&&*e{return 42;}return 0;}",
    );
    for (text, reason) in [
        ("static X:i32=1/0;", "division by zero"),
        ("static X:i64=2147483647+1;", ""),
        ("static X:i32=2147483647+1;", "overflow"),
    ] {
        if reason.is_empty() {
            raw(text);
        } else {
            reject(text, reason);
        }
    }
    reject(
        "fn f()->i32{return 1;}static X:bool=false&&f()==1;",
        "unsupported in required constants",
    );
    reject("static X:u32=-1;", "signed integer");
    reject(
        "const N:u32=4294967295;static X:i32=N;",
        "incompatible constant operand",
    );
    raw("const N:u32=4294967295;static X:i64=N;");
}
#[test]
fn materialization_eligibility_is_not_copy_and_is_recursive() {
    native("struct P{x:i32}static P:P=P{x:42};fn main()->i32{let p:&P=&P;return p.x;}");
    for ty in ["R", "[R;0]", "[[R;0];0]"] {
        let value = if ty == "R" { "R{x:42}" } else { "[]" };
        reject(
            &format!("struct R{{x:i32}}drop R(self){{}}static S:{ty}={value};"),
            "ineligible static type",
        );
    }
    reject("static R:&i32=42;", "ineligible static type");
    reject("struct R{x:&i32}static R:R=R{x:42};", "reference fields");
}
#[test]
fn mixed_prerequisites_defaults_and_exact_omissions() {
    native(
        "static S:S=S{};struct S{a:[i32;N.count]=[C.x;N.count],b:i32=BASE}struct Count{count:i32}const N:Count=Count{count:3};struct P{x:i32}const C:P=P{x:42};const BASE:i32=42;fn main()->i32{let s:&S=&S;return s.a[2];}",
    );
    raw(
        "static C:Config=Config{};struct Config{port:u32=STANDARD.port}const STANDARD:Config=Config{port:8080};",
    );
    reject(
        "static C:Config=Config{};struct Config{port:u32=STANDARD.port}const STANDARD:Config=Config{};",
        "cycle",
    );
    reject("struct S{x:i32=1/0}static S:S=S{x:42};", "division by zero");
}
#[test]
fn static_values_are_ineligible_in_every_required_context() {
    for suffix in [
        "static B:i32=A;",
        "const B:i32=A;",
        "struct S{x:i32=A}",
        "static B:[i32;A]=[];",
        "const_assert(false&&A==42);",
        "fn f()->unit{let a:[i32;1]=[0];let b:i32=a[A];return;}",
        "static B:[i32;0]=[A;0];",
    ] {
        reject(&format!("static A:i32=42;{suffix}"), "static value reads");
    }
}
#[test]
fn direct_and_wrapped_static_operations_are_not_places() {
    for operation in [
        "let x:i32=S;",
        "let x:i32=((S));",
        "S=42;",
        "drop ((S));",
        "let x:i32=move ((S));",
    ] {
        reject(
            &format!("static S:i32=42;fn f()->unit{{{operation}return;}}"),
            "direct static",
        );
    }
    reject(
        "static S:i32=42;fn f()->unit{let x:&mut i32=&mut ((S));return;}",
        "exclusive borrowing",
    );
    for operation in [
        "let x:i32=((S)).a[0];",
        "S.a[0]=1;",
        "drop ((S.a[0]));",
        "let x:i32=move ((S.a[0]));",
    ] {
        let source = format!(
            "struct S{{a:[i32;1]}}static S:S=S{{a:[42]}};fn f()->unit{{{operation}return;}}"
        );
        let e = check(&Source::new("invalid", &source)).unwrap_err();
        assert!(
            e.message.contains("static") || e.message.contains("whole"),
            "{e:?}"
        );
        cli(&source, "check", 1, &e.message);
    }
    reject(
        "static S:[i32;1]=[42];fn f()->u64{return S.len;}",
        "direct static",
    );
}
#[test]
fn shared_projection_authorization_and_noncopy_reads() {
    native(
        "struct P{x:i32}struct S{a:[P;2],len:i32}static S:S=S{a:[P{x:20},P{x:22}],len:42};fn main()->i32{let p:&S=&((S));let a:&i32=&((S.a[0].x));let b:&i32=&S.a[1].x;let all:&[P;2]=&S.a;let n:u64=all.len;if n==2&&p.len==42{return *a+*b;}return 0;}",
    );
    reject(
        "struct P{x:i32}static P:P=P{x:42};fn f()->P{let p:&P=&P;return *p;}",
        "non-Copy",
    );
    reject(
        "struct P{x:i32}struct S{p:P}static S:S=S{p:P{x:42}};fn f()->P{let s:&S=&S;return s.p;}",
        "non-Copy",
    );
    reject(
        "static A:[i32;1]=[42];fn f()->unit{let a:&i32=&A[1];return;}",
        "out of bounds",
    );
    reject(
        "static A:i32=42;fn f()->unit{let a:&u32=&A;return;}",
        "expected &u32",
    );
    reject(
        "static A:i32=42;fn f()->unit{let a:&i32=&A;let b:&mut i32=&mut *a;return;}",
        "exclusive access",
    );
}
#[test]
fn copy_reads_create_independent_owners() {
    native(
        "copy struct P{x:i32,a:[i32;2]}static S:P=P{x:42,a:[20,22]};fn main()->i32{let s:&P=&S;var p:P=*s;p.x=7;p.a[0]=0;let q:P=*s;if p.x==7&&q.x==42&&s.a[0]==20{return q.a[0]+q.a[1];}return 0;}",
    );
}
#[test]
fn lexical_shadowing_and_signature_parameter_precedence() {
    native(
        "static VALUE:i32=42;fn identity(VALUE:&i32)->&i32 from VALUE{return VALUE;}fn main()->i32{let VALUE:i32=7;let r:&i32=&VALUE;let a:&i32=identity(r);if *a==7{let VALUE:i32=42;return VALUE;}return 0;}",
    );
    reject(
        "static V:i32=42;fn f(V:i32)->&i32 from V{return &V;}",
        "reference parameter",
    );
    reject(
        "static V:i32=42;fn f(V:&i32)->&i32 from V{let local:i32=42;return &local;}",
        "declared origin",
    );
    reject(
        "const N:i32=1;static S:i32=42;fn f(S:i32)->unit{let a:[i32;S]=[];return;}",
        "runtime-dependent",
    );
}
#[test]
fn persistent_origins_survive_scopes_copies_moves_and_loops() {
    native(
        "static S:i32=20;static T:i32=22;fn pick(b:bool)->i32{let r:&i32;if b{r=&S;}else{r=&T;}return *r;}fn main()->i32{return pick(true)+pick(false);}",
    );
    native(
        "static S:i32=20;fn pick(p:&i32,b:bool)->i32{var r:&i32=&S;if b{r=p;}return *r;}fn main()->i32{let local:i32=22;return pick(&local,false)+pick(&local,true);}",
    );
    native(
        "static S:i32=42;static T:i32=7;fn main()->i32{var r:&i32=&T;{r=&S;}var n:i32=0;while n<3{{let t:&i32=&S;r=move t;}n=n+1;}let copy:&i32=r;drop r;return *copy;}",
    );
    native(
        "static S:i32=42;fn pick(b:bool)->&i32 from S{let r:&i32;if b{r=&S;}else{r=&S;}return r;}fn main()->i32{let r:&i32=pick(false);return *r;}",
    );
    reject(
        "static S:i32=42;fn f(b:bool)->i32{let r:&i32;{let x:i32=7;if b{r=&S;}else{r=&x;}}return *r;}",
        "conflicting access",
    );
    reject(
        "static S:i32=42;fn f()->i32{var r:&i32=&S;var n:i32=0;while n<2{let x:i32=7;if n==1{return *r;}r=&x;n=n+1;}return *r;}",
        "conflicting access",
    );
}
#[test]
fn static_roots_do_not_erase_parent_descriptor_restrictions() {
    reject(
        "static S:i32=42;fn f()->i32{var r:&i32=&S;let child:&i32=&*r;r=&S;return *child;}",
        "parent reference",
    );
    reject(
        "static S:i32=42;fn f()->i32{let r:&i32=&S;let child:&i32=&*r;drop r;return *child;}",
        "parent reference",
    );
    reject(
        "static S:i32=42;fn f()->i32{let child:&i32;{let parent:&i32=&S;child=&*parent;}return *child;}",
        "parent reference",
    );
    native(
        "static S:i32=42;fn main()->i32{let p:&i32=&S;let c:&i32=&*p;let x:i32=*c;drop p;let again:&i32=&S;return *again+x-42;}",
    );
}
#[test]
fn exact_static_contracts_compose_forward_recursion_and_reborrowing() {
    native(
        "fn get(n:i32)->&i32 from S.a[1+1]{if n>0{return forward(get(n-1));}{let p:&[i32;3]=&S.a;let c:&i32=&p[2];return c;}}fn forward(x:&i32)->&i32 from x{return x;}struct S{a:[i32;3]=[10,20,42]}static S:S=S{};fn main()->i32{let r:&i32=forward(get(4));return *r;}",
    );
    for body in [
        "return &T;",
        "let local:i32=42;return &local;",
        "return p;",
        "let r:&i32;if b{r=&S;}else{r=&T;}return r;",
    ] {
        reject(
            &format!("static S:i32=42;static T:i32=42;fn f(p:&i32,b:bool)->&i32 from S{{{body}}}"),
            "declared origin",
        );
    }
    reject(
        "static S:[i32;2]=[42,42];fn f()->&i32 from S[0]{return &S[1];}",
        "declared origin",
    );
    reject(
        "static S:i32=42;fn f()->&mut i32 from S{return &S;}",
        "shared results only",
    );
    reject(
        "static S:i32=42;fn f()->&u32 from S{return &S;}",
        "referent",
    );
    reject(
        "static S:i32=42;fn f()->&i32{return &S;}",
        "explicit 'from'",
    );
}
#[test]
fn static_calls_keep_independent_origins_and_pending_local_dependencies() {
    native(
        "static S:i32=42;fn get(x:&mut i32)->&i32 from S{*x=7;return &S;}fn main()->i32{var x:i32=0;let r:&i32=get(&mut x);x=1;return *r+x-1;}",
    );
    reject(
        "static S:i32=42;fn use(a:&mut i32,b:&i32)->i32{return *a+*b;}fn main()->i32{var x:i32=0;let r:&i32=&S;return use(&mut x,&x);}",
        "conflicting access",
    );
    reject(
        "static S:i32=42;fn f(p:&i32,b:bool)->&i32 from S{var r:&i32=&S;if b{r=p;}return r;}",
        "declared origin",
    );
}
#[test]
fn zero_sized_statics_and_projection_identities() {
    native(
        "struct Z{u:unit,a:[u64;0]}static Z:Z=Z{u:(),a:[]};static U:[unit;2]=[();2];fn u()->&unit from U[1]{return &U[1];}fn main()->i32{let z:&Z=&Z;let a:&[u64;0]=&z.a;let r:&unit=u();let v:unit=*r;if a.len==0{return 42;}return 0;}",
    );
    reject(
        "static U:[unit;2]=[();2];fn f()->&unit from U[0]{return &U[1];}",
        "declared origin",
    );
    reject(
        "static A:unit=();static B:unit=();fn f()->&unit from A{return &B;}",
        "declared origin",
    );
}
#[test]
fn module_data_has_no_local_owners_or_initialization() {
    let p = raw("static S:i32=42;fn f()->&i32 from S{return &S;}");
    assert_eq!(p.statics.len(), 1);
    assert!(p.functions[0].places.is_empty());
    assert_eq!(p.functions[0].blocks[0].instructions.len(), 1);
    assert!(matches!(
        p.functions[0].blocks[0].instructions[0].kind,
        InstructionKind::StaticRef { .. }
    ));
    ValidatedProgram::new(p).unwrap();
}
#[test]
fn end_to_end_immutable_statics_example() {
    let text = include_str!("../examples/immutable_statics.cernic");
    for command in ["tokens", "ast", "check", "ir"] {
        cli(text, command, 0, "");
    }
    native(text);
}

#[test]
fn static_declaration_boundaries_and_shared_declared_values() {
    let declarations = (0..4096)
        .map(|i| format!("static S{i}:unit=();"))
        .collect::<String>();
    raw(&declarations);
    reject(
        &(declarations + "static EXTRA:unit=();"),
        "static declaration resource limit",
    );
    let prefix = "const A:[unit;1024]=[();1024];";
    let aliases = (0..254)
        .map(|i| format!("static S{i}:[unit;1024]=A;"))
        .collect::<String>();
    raw(&format!("{prefix}{aliases}"));
    reject(
        &format!("{prefix}{aliases}static EXTRA:[unit;1024]=A;"),
        "expanded declared constant values",
    );
}
#[test]
fn static_storage_bytes_charge_each_declaration_but_not_borrows() {
    let prefix = "const A:[u64;1024]=[42;1024];";
    let storage = (0..128)
        .map(|i| format!("static S{i}:[u64;1024]=A;"))
        .collect::<String>();
    let p = raw(&format!("{prefix}{storage}"));
    assert_eq!(p.statics.len(), 128);
    reject(
        &format!("{prefix}{storage}static EXTRA:unit=();"),
        "cumulative static data",
    );
    reject(
        &format!("{prefix}{storage}static EXTRA:[u64;1024]=A;"),
        "cumulative static data",
    );
    let borrows = (0..100)
        .map(|i| format!("let r{i}:&[u64;1024]=&S0;"))
        .collect::<String>();
    raw(&format!(
        "{prefix}{storage}fn f()->unit{{{borrows}return;}}"
    ));
}
#[test]
fn static_initializers_share_stored_construction_and_work_limits() {
    let values = (0..255)
        .map(|i| format!("static S{i}:[unit;1024]=[();1024];"))
        .collect::<String>();
    raw(&values);
    reject(
        &(values + "static EXTRA:[unit;1024]=[();1024];"),
        "stored aggregate constant",
    );
    let mut expression = "true".to_owned();
    for _ in 0..9 {
        expression = format!("({expression}&&{expression})");
    }
    let declarations = (0..128)
        .map(|i| format!("static S{i}:bool={expression};"))
        .collect::<String>();
    reject(&declarations, "required constant work");
}
#[test]
fn static_borrow_instructions_use_existing_compilation_budget() {
    let body = "r=&S;".repeat(65536);
    reject(
        &format!("static S:unit=();fn f()->unit{{var r:&unit=&S;{body}return;}}"),
        "generated IR instruction",
    );
}
#[test]
fn cli_combined_static_nesting_and_controlled_boundaries() {
    let mut types = "struct S0{x:i32=42}".to_owned();
    for i in 1..61 {
        types += &format!("struct S{i}{{x:S{}}}", i - 1);
    }
    let mut value = "S0{}".to_owned();
    for i in 1..61 {
        value = format!("S{i}{{x:{value}}}");
    }
    let path = ".x".repeat(61);
    let mut expression = format!("&ROOT{path}");
    for _ in 0..58 {
        expression = format!("id({expression})");
    }
    let source = format!(
        "{types}static ROOT:S60={value};fn id(r:&i32)->&i32 from r{{return r;}}fn get()->&i32 from ROOT{path}{{return {expression};}}fn main()->i32{{let r:&i32=get();return *r;}}"
    );
    native(&source);
    let mut expression = "get()".to_owned();
    for _ in 0..60 {
        expression = format!("id({expression})");
    }
    native(&format!(
        "static S:i32=42;fn get()->&i32 from S{{return &S;}}fn id(r:&i32)->&i32 from r{{return r;}}fn main()->i32{{{}let r:&i32={expression};return *r;{}}}",
        "{", "}"
    ));
    let mut expression = "42".to_owned();
    for _ in 0..63 {
        expression = format!("({expression})");
    }
    native(&format!(
        "static S:i32={expression};fn main()->i32{{let r:&i32=&S;return *r;}}"
    ));
    cli(
        &format!("static S:i32=({expression});"),
        "check",
        1,
        "parser nesting",
    );
    cli(
        &format!("static S:i32={};", vec!["1"; 128].join("+")),
        "check",
        1,
        "AST depth",
    );
}

#[test]
fn cli_mixed_static_paths_calls_scopes_defaults_and_repetition() {
    let mut types = "struct S0{x:i32=40+2}".to_owned();
    let mut value = "S0{}".to_owned();
    for i in 1..31 {
        types += &format!("struct S{i}{{a:[S{};1]}}", i - 1);
        value = format!("S{i}{{a:[{value}]}}");
    }
    let path = format!("{}.x", ".a[1-1]".repeat(30));
    let mut expression = format!("&ROOT{path}");
    for _ in 0..27 {
        expression = format!("id({expression})");
    }
    let source = format!(
        "{types}static ROOT:S30={value};fn id(r:&i32)->&i32 from r{{return r;}}fn get()->&i32 from ROOT{path}{{{}return {expression};{}}}fn main()->i32{{let r:&i32=get();return *r;}}",
        "{".repeat(30),
        "}".repeat(30)
    );
    native(&source);
    native(
        "copy struct S{x:i32=42}static A:[S;3]=[S{};1+2];static Z:[S;0]=[S{x:1/0};0];static OK:bool=true||(1/0==0);fn take(r:&S)->i32{return r.x;}fn main()->i32{let a:&S=&A[2];let yes:&bool=&OK;let empty:&[S;0]=&Z;let z:[i32;0]=[take(a);0];let p:[i32;3]=[take(a);3];if *yes&&empty.len==0{return p[2];}return 0;}",
    );
}

#[test]
fn readme_example_is_executable_current_grammar() {
    let readme = include_str!("../README.md");
    let example = readme
        .split("```cernic")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    native(example);
}

fn conjunction(leaves: usize, leaf: &str) -> String {
    if leaves == 1 {
        return leaf.into();
    }
    format!(
        "({}&&{})",
        conjunction(leaves / 2, leaf),
        conjunction(leaves - leaves / 2, leaf)
    )
}
#[test]
fn static_tasks_share_mixed_and_written_reference_edge_limits() {
    let fields = (0..32)
        .map(|i| format!("f{i}:bool=true"))
        .collect::<Vec<_>>()
        .join(",");
    let expr = conjunction(128, "S{}.f0");
    let declarations = (0..7)
        .map(|i| format!("static A{i}:bool={expr};"))
        .collect::<String>();
    let source = format!("struct S{{{fields}}}{declarations}");
    raw(&source);
    reject(
        &format!("{source}static EXTRA:bool={expr};"),
        "mixed dependency edge",
    );
    let source = (0..4095)
        .map(|i| format!("static A{i}:i32=C+C+C+C;"))
        .collect::<String>();
    raw(&format!("const C:i32=1;{source}static LAST:i32=C+C+C+C;"));
    reject(
        &format!("const C:i32=1;{source}static LAST:i32=C+C+C+C+C;"),
        "constant dependency edge",
    );
}
#[test]
fn static_required_parsing_preserves_node_and_cumulative_boundaries() {
    raw(&format!("static B:bool={};", conjunction(1366, "true")));
    cli(
        &format!("static B:bool={};", conjunction(1367, "true")),
        "check",
        1,
        "4096 nodes",
    );
    let expr = conjunction(1024, "true");
    let declarations = (0..85)
        .map(|i| format!("static B{i}:bool={expr};"))
        .collect::<String>();
    parser::parse(&declarations).unwrap(); // Evaluation's shared budget is a separate, earlier intersection.
    cli(
        &format!("{declarations}static EXTRA:bool={expr};"),
        "check",
        1,
        "cumulative required constant parsing",
    );
}
