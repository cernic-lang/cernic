//! Normal executable probes run in development, release and MSRV test matrices.
use cernic::{backend::TemporaryDirectory, check, lowering, source::Source};
fn cli(text: &str, command: &str) -> std::process::Output {
    let dir = TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("enum-limits.cernic");
    std::fs::write(&path, text).unwrap();
    std::process::Command::new(env!("CARGO_BIN_EXE_cernic"))
        .args([command])
        .arg(path)
        .output()
        .unwrap()
}
fn accepts(text: &str) {
    let out = cli(text, "check");
    assert!(out.status.success(), "{out:?}");
}
fn rejects(text: &str, reason: &str) {
    let out = cli(text, "check");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(reason),
        "{out:?}"
    );
}
fn declaration(n: usize, count: usize) -> String {
    format!(
        "enum E{n}{{{}}}",
        (0..count)
            .map(|i| format!("V{i}"))
            .collect::<Vec<_>>()
            .join(",")
    )
}

#[test]
fn exact_individual_and_cumulative_variant_boundaries() {
    accepts(&format!(
        "{}const C:E0=E0::V4095;const_assert(C==E0::V4095);",
        declaration(0, 4096)
    ));
    rejects(
        &declaration(0, 4097),
        "enum variant declaration resource limit",
    );
    let four = (0..4).map(|i| declaration(i, 4096)).collect::<String>();
    accepts(&four);
    rejects(
        &(four + &declaration(4, 1)),
        "enum variant declaration resource limit",
    );
    rejects(
        &(0..4097).map(|i| declaration(i, 1)).collect::<String>(),
        "nominal declaration resource limit",
    );
}

#[test]
fn enum_materialization_and_component_limits_remain_shared() {
    let prefix = "copy enum E{A,B}const A:[E;1024]=[E::B;1024];";
    let body = (0..63)
        .map(|i| format!("let a{i}:[E;1024]=A;"))
        .collect::<String>();
    accepts(&format!("{prefix}fn f()->unit{{{body}return;}}"));
    rejects(
        &format!("{prefix}fn f()->unit{{{body}let extra:[E;1024]=A;return;}}"),
        "materialization/repetition resource limit",
    );
    rejects(
        "copy enum E{Only}const A:[E;1025]=[E::Only;1025];",
        "component resource limit",
    );
}

#[test]
fn padded_enum_static_data_reaches_physical_cap_without_alias_bypass() {
    let prefix = "copy enum E{A,B}copy struct P{e:E,n:u64}const A:[P;512]=[P{e:E::B,n:42};512];";
    let statics = (0..128)
        .map(|i| format!("static S{i}:[P;512]=A;"))
        .collect::<String>();
    accepts(&format!(
        "{prefix}{statics}fn f()->bool{{let a:&[P;512]=&S0;let b:&[P;512]=&S0;return a[0].e==b[511].e;}}"
    ));
    rejects(
        &format!("{prefix}{statics}static EXTRA:unit=();"),
        "cumulative static data resource limit",
    );
}

#[test]
fn comparison_instructions_share_compilation_wide_budget() {
    // Many comparisons in distinct lexical scopes avoid unrelated duplicate names.
    let body = "{let b:bool=e==E::A;}".repeat(100);
    let many = |count| {
        format!(
            "enum E{{A}}{}",
            (0..count)
                .map(|i| format!("fn f{i}()->unit{{let e:E=E::A;{body}return;}}"))
                .collect::<String>()
        )
    };
    accepts(&many(2));
    let p = lowering::lower(&check(&Source::new("valid comparisons", many(2))).unwrap()).unwrap();
    assert!(
        p.program()
            .functions
            .iter()
            .flat_map(|f| &f.blocks)
            .map(|b| b.instructions.len())
            .sum::<usize>()
            < 262144
    );
    rejects(&many(400), "generated IR instruction resource limit");
}

#[test]
fn combined_enum_paths_defaults_calls_repetition_and_scopes_use_normal_stack() {
    let mut prefix = "copy enum E{A,B}const C:E=E::B;copy struct S0{a:[E;1]=[C;1]}".to_owned();
    for i in 1..=30 {
        prefix.push_str(&format!("copy struct S{i}{{s:S{}=S{}{{}}}}", i - 1, i - 1));
    }
    let path = format!("{}.a[0]", vec!["s"; 30].join("."));
    prefix.push_str(&format!("const V:S30=S30{{}};const_assert(V.{path}==C);static X:S30=V;fn get()->&S30 from X{{return &X;}}fn id(e:E)->E{{return e;}}fn forward(r:&E)->&E from r{{return r;}}"));
    let mut expr = "E::B".to_owned();
    for _ in 0..30 {
        expr = format!("id({expr})");
    }
    let scopes = "{".repeat(20);
    let exits = "}".repeat(20);
    let text = format!(
        "{prefix}fn main()->i32{{{scopes}let r:&S30=get();let q:&E=forward(&r.{path});let a:[E;1]=[{expr};1];let i:i32=0;if *q==a[i]{{return 42;}}{exits}return 0;}}"
    );
    for command in ["check", "ir"] {
        let out = cli(&text, command);
        assert!(out.status.success(), "{out:?}");
    }
    if cfg!(all(
        target_arch = "x86_64",
        any(
            all(target_os = "windows", target_env = "msvc"),
            all(target_os = "linux", target_env = "gnu")
        )
    )) {
        let out = cli(&text, "run");
        assert_eq!(out.status.code(), Some(42), "{out:?}");
    }
    let mut deep = "E::A".to_owned();
    for _ in 0..65 {
        deep = format!("id({deep})");
    }
    rejects(
        &format!("copy enum E{{A}}fn id(e:E)->E{{return e;}}fn f()->E{{return {deep};}}"),
        "nesting",
    );
}

#[test]
fn enum_inspection_composes_with_deep_parser_index_and_group_boundaries() {
    let mut index = "i".to_owned();
    for _ in 0..60 {
        index = format!("indices[{index}]");
    }
    let text = format!(
        "enum E{{A,B}}fn main()->i32{{let a:[E;1]=[E::B];let indices:[i32;1]=[0];let i:i32=0;if a[{index}]==E::B{{return 42;}}return 0;}}"
    );
    for command in ["check", "ir"] {
        let out = cli(&text, command);
        assert!(out.status.success(), "{out:?}");
    }
    if cfg!(all(
        target_arch = "x86_64",
        any(
            all(target_os = "windows", target_env = "msvc"),
            all(target_os = "linux", target_env = "gnu")
        )
    )) {
        let out = cli(&text, "run");
        assert_eq!(out.status.code(), Some(42), "{out:?}");
    }
    let mut value = "E::A".to_owned();
    for _ in 0..62 {
        value = format!("({value})");
    }
    accepts(&format!("enum E{{A}}fn f()->E{{return {value};}}"));
}
