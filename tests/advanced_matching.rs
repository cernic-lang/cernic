use cernic::{check, lowering, source::Source};
fn accepts(text: &str) {
    lowering::lower(
        &check(&Source::new("advanced", text)).unwrap_or_else(|e| panic!("{e:?}\n{text}")),
    )
    .unwrap();
}
fn rejects(text: &str, reason: &str) {
    let e = check(&Source::new("advanced", text)).unwrap_err();
    assert!(e.message.contains(reason), "{e:?}\n{text}");
}
#[test]
fn required_nested_patterns_ranges_alternatives_and_guards() {
    accepts(
        "const A:[i32;2]=[20,22];const N:i32=match true{_=>match (){_=>match A{_=>42}}};const_assert(N==42);fn main()->i32{return N;}",
    );
    accepts(
        "enum E{A,B{n:i32,b:bool}}const EVAL:i32=match E::B{n:42,b:true}{E::A=>0,E::B{n:0..=10,b:_}=>1,E::B{n,b:true} if n>20=>n,E::B{n:_,b:false|true}=>2};const_assert(EVAL==42);fn main()->i32{return EVAL;}",
    );
    accepts(
        "const N:u64=18446744073709551615;const V:i32=match N{0..=18446744073709551614=>0,18446744073709551615=>42};const_assert(V==42);fn main()->i32{return V;}",
    );
    accepts(
        "struct S{a:[bool;2]}const V:i32=match S{a:[true,false]}{S{a:[true,false]}=>42,S{a:[_,_]}=>0};const_assert(V==42);fn main()->i32{return V;}",
    );
}
#[test]
fn required_guards_validate_unselected_operands_and_preserve_shadowing() {
    accepts(
        "const n:i32=0;const V:i32=match 42{n if n==42=>n,_=>1/0};const_assert(V==42);fn main()->i32{return V;}",
    );
    rejects("const V:i32=match 42{n if true=>n};", "non-exhaustive");
    rejects(
        "const V:i32=match true{true=>42,false=>missing};",
        "unresolved constant name",
    );
    rejects("const V:i32=match 42{0..=50=>42,20=>0,_=>1};", "redundant");
    rejects("const V:i32=match 42{n|_=>n};", "identical binding");
}

#[path = "support/process.rs"]
mod process;
fn native(text: &str) {
    accepts(text);
    let dir = cernic::backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let file = dir.path().join("advanced.cernic");
    std::fs::write(&file, text).unwrap();
    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_cernic"));
    cmd.arg("run").arg(file).current_dir(dir.path());
    let out = process::bounded(cmd);
    assert_eq!(out.status.code(), Some(42), "{out:?}");
}
#[test]
fn runtime_nested_products_ranges_and_alternatives() {
    native(
        "enum E{A,B(i32,bool)}fn main()->i32{let e:E=E::B(42,true);return match e{E::A=>0,E::B(0..=10,_)=>1,E::B(n,true|false)=>n};}",
    );
    native(
        "struct S{a:[bool;2]}fn main()->i32{let s:S=S{a:[true,false]};return match s{S{a:[true,false]}=>42,S{a:[_,_]}=>0};}",
    );
}
#[test]
fn runtime_guards_and_shadowing() {
    native(
        "enum E{A,B(i32)}fn main()->i32{let e:E=E::B(42);return match e{E::A=>0,E::B(n) if n==0=>1,E::B(n) if n==42=>n,E::B(_)=>2};}",
    );
}

#[test]
fn shared_exclusive_payload_borrows_and_guard_commitment() {
    native(include_str!("../examples/advanced_matching.cernic"));
}
#[test]
fn nested_consuming_decomposition_and_ignored_owners() {
    native(
        "struct S{x:i32} enum E{A,B(S,S)}fn main()->i32{let e:E=E::B(S{x:7},S{x:42});return match move e{E::A=>0,E::B(_,S{x})=>x};}",
    );
}

