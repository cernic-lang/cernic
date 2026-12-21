use cernic::{backend::TemporaryDirectory, check, lowering, source::Source};
use std::process::{Command, Output};

fn cli(text: &str, command: &str) -> Output {
    let dir = TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let input = dir.path().join("enums.cernic");
    std::fs::write(&input, text).unwrap();
    Command::new(env!("CARGO_BIN_EXE_cernic"))
        .arg(command)
        .arg(input)
        .output()
        .unwrap()
}
fn accepts(text: &str) {
    let p = check(&Source::new("enums", text)).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    lowering::lower(&p).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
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
fn approved_example_and_cli_views() {
    let text = include_str!("../examples/nominal_enums.cernic");
    for command in ["check", "tokens", "ast", "ir"] {
        let out = cli(text, command);
        assert!(out.status.success(), "{out:?}");
    }
    native(text);
}

#[test]
fn single_variant_forward_names_and_separate_namespaces() {
    native(
        "const E:i32=42;fn f()->E{return E::Only;}enum E{Only,}fn main()->i32{let E:i32=7;let x:E=f();if x==E::Only&&E==7{return 42;}return 0;}",
    );
}

#[test]
fn all_ordered_variant_pairs_independent_oracle() {
    for copy in ["", "copy "] {
        let mut source = format!("{copy}enum E{{A,B,C}}fn main()->i32{{");
        for (i, a) in ["A", "B", "C"].iter().enumerate() {
            for (j, b) in ["A", "B", "C"].iter().enumerate() {
                source.push_str(&format!("let a{i}{j}:E=E::{a};let b{i}{j}:E=E::{b};if (a{i}{j}==b{i}{j})!={}|| (b{i}{j}!=a{i}{j})!={}{{return 1;}}",i==j,i!=j));
            }
        }
        source.push_str("return 42;}");
        native(&source);
    }
}

#[test]
fn repeated_noncopy_inspection_move_call_and_return() {
    for copy in ["", "copy "] {
        native(&format!(
            "{copy}enum E{{A}}fn make(n:&mut i32)->E{{*n=*n+1;return E::A;}}fn id(e:E)->E{{return move e;}}fn main()->i32{{var n:i32=0;id(make(&mut n));make(&mut n);if n==2{{return 42;}}return 0;}}"
        ));
    }
    native(
        "enum E{A,B}fn id(e:E)->E{return move e;}fn main()->i32{let a:E=id(E::B);if a!=E::B{return 1;}if a!=id(E::B){return 2;}let b:E=move a;if b==E::B{drop b;return 42;}return 0;}",
    );
    rejects(
        "enum E{A}fn main()->i32{let a:E=E::A;let b:E=a;return 0;}",
        "explicit move",
    );
    rejects(
        "enum E{A}fn main()->i32{let a:E=E::A;drop a;if a==E::A{return 0;}return 1;}",
        "moved-from or destroyed",
    );
}

#[test]
fn enum_constants_defaults_repetition_and_required_comparisons() {
    native(
        "enum E{A,B}const C:E=E::B;struct S{x:E=C}const_assert(C!=E::A);copy enum K{One,Two}const A:[K;2]=[K::Two;2];const_assert(A[1]==K::Two);fn main()->i32{let x:S=S{};let y:S=S{};let a:E=C;let b:E=C;let empty:[K;0]=[K::One;0];if x.x==y.x&&a==b{return 42;}return 0;}",
    );
    rejects("enum E{A}const X:[E;0]=[E::A;0];", "Copy");
    rejects(
        "enum E{A}const_assert(true || E::Missing==E::A);",
        "unknown enum variant",
    );
}

#[test]
fn borrowed_static_and_runtime_index_inspections() {
    native(
        "enum E{A,B}static S:[E;2]=[E::A,E::B];fn at()->&E from S[1]{return &S[1];}fn main()->i32{let r:&E=at();let a:[E;2]=[E::A,E::B];let i:i32=1;let b:&[E;2]=&a;if *r==a[i]&&b[i]==E::B{return 42;}return 0;}",
    );
}

#[test]
fn addressable_enum_whole_replacement_and_copy_read() {
    native(
        "copy enum E{A,B}fn read(r:&E)->E{return *r;}fn main()->i32{var x:E=E::A;let r:&E=&x;let y:E=read(r);x=E::B;let q:&E=&x;if y==E::A&&*q==E::B{return 42;}return 0;}",
    );
}

#[test]
fn enum_replacement_and_numeric_operations_remain_restricted() {
    rejects(
        "enum E{A,B}fn f()->unit{var x:E=E::A;let r:&mut E=&mut x;*r=E::B;}",
        "unsupported",
    );
    rejects(
        "copy enum E{A,B}struct S{x:E}fn f()->unit{var s:S=S{x:E::A};s.x=E::B;}",
        "unsupported",
    );
    for op in [
        "+", "-", "*", "/", "%", "&", "|", "^", "<<", ">>", "<", ">", "<=", ">=",
    ] {
        rejects(
            &format!("copy enum E{{A}}fn f()->unit{{let x:E=E::A;let b:bool=x{op}E::A;}}"),
            "integer",
        );
    }
    rejects(
        "enum E{A}fn f()->unit{let n:i32=i32.checked(E::A);}",
        "integer",
    );
    rejects("enum E{A}fn f()->unit{if E::A{return;}}", "bool");
}

#[test]
fn nominal_mismatch_and_unsupported_declaration_forms() {
    rejects(
        "enum A{X}enum B{X}fn f()->unit{let b:bool=A::X==B::X;}",
        "incompatible",
    );
    for source in [
        "enum E{}",
        "enum E{A,A}",
        "enum E{A(i32)}",
        "enum E{A{x:i32}}",
        "enum E{A=1}",
        "enum E<T>{A}",
        "fn f()->unit{enum E{A}}",
    ] {
        let out = cli(source, "check");
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(!String::from_utf8_lossy(&out.stderr).contains("panicked"));
    }
    rejects("struct E{x:i32}enum E{A}", "duplicate");
    rejects("enum E{A}drop E(self){}", "enum destructors");
    rejects("struct S{x:i32}fn f()->unit{let x:S=S::A;}", "enum type");
}

#[test]
fn inspection_preserves_loan_and_descriptor_restrictions() {
    rejects(
        "enum E{A}fn f()->unit{var x:E=E::A;let r:&mut E=&mut x;let b:bool=x==E::A;let c:bool=*r==E::A;return;}",
        "loan",
    );
    rejects(
        "enum E{A}fn f()->unit{let r:&E;let b:bool=*r==E::A;return;}",
        "initialized",
    );
    rejects(
        "enum E{A}fn f()->unit{let x:E=E::A;let r:&E=&x;let y:E=*r;}",
        "non-Copy",
    );
    accepts("enum E{A}fn f()->unit{let x:E=E::A;let r:&E=&x;let b:bool=*r==x;drop x;return;}");
}

#[test]
fn comparison_captures_left_before_rhs_consumes_owner_and_runs_calls_once() {
    native(
        "enum E{A,B}fn take(e:E)->E{drop e;return E::B;}fn make(n:&mut i32)->E{*n=*n+1;if *n==1{return E::A;}return E::B;}fn main()->i32{let x:E=E::A;if x==take(move x){return 1;}var n:i32=0;if make(&mut n)==make(&mut n){return 2;}if n!=2{return 3;}if false&&make(&mut n)==E::A{return 4;}if n==2{return 42;}return 5;}",
    );
}

#[test]
fn positive_and_zero_repetition_evaluate_initializer_correctly() {
    native(
        "copy enum E{A,B}fn make(n:&mut i32)->E{*n=*n+1;return E::B;}fn main()->i32{var n:i32=0;let z:[E;0]=[make(&mut n);0];let a:[E;3]=[make(&mut n);3];if n==1&&a[0]==E::B&&a[2]==E::B{return 42;}return 0;}",
    );
    for count in [0, 1, 2] {
        rejects(
            &format!("enum E{{A}}fn f()->unit{{let a:[E;{count}]=[E::A;{count}];return;}}"),
            "Copy",
        );
    }
}

#[test]
fn delayed_initialization_joins_loop_reentry_and_copy_vacating() {
    native(
        "enum E{A,B}fn choose(b:bool)->E{let x:E;if b{x=E::A;}else{x=E::B;}return move x;}fn main()->i32{var i:i32=0;while i<3{let x:E=choose(i==1);if i==1&&x!=E::A{return 1;}i=i+1;}return 42;}",
    );
    rejects(
        "copy enum E{A}fn f()->unit{let x:E=E::A;let y:E=move x;let b:bool=x==E::A;return;}",
        "moved-from or destroyed",
    );
    rejects(
        "copy enum E{A}fn f()->unit{let x:E=E::A;drop x;let b:bool=x==E::A;return;}",
        "moved-from or destroyed",
    );
    rejects(
        "enum E{A}fn f()->unit{let x:E;let b:bool=x==E::A;return;}",
        "initialized",
    );
    rejects(
        "enum E{A}fn f()->unit{let x:E=E::A;drop x;x=E::A;return;}",
        "immutable",
    );
    rejects(
        "enum E{A}fn f(b:bool)->unit{let x:E;if b{x=E::A;}let c:bool=x==E::A;return;}",
        "initialized",
    );
    rejects(
        "enum E{A}fn f()->unit{var x:E=E::A;x=move x;return;}",
        "destination",
    );
}

#[test]
fn aggregate_arguments_returns_and_recursive_enum_calls() {
    native(
        "enum E{A,B}struct S{n:i64,a:[E;2]}fn id(s:S)->S{return move s;}fn pick(n:i32)->E{if n==0{return E::B;}return pick(n-1);}fn main()->i32{let s:S=id(S{n:9223372036854775807,a:[E::A,pick(8)]});let q:&E=&s.a[1];if s.n==9223372036854775807&&*q==E::B&&s.a[0]==E::A{return 42;}return 0;}",
    );
    rejects("enum E{A}copy struct S{e:E}", "Copy");
    rejects(
        "enum E{A}fn f()->unit{let a:[E;0]=[];let b:[E;0]=a;return;}",
        "explicit move",
    );
    rejects(
        "enum E{A}struct S{e:E}fn f()->unit{let s:S=S{e:E::A};let e:E=s.e;return;}",
        "non-Copy",
    );
}

#[test]
fn enum_borrowed_contracts_compose_and_preserve_exact_static_origins() {
    native(
        "enum E{A,B}struct S{v:[E;2]}static X:S=S{v:[E::A,E::B]};fn whole()->&S from X{return &X;}fn part(s:&S)->&E from s.v[1]{return &s.v[1];}fn forward()->&E from X.v[1]{return part(whole());}fn main()->i32{let r:&E=forward();let q:&E=&*r;if *q==E::B{return 42;}return 0;}",
    );
    rejects(
        "enum E{A}static X:E=E::A;static Y:E=E::A;fn f()->&E from X{return &Y;}",
        "origin",
    );
    rejects(
        "enum E{A}static X:[E;2]=[E::A,E::A];fn f()->&E from X[0]{return &X[1];}",
        "origin",
    );
    rejects(
        "copy enum E{A}static X:E=E::A;fn f()->E{return X;}",
        "static",
    );
    rejects(
        "enum E{A}static X:E=E::A;fn f()->unit{let r:&mut E=&mut X;return;}",
        "static",
    );
}

#[test]
fn variant_and_constant_values_are_not_places() {
    for expression in ["E::A", "(E::A)", "C", "(C)"] {
        for operation in [
            format!("let r:&E=&{expression};"),
            format!("let x:E=move {expression};"),
            format!("drop {expression};"),
            format!("{expression}=E::A;"),
        ] {
            let out = cli(
                &format!("enum E{{A}}const C:E=E::A;fn f()->unit{{{operation}return;}}"),
                "check",
            );
            assert_eq!(out.status.code(), Some(1), "{operation}: {out:?}");
            assert!(String::from_utf8_lossy(&out.stderr).contains("error"));
        }
    }
    for expression in ["E::A()", "E::A::B", "E::", "::A", "A"] {
        let out = cli(
            &format!("enum E{{A}}fn f()->E{{return {expression};}}"),
            "check",
        );
        assert_eq!(out.status.code(), Some(1), "{out:?}");
    }
    native(
        "copy enum enum{enum}fn enum(enum:enum)->enum{return enum;}fn main()->i32{let enum:enum=enum(enum::enum);if enum==enum::enum{return 42;}return 0;}",
    );
}

#[test]
fn required_enum_rejections_are_checked_even_when_unused_or_skipped() {
    rejects("enum E{A}const X:E=E::Missing;", "unknown enum variant");
    rejects("enum E{A}struct S{e:E=E::Missing}", "unknown enum variant");
    rejects("enum E{A}static X:E=E::Missing;", "unknown enum variant");
    rejects("enum E{A}struct S{e:E}const S:S=S{};", "missing");
    rejects("enum E{A}const X:[i32;E::A]=[];", "integer");
    rejects("enum E{A}const X:E=Y;const Y:E=X;", "cycle");
    rejects(
        "enum E{A}enum F{A}const_assert(true||E::A==F::A);",
        "incompatible",
    );
}
