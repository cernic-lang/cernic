use cernic::{backend::TemporaryDirectory, check, lowering, source::Source};
use std::process::{Command, Output};
fn cli(text: &str, command: &str) -> Output {
    let dir = TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("indexed.cernic");
    std::fs::write(&path, text).unwrap();
    Command::new(env!("CARGO_BIN_EXE_cernic"))
        .arg(command)
        .arg(path)
        .output()
        .unwrap()
}
fn accepts(text: &str) {
    let p = check(&Source::new("indexed", text)).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    lowering::lower(&p).unwrap_or_else(|e| panic!("{e}\n{text}"));
    for command in ["check", "ir"] {
        let out = cli(text, command);
        assert_eq!(out.status.code(), Some(0), "{command}: {out:?}\n{text}");
    }
}
fn rejects(text: &str, reason: &str) {
    let e = check(&Source::new("indexed", text)).unwrap_err();
    assert!(
        e.message.contains(reason),
        "{e:?}; expected {reason}\n{text}"
    );
    let out = cli(text, "check");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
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
        assert!(!out.status.success());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(&format!("Cernic panic: {reason}")),
            "{out:?}"
        );
    }
}
#[test]
fn integer_widths_and_full_width_bounds() {
    for ty in ["i32", "i64", "u32", "u64"] {
        native(&format!(
            "fn get(a:&[i32;3],i:{ty})->i32{{return a[i];}}fn main()->i32{{let a:[i32;3]=[10,20,42];return get(&a,2);}}"
        ));
        for value in ["0", "1", "2"] {
            accepts(&format!(
                "fn f()->i32{{let a:[i32;3]=[10,20,42];let i:{ty}={value};return a[i];}}"
            ));
        }
    }
    for (ty, value) in [
        ("i32", "-1"),
        ("i32", "-2147483648"),
        ("i64", "-9223372036854775808"),
        ("u32", "4294967295"),
        ("u64", "18446744073709551615"),
        ("u64", "4294967296"),
        ("i64", "4294967296"),
        ("i32", "2"),
    ] {
        panics(
            &format!("fn main()->i32{{let a:[i32;2]=[42,42];let i:{ty}={value};return a[i];}}"),
            "array index out of bounds",
        );
    }
}
#[test]
fn resolved_classification_and_required_failures_do_not_fall_back() {
    native(
        "const I:i32=0;fn index()->i32{return 1;}fn main()->i32{let a:[i32;2]=[0,42];let I:i32=index();return a[(I)];}",
    );
    native(
        "copy struct C{x:i32}const C:C=C{x:1};fn main()->i32{let a:[i32;2]=[0,42];return a[C.x];}",
    );
    for (e, reason) in [
        ("1/0", "division by zero"),
        ("2147483647+1", "overflow"),
        ("-1", "negative final"),
        ("2147483648", "out of range"),
        ("missing", "unresolved"),
        ("2", "out of bounds"),
        ("true", "integer result"),
    ] {
        rejects(
            &format!("fn f()->i32{{let a:[i32;2]=[0,42];return a[{e}];}}"),
            reason,
        );
    }
    panics(
        "fn main()->i32{let a:[i32;1]=[42];let i:i32=0;return a[i+1/0];}",
        "division by zero",
    );
    rejects(
        "fn f(i:i32)->unit{let a:[i32;i];return;}",
        "runtime-dependent",
    );
    rejects(
        "fn f(a:&[i32;2],i:i32)->&i32 from a[i]{return &a[0];}",
        "runtime-dependent",
    );
    rejects(
        "static I:i32=0;fn f(i:i32)->i32{let a:[i32;1]=[42];return a[i+I];}",
        "static value reads",
    );
}
#[test]
fn nested_indices_calls_fields_and_dereferences() {
    native(
        "struct I{x:i32}fn id(i:i32)->i32{return i;}fn main()->i32{let a:[[i32;2];2]=[[0,0],[0,42]];let i:I=I{x:1};let r:&i32=&i.x;let indices:[i32;2]=[0,1];return ((a))[id(indices[*r])][i.x];}",
    );
    native(
        "struct P{x:i32,y:i64}struct O{v:[P;2]}fn main()->i32{var o:O=O{v:[P{x:1,y:2},P{x:3,y:4}]};let i:u64=1;o.v[i].x=42;return o.v[i].x;}",
    );
}
#[test]
fn index_type_rejections() {
    for (ty, value) in [("bool", "true"), ("unit", "()"), ("[i32;1]", "[0]")] {
        rejects(
            &format!("fn f()->i32{{let a:[i32;1]=[42];let i:{ty}={value};return a[i];}}"),
            "requires an integer",
        );
    }
}
#[test]
fn stable_destinations_and_short_circuit_rhs() {
    native(
        "fn change(i:&mut i32)->i32{*i=1;return 42;}fn main()->i32{var a:[i32;2]=[0,0];var i:i32=0;a[i]=change(&mut i);if a[0]==42&&a[1]==0&&i==1{return 42;}return 0;}",
    );
    native(
        "fn change(i:&mut i32)->bool{*i=1;return true;}fn main()->i32{var a:[[bool;2];2]=[[false,false],[false,false]];var i:i32=0;let r:&mut [[bool;2];2]=&mut a;r[i][i]=true&&change(&mut i);if a[0][0]&&!a[1][1]&&i==1{return 42;}return 0;}",
    );
}
#[test]
fn copy_reads_and_noncopy_leaf_reads() {
    native(
        "copy struct P{x:i32}fn main()->i32{let a:[P;1]=[P{x:42}];let i:i32=0;var p:P=a[i];p.x=1;return a[i].x;}",
    );
    native("struct P{x:i32}fn main()->i32{let a:[P;1]=[P{x:42}];let i:i32=0;return a[i].x;}");
    native(
        "fn main()->i32{let a:[[i32;1];1]=[[42]];let i:i32=0;var b:[i32;1]=a[i];b[0]=1;return a[0][0];}",
    );
    rejects(
        "struct P{x:i32}fn f(i:i32)->unit{let a:[P;1]=[P{x:42}];let p:P=a[i];return;}",
        "requires Copy",
    );
    rejects(
        "fn f(i:i32)->unit{let a:[i32;1]=[42];let x:i32=move a[i];return;}",
        "whole local",
    );
    rejects(
        "fn f(i:i32)->unit{let a:[i32;1]=[42];drop a[i];return;}",
        "whole local",
    );
}
#[test]
fn writes_preserve_permissions_initialization_and_adaptation() {
    native(
        "fn f(a:&mut [i64;1],i:i32,v:i32)->unit{a[i]=v;return;}fn main()->i32{var a:[i64;1]=[0];f(&mut a,0,42);if a[0]==42{return 42;}return 0;}",
    );
    for (text, reason) in [
        (
            "fn f(i:i32)->unit{let a:[i32;1]=[0];a[i]=42;return;}",
            "mutable owner",
        ),
        (
            "fn f(a:&[i32;1],i:i32)->unit{a[i]=42;return;}",
            "exclusive reference",
        ),
        (
            "fn f(i:i32)->unit{var a:[i32;1];a[i]=42;return;}",
            "uninitialized",
        ),
        (
            "fn f(i:i32)->unit{var a:[[i32;1];1]=[[0]];a[i]=[42];return;}",
            "primitive subobject",
        ),
        (
            "fn f(i:i32)->unit{var a:[i32;1]=[0];a[i]=true;return;}",
            "incompatible",
        ),
    ] {
        rejects(text, reason);
    }
}
#[test]
fn conservative_regions_keep_known_prefix_disjointness() {
    native(
        "struct P{left:[i32;1],right:[i32;1]}fn main()->i32{var p:P=P{left:[0],right:[0]};let i:i32=0;let r:&mut i32=&mut p.left[0];p.right[i]=42;*r=1;return p.right[i];}",
    );
    native(
        "fn main()->i32{var a:[[i32;1];2]=[[0],[0]];let i:i32=0;let r:&mut i32=&mut a[0][0];a[1][i]=42;*r=1;return a[1][i];}",
    );
    for body in [
        "let r:&mut i32=&mut a[0];let x:i32=a[i];*r=1;",
        "let r:&i32=&a[0];a[i]=42;let x:i32=*r;",
        "let r:&mut i32=&mut a[0];a[i]=42;*r=1;",
    ] {
        rejects(
            &format!("fn f(i:i32)->unit{{var a:[i32;2]=[0,0];{body}return;}}"),
            "loan",
        );
    }
    native(
        "fn main()->i32{var a:[i32;2]=[0,0];let i:i32=1;let r:&mut i32=&mut a[0];*r=1;a[i]=42;let s:&i32=&a[1];return a[i]+*s-42;}",
    );
}
#[test]
fn runtime_persistent_borrows_and_static_direct_access_reject() {
    for target in ["A[i]", "((A)[i])"] {
        rejects(
            &format!("static A:[i32;1]=[42];fn f(i:i32)->unit{{let r:&i32=&{target};return;}}"),
            "runtime-indexed persistent borrowing",
        );
    }

    for target in ["a[i]", "(a[i])", "(*r)[i]"] {
        for amp in ["&", "&mut "] {
            rejects(
                &format!(
                    "fn f(i:i32)->unit{{var a:[i32;1]=[42];let r:&mut [i32;1]=&mut a;let q:{amp}i32={amp}{target};return;}}"
                ),
                "runtime-indexed persistent borrowing",
            );
        }
    }
    rejects(
        "static A:[i32;1]=[42];fn f(i:i32)->i32{return A[i];}",
        "static",
    );
}
#[test]
fn static_origins_forwarding_and_full_width_payloads() {
    native(
        "static I:i32=1;fn index(p:&i32)->i32{return *p;}fn main()->i32{let a:[i32;2]=[0,42];return a[index(&I)];}",
    );
    native(
        "static A:[u64;2]=[0,18446744073709551615];fn get()->&[u64;2] from A{return &A;}fn id(a:&[u64;2])->&[u64;2] from a{return a;}fn main()->i32{let r:&[u64;2]=id(get());let i:u32=1;if r[i]==18446744073709551615{return 42;}return 0;}",
    );
    panics(
        "static A:[i32;1]=[42];fn main()->i32{let r:&[i32;1]=&A;let i:u64=4294967296;return r[i];}",
        "array index out of bounds",
    );
}
#[test]
fn zero_lengths_and_zero_sized_elements_are_checked() {
    native(
        "fn main()->i32{var a:[unit;1]=[()];let i:i32=0;a[i]=();let r:&mut [unit;1]=&mut a;r[i]=();return 42;}",
    );
    for ty in ["i32", "unit"] {
        panics(
            &format!("fn main()->i32{{let a:[{ty};0]=[];let i:i32=0;let x:{ty}=a[i];return 42;}}"),
            "array index out of bounds",
        );
    }
    native(
        "copy struct Z{u:unit}fn main()->i32{let a:[unit;2]=[();2];let b:[Z;2]=[Z{u:()};2];let i:i32=1;let u:unit=a[i];let z:Z=b[i];return 42;}",
    );
    panics(
        "fn main()->i32{let a:[unit;2]=[();2];let i:i32=2;let u:unit=a[i];return 42;}",
        "array index out of bounds",
    );
}
#[test]
fn owner_storage_remains_coherent_across_transfers_and_replacement() {
    native(
        "fn pass(a:[i64;2])->[i64;2]{return move a;}fn main()->i32{var a:[i64;2]=[0,1];let i:i32=0;a[i]=9223372036854775807;let b:[i64;2]=a;let c:[i64;2]=pass(move a);a=[42,0];let r:&[i64;2]=&a;if b[0]==9223372036854775807&&c[i]==9223372036854775807&&r[i]==42{a[1]=42;return 42;}return 0;}",
    );
    native("fn main()->i32{var a:[i32;1]=[0];let i:i32=0;a[0]=42;return a[i];}");
}
#[test]
fn destination_storage_cannot_be_invalidated_by_index_or_rhs() {
    rejects(
        "fn take(a:[i32;1])->i32{return 0;}fn f()->i32{let a:[i32;1]=[42];return a[take(move a)];}",
        "invalidate storage",
    );
    rejects(
        "fn change(a:&mut [i32;1])->i32{a[0]=0;return 42;}fn f(i:i32)->unit{var a:[i32;1]=[0];a[i]=change(&mut a);return;}",
        "protected",
    );
    native(
        "fn read(a:&[i32;1])->i32{return a[0];}fn main()->i32{var a:[i32;1]=[42];let i:i32=0;a[i]=read(&a);return a[0];}",
    );
}
#[test]
fn retained_ancestors_and_mixed_origins_remain_conservative() {
    rejects(
        "fn f(i:i32)->i32{var a:[[i32;1];1]=[[42]];let r:&mut [[i32;1];1]=&mut a;let q:&[i32;1]=&r[0];drop r;return q[i];}",
        "parent",
    );
    rejects(
        "fn f(flag:bool,i:i32)->i32{var a:[i32;1]=[42];var b:[i32;1]=[42];let r:&mut [i32;1];if flag{r=&mut a;}else{r=&mut b;}let x:i32=a[i];return r[i]+x;}",
        "loan",
    );
}
#[test]
fn repeated_accesses_and_nested_zero_repetition_keep_static_checks() {
    native(
        "fn main()->i32{var a:[i32;6]=[0;6];var i:i32=0;while i<6{a[i]=(i+1)*2;i=i+1;}i=0;var sum:i32=0;while i<6{sum=sum+a[i];i=i+1;}return sum;}",
    );
    native("fn main()->i32{let a:[i32;0]=[];let i:i32=0;let skipped:[i32;0]=[a[i];0];return 42;}");
    rejects(
        "fn f(i:i32)->unit{let a:[i32;1];let skipped:[i32;0]=[a[i];0];return;}",
        "uninitialized",
    );
}
#[test]
fn executable_combined_nesting_and_existing_limits() {
    let mut expr = "0".to_string();
    for _ in 0..24 {
        expr = format!("id({expr})");
    }
    native(&format!(
        "fn id(i:i32)->i32{{return i;}}static A:[[i32;1];1]=[[42]];fn get()->&[[i32;1];1] from A{{return &A;}}fn main()->i32{{let r:&[[i32;1];1]=get();let i:i32=0;return r[({expr})][i];}}"
    ));
    let mut ty = "i32".to_string();
    let mut value = "42".to_string();
    let mut path = "a".to_string();
    for _ in 0..28 {
        ty = format!("[{ty};1]");
        value = format!("[{value}]");
        path.push_str("[i]");
    }
    native(&format!(
        "fn main()->i32{{let a:{ty}={value};let i:i32=0;return {path};}}"
    ));
    let mut nested = "i".to_string();
    for _ in 0..60 {
        nested = format!("a[{nested}]");
    }
    native(&format!(
        "fn main()->i32{{let a:[i32;1]=[0];let i:i32=0;return {nested}+42;}}"
    ));
    let excessive = format!("{}i{}", "(".repeat(65), ")".repeat(65));
    rejects(
        &format!("fn f(i:i32)->i32{{let a:[i32;1]=[42];return a[{excessive}];}}"),
        "nesting",
    );
}
#[test]
fn ordinary_and_required_index_node_budgets_are_distinct() {
    fn tree(depth: usize, leaf: &str) -> String {
        if depth == 0 {
            leaf.into()
        } else {
            let c = tree(depth - 1, leaf);
            format!("({c}+{c})")
        }
    }
    let required = tree(8, "0");
    native(&format!(
        "fn main()->i32{{let a:[i32;1]=[42];return a[{required}];}}"
    ));
    let runtime = tree(8, "i");
    rejects(
        &format!("fn f(i:i32)->i32{{let a:[i32;1]=[42];return a[{runtime}];}}"),
        "512",
    );
    let runtime = tree(6, "i");
    native(&format!(
        "fn main()->i32{{let a:[i32;1]=[42];let i:i32=0;return a[{runtime}];}}"
    ));
}