#[test]
fn all_integer_domains_preserve_exact_pattern_types() {
    for (ty, lo, hi) in [
        ("i8", "-128", "127"),
        ("u8", "0", "255"),
        ("i16", "-32768", "32767"),
        ("u16", "0", "65535"),
        ("i32", "-2147483648", "2147483647"),
        ("u32", "0", "4294967295"),
        ("i64", "-9223372036854775808", "9223372036854775807"),
        ("u64", "0", "18446744073709551615"),
    ] {
        native(&format!(
            "const N:{ty}={hi};const C:i32=match N{{{hi}=>42,{lo}..={hi}=>0}};fn f(n:{ty})->i32{{return match n{{{hi}=>42,{lo}..={hi}=>0}};}}fn main()->i32{{if C==42{{return f({hi});}}return 0;}}"
        ));
    }
}
#[test]
fn alternative_paths_and_binding_order_are_exact() {
    native(
        "enum E{A{x:i32,y:i32},B{x:i32,y:i32}}fn f(e:E)->i32{return match e{E::A{x:n,y:_}|E::B{x:_,y:n}=>n};}fn main()->i32{if f(E::A{x:42,y:7})==42{return f(E::B{x:7,y:42});}return 0;}",
    );
}
#[test]
fn mutable_sibling_payloads_and_nested_reference_paths() {
    native(
        "struct S{a:[i32;2]}enum E{V(S,i32)}fn set(x:&mut i32,y:&mut i32)->unit{*x=20;*y=22;return;}fn main()->i32{var e:E=E::V(S{a:[0,0]},0);match mut e{E::V(ref mut s,ref mut n)=>{set(&mut s.a[0],&mut *n);var i:i32=1;s.a[i]=*n;return s.a[0]+s.a[1];},}return 0;}",
    );
}
#[test]
fn payload_borrowing_rejects_escape_and_capture_invalidation() {
    rejects(
        "enum E{V(i32)}fn f(e:&E)->&i32 from e{match *e{E::V(ref n)=>{return n;},}return &42;}",
        "borrowed return",
    );
    rejects(
        "enum E{V(i32)}fn f()->i32{let e:E=E::V(42);let out:&i32;match e{E::V(ref n)=>{out=n;},}return *out;}",
        "cannot escape",
    );
    rejects(
        "enum E{V(i32)}fn change(e:&mut E)->bool{return true;}fn f()->i32{var e:E=E::V(42);return match e{E::V(n) if change(&mut e)=>n,E::V(n)=>n};}",
        "pending match capture",
    );
    rejects(
        "enum E{V(i32)}fn f(e:&E)->i32{match mut *e{E::V(ref mut n)=>{*n=42;},}return 0;}",
        "exclusive authorization",
    );
    rejects(
        "enum E{V(i32)}fn f()->i32{var e:E=E::V(42);match e{E::V(ref n)=>{*n=0;},}return 0;}",
        "exclusive reference",
    );
}
#[test]
fn tentative_bindings_and_deferred_boundaries_are_enforced() {
    rejects(
        "struct R{x:i32}enum E{V([R;0])}fn f(e:E)->i32{return match move e{E::V(a) if a.len==0=>42,E::V(_)=>0};}",
        "unavailable before guard",
    );
    rejects(
        "enum E{V([i32;1])}fn f(e:&mut E)->i32{return match mut *e{E::V(ref mut a) if a.len==1=>42,E::V(_)=>0};}",
        "unavailable before guard",
    );
    rejects(
        "struct S{x:i32}enum E{V(S)}fn take(s:S)->bool{return true;}fn f(e:E)->i32{return match move e{E::V(s) if take(move s)=>42,E::V(_)=>0};}",
        "unavailable before guard",
    );
    rejects(
        "enum E{V(i32)}fn f()->i32{var e:E=E::V(42);return match mut e{E::V(ref mut n) if *n>0=>*n,E::V(_)=>0};}",
        "unavailable before guard",
    );
    rejects(
        "enum E{V(i32)}fn f()->i32{let a:[E;1]=[E::V(42)];let i:i32=0;return match a[i]{E::V(ref n)=>*n};}",
        "runtime-indexed payload loans",
    );
    rejects(
        "struct S{x:i32}drop S(self){}enum E{V(S)}fn f(e:E)->i32{return match move e{E::V(S{x})=>x};}",
        "custom destruction",
    );
    rejects(
        "enum E{V(i32)}fn f(e:E)->i32{return match move e{E::V(ref n)=>*n};}",
        "consuming patterns cannot borrow",
    );
}
#[test]
fn guard_false_keeps_unrelated_effects_and_starts_next_arm() {
    native(
        "enum E{A(i32),B(i32)}fn tick(n:&mut i32)->bool{*n=*n+1;return false;}fn main()->i32{let e:E=E::A(42);var n:i32=0;let out:i32=match e{E::A(v)|E::A(v)|E::B(v) if tick(&mut n)=>0,E::A(v)|E::B(v)=>v};if n==1{return out;}return 0;}",
    );
}
#[test]
fn advanced_assignment_preserves_enclosing_destination() {
    native(
        "enum E{V(i32)}fn main()->i32{var a:[i32;2]=[0,7];var i:i32=0;let e:E=E::V(42);a[i]=match e{E::V(0..=20)=>1,E::V(n) if n==42=>n,E::V(_)=>2};return a[0];}",
    );
}
#[test]
fn required_pattern_dependencies_include_guards_and_unselected_arms() {
    rejects(
        "const A:i32=match 0{0=>42,_=>B};const B:i32=A;",
        "dependency cycle",
    );
    rejects(
        "const A:i32=match 0{0 if B==0=>42,_=>0};const B:i32=A;",
        "dependency cycle",
    );
    accepts(
        "enum E{V(i32)}const V:i32=match E::V(42){E::V(n) if false=>1/0,E::V(n)=>n};const_assert(V==42);fn main()->i32{return V;}",
    );
}

fn cli(text: &str, command: &str) -> std::process::Output {
    let dir = cernic::backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let file = dir.path().join("boundary.cernic");
    std::fs::write(&file, text).unwrap();
    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_cernic"));
    cmd.arg(command).arg(file).current_dir(dir.path());
    process::bounded(cmd)
}
#[test]
fn cli_runtime_and_required_nesting_preserve_existing_boundaries() {
    let mut runtime = "42".to_owned();
    for _ in 0..62 {
        runtime = format!("match b{{true=>{runtime},false=>0}}");
    }
    let source = format!("fn main()->i32{{let b:bool=true;return {runtime};}}");
    let out = cli(&source, "check");
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(cli(&source, "run").status.code(), Some(42));
    let too_deep =
        format!("fn main()->i32{{let b:bool=true;return match b{{true=>{runtime},false=>0}};}}");
    let out = cli(&too_deep, "check");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("combined parser nesting"));
    let mut required = "42".to_owned();
    for _ in 0..63 {
        required = format!("match true{{true=>{required},false=>0}}");
    }
    let source = format!("const N:i32={required};fn main()->i32{{return N;}}");
    assert_eq!(cli(&source, "check").status.code(), Some(0));
    assert_eq!(cli(&source, "run").status.code(), Some(42));
}
#[test]
fn projection_identity_storage_preserves_recursive_frame_size() {
    assert_eq!(std::mem::size_of::<cernic::aggregate::ProjectionStep>(), 16);
}
#[test]
fn payload_reference_forwarding_static_and_zero_size_paths() {
    native(
        "enum E{V(unit,[i32;2])}static S:E=E::V((),[20,22]);fn identity(p:&i32)->&i32 from p{return p;}fn read(p:&i32)->i32{let q:&i32=identity(p);return *q;}fn main()->i32{let s:&E=&S;return match *s{E::V(ref unit,ref values)=>read(&values[0])+read(&values[1])};}",
    );
}
#[test]
fn payload_parent_capabilities_and_outer_aliases_remain_live() {
    rejects(
        "enum E{V(i32)}fn f()->i32{var e:E=E::V(42);let p:&mut E=&mut e;match mut *p{E::V(ref mut n)=>{drop p;return *n;},}return 0;}",
        "descendant",
    );
    rejects(
        "enum E{V(i32)}fn f()->i32{var e:E=E::V(42);match mut e{E::V(ref mut n)=>{drop e;return *n;},}return 0;}",
        "conflicting access",
    );
}