#[test]
fn nested_required_contexts_inside_runtime_indices_remain_required() {
    native(
        "fn take(a:[i32;0])->i32{return 0;}fn main()->i32{let a:[i32;1]=[42];let i:i32=0;return a[take([a[i+1];0])];}",
    );
    native(
        "fn take(a:[i32;1])->i32{return a[0];}fn main()->i32{let a:[i32;1]=[42];let i:i32=0;return a[take([i;1])];}",
    );
    rejects(
        "fn take(a:[i32;1])->i32{return 0;}fn f(i:i32)->i32{let a:[i32;1]=[42];return a[take([0;i])];}",
        "runtime-dependent",
    );
    rejects(
        "fn take(a:[i32;1])->i32{return 0;}fn f(i:i32)->i32{let a:[i32;1]=[42];return a[take([i;1/0])];}",
        "division by zero",
    );
}
#[test]
fn combined_nominal_path_and_runtime_call_depth() {
    let mut prefix = "copy struct L{x:[i32;1]=[42]}".to_string();
    let mut ty = "L".to_string();
    let mut value = "L{}".to_string();
    let mut path = String::new();
    for i in 0..28 {
        prefix.push_str(&format!("copy struct S{i}{{x:{ty}}}"));
        value = format!("S{i}{{x:{value}}}");
        ty = format!("S{i}");
        path.push_str(".x");
    }
    let mut index = "i".to_string();
    for _ in 0..30 {
        index = format!("id({index})");
    }
    native(&format!(
        "{prefix}static A:{ty}={value};fn id(i:i32)->i32{{return i;}}fn get()->&{ty} from A{{return &A;}}fn main()->i32{{let a:&{ty}=get();let i:i32=0;{{return a{path}.x[{index}];}}}}"
    ));
}
#[test]
fn end_to_end_runtime_indexing_example_supports_every_cli_view() {
    let text = include_str!("../examples/runtime_indexing.cernic");
    native(text);
    for command in ["tokens", "ast"] {
        let out = cli(text, command);
        assert_eq!(out.status.code(), Some(0), "{out:?}");
    }
}