#[test]
fn pending_reference_capture_protects_owner_and_descriptor_ancestry() {
    let header = "enum E{V(i32)}fn consume(e:E)->bool{return true;}";
    for guard in ["true", "false"] {
        for reference in ["let p:&E=&e;", "let q:&E=&e;let p:&E=&*q;"] {
            let source = format!(
                "{header}fn main()->i32{{let e:E=E::V(42);{reference}return match *p{{E::V(n) if consume(move e)&&{guard}=>n,E::V(_)=>0}};}}"
            );
            rejects(&source, "cannot invalidate pending match capture");
        }
    }
    rejects(
        "enum E{V(i32)}fn consume(e:E)->bool{return false;}fn main()->i32{let e:E=E::V(42);let p:&E=&e;return match *p{E::V(n) if consume(move e)=>n,E::V(n)=>n};}",
        "cannot invalidate pending match capture",
    );
    rejects(
        "enum E{V(i32)}fn end(p:&E)->bool{return true;}fn main()->i32{let e:E=E::V(42);let q:&E=&e;let p:&E=&*q;return match *p{E::V(n) if end(move q)=>n,E::V(_)=>0};}",
        "cannot invalidate pending match capture",
    );
    for source in [
        "enum E{V(i32)}fn share(p:&mut E)->&E from p{return &*p;}fn take(p:&mut E)->bool{return true;}fn main()->i32{var e:E=E::V(42);let p:&mut E=&mut e;let q:&E=share(&mut *p);return match *q{E::V(n) if take(move p)=>n,E::V(_)=>0};}",
        "enum E{V(i32)}fn consume(e:E)->bool{return true;}fn f(flag:bool)->i32{let a:E=E::V(42);let b:E=E::V(7);var p:&E=&a;if flag{p=&b;}return match *p{E::V(n) if consume(move a)=>n,E::V(_)=>0};}fn main()->i32{return f(false);}",
        "enum E{V(i32)}struct S{e:E}fn consume(s:S)->bool{return true;}fn main()->i32{let s:S=S{e:E::V(42)};let p:&E=&s.e;return match *p{E::V(n) if consume(move s)=>n,E::V(_)=>0};}",
        "enum E{V(i32)}fn consume(a:[E;2])->bool{return true;}fn main()->i32{let a:[E;2]=[E::V(42),E::V(7)];let p:&[E;2]=&a;let i:i32=0;return match p[i]{E::V(n) if consume(move a)=>n,E::V(_)=>0};}",
        "enum E{V(i32)}fn consume(e:E)->bool{return true;}fn main()->i32{let e:E=E::V(42);let p:&E=&e;return match *p{E::V(0)=>0,E::V(n) if consume(move e)=>n,E::V(_)=>0};}",
        "enum E{V(i32)}fn consume(e:E)->bool{return true;}fn main()->i32{let e:E=E::V(42);let p:&E=&e;return match *p{E::V(n) if true||consume(move e)=>n,E::V(_)=>0};}",
    ] {
        rejects(source, "cannot invalidate pending match capture");
    }
}

#[test]
fn pending_reference_capture_allows_unrelated_guard_effects() {
    native(
        "enum E{V(i32)}fn tick(x:&mut i32)->bool{*x=*x+1;return false;}fn main()->i32{let e:E=E::V(41);let p:&E=&e;var x:i32=0;let y:i32=match *p{E::V(n) if tick(&mut x)=>0,E::V(n) if tick(&mut x)=>0,E::V(n)=>n};return y+x-1;}",
    );
    native(
        "enum E{V(i32)}fn main()->i32{let e:E=E::V(42);let q:&E=&e;let p:&E=&*q;return match *p{E::V(n) if n==42=>n,_=>0};}",
    );
    native(
        "enum E{V(i32)}fn consume(e:E)->bool{return false;}fn main()->i32{let e:E=E::V(42);let other:E=E::V(7);let p:&E=&e;return match *p{E::V(n) if consume(move other)=>0,E::V(n)=>n};}",
    );
    native(
        "enum E{V(i32)}fn main()->i32{var e:E=E::V(42);let p:&E=&e;let result:i32=match *p{E::V(n) if false=>0,E::V(n)=>n};e=E::V(7);return result;}",
    );
    native(
        "enum E{V(i32)}fn idx(c:&mut i32)->i32{*c=*c+1;return 0;}fn tick(i:&mut i32)->bool{*i=1;return false;}fn main()->i32{let a:[E;2]=[E::V(42),E::V(7)];let p:&[E;2]=&a;var i:i32=0;var c:i32=0;let x:i32=match p[idx(&mut c)]{E::V(n) if tick(&mut i)=>0,E::V(n)=>n};if c==1&&i==1{return x;}return 0;}",
    );
    native(
        "enum E{V(i32)}fn main()->i32{let e:E=E::V(42);let p:&E=&e;return match *p{E::V(n) if match true{true=>n>0,false=>false}=>n,_=>0};}",
    );
    native(
        "enum E{V(i32)}fn main()->i32{var x:i32=0;let e:E=E::V(42);let p:&E=&e;x=match *p{E::V(n) if false=>0,E::V(n)=>n};return x;}",
    );
}

#[test]
fn finite_enum_product_oracle_matches_required_and_native_selection() {
    // Independent truth table: the first arm selects true/false, the second
    // selects any remaining true flag, and the last selects both false.
    let mut source = "enum E{Empty,Data{flag:bool,pair:[bool;2],u:unit}}fn score(e:&E)->i32{return match *e{E::Empty=>7,E::Data{flag:_,pair:[true,false],u:()}=>11,E::Data{flag:true,pair:[_,_],u:()}=>13,E::Data{flag:_,pair:[true,true],u:()}=>17,E::Data{flag:_,pair:[false,true],u:()}=>19,E::Data{flag:false,pair:[false,false],u:()}=>23};}".to_owned();
    let mut checks = String::new();
    for mask in 0..8 {
        let flag = mask & 1 != 0;
        let a = mask & 2 != 0;
        let b = mask & 4 != 0;
        let expected = if a && !b {
            11
        } else if flag {
            13
        } else if a {
            17
        } else if b {
            19
        } else {
            23
        };
        let value = format!("E::Data{{flag:{flag},pair:[{a},{b}],u:()}}");
        source.push_str(&format!("const C{mask}:i32=match {value}{{E::Empty=>7,E::Data{{flag:_,pair:[true,false],u:()}}=>11,E::Data{{flag:true,pair:[_,_],u:()}}=>13,E::Data{{flag:_,pair:[true,true],u:()}}=>17,E::Data{{flag:_,pair:[false,true],u:()}}=>19,E::Data{{flag:false,pair:[false,false],u:()}}=>23}};const_assert(C{mask}=={expected});"));
        checks.push_str(&format!(
            "let e{mask}:E={value};if score(&e{mask})!={expected}{{return 0;}}"
        ));
    }
    source.push_str(&format!(
        "fn main()->i32{{{checks}let empty:E=E::Empty;if score(&empty)==7{{return 42;}}return 0;}}"
    ));
    native(&source);
}

#[test]
fn borrowed_alternatives_keep_selected_paths_and_mutation_independent() {
    native(
        "enum E{A{i:i32,j:i32},B{i:i32,j:i32}}fn set(e:&mut E)->unit{match mut *e{E::A{i:ref mut n,j:_}|E::B{i:_,j:ref mut n}=>{*n=42;},}return;}fn main()->i32{var a:E=E::A{i:0,j:7};var b:E=E::B{i:7,j:0};set(&mut a);set(&mut b);let x:i32=match a{E::A{i:ref n,j:7}|E::B{i:7,j:ref n}=>*n,_=>0};return match b{E::A{i:ref n,j:7}|E::B{i:7,j:ref n} if x==42=>*n,_=>0};}",
    );
}

#[test]
fn product_alternative_expansion_rejects_before_unbounded_work() {
    let accepted = "fn main()->i32{let a:[bool;3]=[true,false,true];return match a{[true|false,true|false,true|false]=>42};}";
    native(accepted);
    let pattern = vec!["true|false"; 18].join(",");
    let source =
        format!("fn main()->i32{{let a:[bool;18]=[true;18];return match a{{[{pattern}]=>42}};}}");
    let out = cli(&source, "check");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("pattern analysis resource limit"),
        "{out:?}"
    );
}

#[test]
fn malformed_pattern_forms_reject_for_specific_reasons() {
    for (source, reason) in [
        (
            "fn f(n:u8)->i32{return match n{256=>1,_=>0};}",
            "representable",
        ),
        (
            "fn f(n:i8)->i32{return match n{5..=1=>1,_=>0};}",
            "reversed",
        ),
        (
            "enum E{A(i32),B(bool)}fn f(e:E)->i32{return match e{E::A(n)|E::B(n)=>0};}",
            "identical binding",
        ),
        (
            "enum E{A(i32),B(i32)}fn f(e:E)->i32{return match e{E::A(ref n)|E::B(n)=>0};}",
            "identical binding",
        ),
        ("fn f(a:[i32;2])->i32{return match a{[x]=>x};}", "length"),
    ] {
        rejects(source, reason);
    }
}

#[test]
fn static_nested_payload_addresses_preserve_alignment_and_full_width_values() {
    native(
        "enum Inner{Small(u8),Wide(u64,i64,unit)}struct S{head:u8,items:[Inner;2],tail:u16}enum Outer{Empty,Data(S)}static DATA:Outer=Outer::Data(S{head:7,items:[Inner::Small(9),Inner::Wide(18446744073709551615,-9223372036854775808,())],tail:513});fn read(x:&Inner)->i32{return match *x{Inner::Small(9)=>20,Inner::Small(_)=>0,Inner::Wide(ref u,ref s,ref z) if *u==18446744073709551615&&*s== -9223372036854775808=>22,Inner::Wide(_,_,_)=>0};}fn main()->i32{let data:&Outer=&DATA;return match *data{Outer::Data(ref s) if s.head==7&&s.tail==513=>read(&s.items[0])+read(&s.items[1]),_=>0};}",
    );
}
