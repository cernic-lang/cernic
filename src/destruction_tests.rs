//! Native-only instrumentation: replace the body of an ordinary `record`
//! test helper, never a destructor or a cleanup site. Production has no Trace IR.
use crate::{backend, ir::*, semantic::Type, source::Source};
use std::process::{Command, Output};
#[path = "../tests/support/process.rs"]
mod process;

const RESOURCE: &str =
    "struct R { id: i32 } drop R(self) { record(self.id); } fn record(id: i32) -> unit { return; }";

#[test]
fn payload_scrutinee_and_index_execute_once_before_bindings_and_cleanup() {
    trace(
        "enum E{A,B(R,i32)}fn index(n:&mut i32)->i32{*n=*n+1;record(10);return 0;}fn make()->E{record(20);return E::B(R{id:8},42);}fn main()->unit{let a:[E;1]=[E::B(R{id:7},42)];var i:i32=0;match a[index(&mut i)]{E::A=>{record(99);},E::B(_,n)=>{record(n);},}record(i);match make(){E::A=>{record(98);},E::B(r,n)=>{record(n);},}return;}",
        &[10, 42, 1, 20, 42, 8, 7],
    );
}

#[test]
fn payload_enum_active_cleanup_consuming_transfer_and_named_binding_order() {
    trace(
        "enum E{Empty,Pair{first:R,second:R},One(R)}fn take(e:E)->R{return match move e{E::Empty=>R{id:0},E::Pair{second:b,first:a}=>move a,E::One(r)=>move r};}fn main()->unit{var e:E=E::Pair{second:R{id:2},first:R{id:1}};e=E::One(R{id:3});drop e;let r:R=take(E::Pair{second:R{id:5},first:R{id:4}});record(42);return;}",
        &[2, 1, 3, 5, 42, 4],
    );
    trace(
        "enum E{Empty,Pair(R,R)}fn f(e:E,b:bool)->unit{match move e{E::Empty=>{return;},E::Pair(a,b)=>{record(42);return;},}}fn main()->unit{f(E::Pair(R{id:1},R{id:2}),true);let a:[E;2]=[E::Pair(R{id:3},R{id:4}),E::Empty];return;}",
        &[42, 2, 1, 4, 3],
    );
}

#[test]
fn payload_match_readonly_ignored_destruction_and_abort_paths() {
    trace(
        "enum E{Empty,Payload(R,i32)}fn main()->unit{let e:E=E::Payload(R{id:7},42);match e{E::Empty=>{},E::Payload(_,n)=>{record(n);},}record(8);return;}",
        &[42, 8, 7],
    );
    let (events, out) = native(&format!(
        "{RESOURCE}enum E{{A,B(R)}}fn main()->unit{{let e:E=E::B(R{{id:7}});match move e{{E::A=>{{}},E::B(r)=>{{record(42);let z:i32=1/0;}},}}return;}}"
    ));
    assert_eq!(events, [42]);
    #[cfg(windows)]
    assert_eq!(out.status.code(), Some(0xE043434Eu32 as i32));
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(out.status.signal(), Some(6));
    }
    assert!(String::from_utf8_lossy(&out.stderr).contains("division by zero"));
}

#[test]
fn payload_nested_zero_size_and_replacement_failure_order() {
    trace(
        "struct Z{u:unit}drop Z(self){record(6);}enum Inner{Empty,Z(Z),R(R)}enum Outer{Empty,Pair{first:Inner,second:Inner}}struct S{e:Outer}drop S(self){record(10);}fn main()->unit{let s:S=S{e:Outer::Pair{second:Inner::R(R{id:2}),first:Inner::Z(Z{u:()})}};let empty:Outer=Outer::Empty;return;}",
        &[10, 2, 6],
    );
    for (body, expected) in [
        (
            "var e:E=E::Pair(make(1),make(2));e=E::Pair(make(3),fail());record(99);return;",
            vec![1, 2, 3, 4],
        ),
        (
            "var e:E=E::Old(B{id:7});e=E::Pair(make(8),make(9));record(99);return;",
            vec![8, 9, 7],
        ),
    ] {
        let (events, out) = native(&format!(
            "{RESOURCE}struct B{{id:i32}}drop B(self){{record(self.id);let bad:i32=1/0;}}enum E{{Pair(R,R),Old(B)}}fn make(n:i32)->R{{record(n);return R{{id:n}};}}fn fail()->R{{record(4);let bad:i32=1/0;return R{{id:5}};}}fn main()->unit{{{body}}}"
        ));
        assert_eq!(events, expected);
        #[cfg(windows)]
        assert_eq!(out.status.code(), Some(0xE043434Eu32 as i32));
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            assert_eq!(out.status.signal(), Some(6));
        }
        assert!(String::from_utf8_lossy(&out.stderr).contains("division by zero"));
    }
}

#[test]
fn shifts_evaluate_operands_once_in_order_and_preserve_abort_cleanup() {
    let helpers = "fn record(x:i32)->unit{return;}fn value(t:i32,v:i32)->i32{record(t);return v;}struct R{a:i8,b:u16}drop R(self){let i:u8=0;let a:[i8;1]=[self.a];record(i32.checked(a[i]>>1));record(i32.checked(self.b>>8));}";
    let (events, out) = native(&format!(
        "{helpers}fn main()->unit{{let r:R=R{{a:-3,b:0xFF00}};let a:i32=value(1,21)<<value(2,1);let b:i32=value(3,-3)>>value(4,1);let c:i32=value(5,42)<<value(6,0);if false&&(value(99,1)<<value(98,32))==0{{record(97);}}record(a);record(b);record(c);return;}}"
    ));
    assert!(out.status.success(), "{out:?}");
    assert_eq!(events, [1, 2, 3, 4, 5, 6, 42, -2, 42, -2, 255]);
    for (expr, want, reason) in [
        (
            "(value(1,1)/value(2,0))<<value(3,1)",
            vec![1, 2],
            "division by zero",
        ),
        (
            "value(4,1)>>(value(5,1)/value(6,0))",
            vec![4, 5, 6],
            "division by zero",
        ),
        (
            "value(7,1)<<value(8,32)",
            vec![7, 8],
            "shift count out of range",
        ),
    ] {
        let (events, out) = native(&format!(
            "{helpers}fn main()->unit{{let r:R=R{{a:-3,b:0xFF00}};let x:i32={expr};record(99);return;}}"
        ));
        #[cfg(windows)]
        assert_eq!(out.status.code(), Some(0xE043434Eu32 as i32), "{out:?}");
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            assert_eq!(out.status.signal(), Some(6), "{out:?}");
        }
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(reason),
            "{out:?}"
        );
        assert_eq!(events, want);
    }
}

#[test]
fn integer_conversion_evaluation_order_failures_and_narrow_destructor_payloads() {
    let helpers = "struct R{a:u8,b:i16,c:u16,d:i8}drop R(self){record(i32.checked(self.a));record(i32.checked(self.b));record(i32.checked(self.c));record(i32.checked(self.d));}fn record(x:i32)->unit{return;}fn value(tag:i32,n:i32)->i32{record(tag);return n;}";
    let text = format!(
        "{helpers}fn main()->unit{{let a:u8=u8.checked(value(1,42));let b:u8=u8.wrapping(value(2,298));let c:u8=u8.saturating(value(3,300));let d:u8=u8.checked(i16.checked(value(4,42)));if false&&u8.checked(value(99,300))==0{{record(98);}}let r:R=R{{a:a,b:-32768,c:65535,d:-128}};record(i32.checked(b));record(i32.checked(c));record(i32.checked(d));return;}}"
    );
    let (events, out) = native(&text);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(events, [1, 2, 3, 4, 42, 255, 42, 42, -32768, 65535, -128]);
    for (expr, reason, want) in [
        (
            "u8.checked(value(5,300))",
            "checked integer conversion",
            vec![5],
        ),
        (
            "u8.wrapping(value(6,2147483647)+value(7,1))",
            "addition overflow",
            vec![6, 7],
        ),
        (
            "u8.saturating(value(8,1)/value(9,0))",
            "division by zero",
            vec![8, 9],
        ),
    ] {
        let (events, out) = native(&format!(
            "{helpers}fn main()->unit{{let r:R=R{{a:11,b:12,c:13,d:14}};let x:u8={expr};record(99);return;}}"
        ));
        assert!(!out.status.success());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(reason),
            "{out:?}"
        );
        assert_eq!(
            events, want,
            "failure aborts without later evaluation or cleanup"
        );
    }
}

#[test]
fn borrowed_mutation_cleanup_observes_current_payload() {
    trace(
        "fn update(r: &mut R) -> unit { r.id = r.id + 10; return; } fn take(r: R) -> R { return move r; } fn f(flag: bool) -> unit { var r: R = R { id: 1 }; update(&mut r); if flag { drop r; } r = R { id: 2 }; update(&mut r); let q: R = take(move r); return; } fn main() -> unit { f(true); f(false); return; }",
        &[11, 12, 11, 12],
    );
}

#[test]
fn native_source_fixtures() {
    for (source, expected) in [
        (
            include_str!("../tests/fixtures/destruction/transfers.cernic"),
            &[2, 4, 3, 1][..],
        ),
        (
            include_str!("../tests/fixtures/destruction/conditional.cernic"),
            &[1, 2, 2][..],
        ),
    ] {
        let (events, output) = native(source);
        assert!(output.status.success());
        assert_eq!(events, expected);
    }
}

#[test]
fn all_unit_owners_and_nominal_destructors() {
    let (events, output) = native(
        "struct Empty { u: unit } drop Empty(self) { record(5); } struct Other { u: unit } drop Other(self) { record(6); } fn unit() -> unit { return; } fn record(id: i32) -> unit { return; } fn make() -> Empty { return Empty { u: unit() }; } fn f(flag: bool) -> unit { var r: Empty; if flag { r = make(); } r = make(); let other: Other = Other { u: unit() }; return; } fn main() -> unit { f(true); f(false); return; }",
    );
    assert!(output.status.success());
    assert_eq!(events, [5, 6, 5, 6, 5]);
}

fn native(text: &str) -> (Vec<i32>, Output) {
    let dir = backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("destruction.cernic");
    std::fs::write(&path, text).unwrap();
    let source = Source::load(&path).unwrap();
    let checked = crate::check(&source).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    let mut raw = crate::lowering::lower(&checked).unwrap().program().clone();
    let record = raw
        .functions
        .iter_mut()
        .find(|f| f.name == "record")
        .unwrap();
    let span = record.span;
    record.blocks = vec![BasicBlock {
        instructions: vec![
            Instruction {
                result: Some(Value {
                    id: ValueId(0),
                    ty: Type::I32,
                }),
                kind: InstructionKind::Parameter(0),
                scope: 0,
                span,
            },
            Instruction {
                result: None,
                kind: InstructionKind::Trace(ValueId(0)),
                scope: 0,
                span,
            },
        ],
        terminator: Some(Terminator {
            kind: TerminatorKind::Return(None),
            scope: 0,
            span,
        }),
    }];
    let ir = ValidatedProgram::new(raw).unwrap();
    let executable = dir
        .path()
        .join(if cfg!(windows) { "test.exe" } else { "test" });
    backend::build(&ir, &source, &path, &executable, false).unwrap();
    let output = process::bounded(Command::new(executable));
    assert_eq!(output.stdout.len() % 8, 0, "incomplete native event");
    let trace = output
        .stdout
        .as_chunks::<8>()
        .0
        .iter()
        .map(|v| u32::from_str_radix(std::str::from_utf8(v).unwrap(), 16).unwrap() as i32)
        .collect();
    (trace, output)
}
fn trace(body: &str, expected: &[i32]) {
    let (events, output) = native(&format!("{RESOURCE} {body}"));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(events, expected);
}
fn reject(text: &str, message: &str) {
    let source = Source {
        name: "invalid.cernic".into(),
        text: text.into(),
    };
    let error = crate::check(&source).unwrap_err();
    assert!(error.message.contains(message), "{error:?}");
}

#[test]
fn slice_a_explicit_native_destruction() {
    trace(
        "fn main() -> unit { let a: R = R { id: 1 }; let b: R = R { id: 2 }; drop (a); drop b; return; }",
        &[1, 2],
    );
    trace(
        "fn main() -> unit { var a: R = R { id: 3 }; drop a; a = R { id: 4 }; drop a; return; }",
        &[3, 4],
    );
    let (events, output) = native(
        "drop Empty(self) { record(7); return; } struct Empty { u: unit } fn unit() -> unit { return; } fn record(id: i32) -> unit { return; } fn main() -> unit { let x: Empty = Empty { u: unit() }; drop x; return; }",
    );
    assert!(output.status.success());
    assert_eq!(events, [7]);
}
#[test]
fn slice_a_declarations_and_receiver_rejections() {
    for (text, message) in [
        ("drop Missing(self) {}", "unknown"),
        ("drop i32(self) {}", "nominal struct"),
        (
            "struct R { id: i32 } drop R(self) {} drop R(self) {}",
            "duplicate destructor",
        ),
        (
            "struct R { id: i32 } drop R(self) { let x: R = move self; }",
            "receiver",
        ),
        (
            "struct R { id: i32 } drop R(self) { self = R { id: 1 }; }",
            "receiver",
        ),
        (
            "struct R { id: i32 } drop R(self) { drop self; }",
            "receiver",
        ),
        (
            "struct R { id: i32 } drop R(self) { consume(move self); } fn consume(x: R) -> unit { return; }",
            "receiver",
        ),
        (
            "fn f() -> unit { let x: i32; drop x; return; }",
            "uninitialized",
        ),
        (
            "fn f() -> unit { let x: i32 = 1; let y: i32 = move x; drop x; return; }",
            "moved",
        ),
        (
            "fn f() -> unit { let x: i32 = 1; drop x; drop x; return; }",
            "moved",
        ),
        (
            "fn f() -> unit { let x: i32 = 1; drop x; x = 2; return; }",
            "immutable",
        ),
    ] {
        reject(text, message);
    }
    assert!(crate::parser::parse("drop R(self: R) {}").is_err());
}

#[test]
fn slice_b_scope_order_and_transfer() {
    trace(
        "fn main() -> unit { let a: R = R { id: 1 }; let b: R = R { id: 2 }; let c: R = R { id: 3 }; return; }",
        &[3, 2, 1],
    );
    trace(
        "fn main() -> unit { let a: R = R { id: 1 }; let b: R = R { id: 2 }; { let a: R = R { id: 3 }; let b: R = R { id: 4 }; } return; }",
        &[4, 3, 2, 1],
    );
    trace(
        "fn main() -> unit { let a: R; let b: R; b = R { id: 2 }; a = R { id: 1 }; return; }",
        &[2, 1],
    );
    trace(
        "fn main() -> unit { let a: R = R { id: 42 }; let b: R = move a; return; }",
        &[42],
    );
    trace("fn main() -> unit { let a: R; return; }", &[]);
}

#[test]
fn slice_b_parameters_returns_and_intermediates() {
    trace(
        "fn consume(a: R, n: i32, b: R) -> unit { let c: R = R { id: 3 }; return; } fn main() -> unit { consume(R { id: 1 }, 9, R { id: 2 }); return; }",
        &[3, 2, 1],
    );
    trace(
        "fn create() -> R { let a: R = R { id: 1 }; let b: R = R { id: 2 }; return move a; } fn main() -> unit { let r: R = create(); return; }",
        &[2, 1],
    );
    trace(
        "fn create(id: i32) -> R { return R { id: id }; } fn consume(a: R, b: bool, c: R) -> unit { drop a; return; } fn yes() -> bool { record(7); return true; } fn main() -> unit { consume(create(1), false || yes(), create(2)); create(3); record(4); return; }",
        &[7, 1, 2, 3, 4],
    );
    trace(
        "fn relay(r: R, depth: i32) -> R { if depth == 0 { return move r; } return relay(move r, depth - 1); } fn main() -> unit { let r: R = relay(R { id: 8 }, 3); return; }",
        &[8],
    );
    let (events, output) = native(&format!(
        "{RESOURCE} fn main() -> i32 {{ let r: R = R {{ id: 1 }}; return r.id + 41; }}"
    ));
    assert_eq!(events, [1]);
    assert_eq!(output.status.code(), Some(42));
}

#[test]
fn slice_b_loop_exits_and_destructor_locals() {
    trace(
        "fn main() -> unit { var i: i32 = 0; while i < 3 { let r: R = R { id: i }; i = i + 1; continue; } return; }",
        &[0, 1, 2],
    );
    trace(
        "fn main() -> unit { loop { let outer: R = R { id: 1 }; loop { let inner: R = R { id: 2 }; break; } record(3); break; } return; }",
        &[2, 3, 1],
    );
    trace(
        "fn main() -> unit { let root: R = R { id: 1 }; loop { let a: R = R { id: 2 }; loop { let b: R = R { id: 3 }; return; } } }",
        &[3, 2, 1],
    );
    let (events, output) = native(
        "struct R { id: i32 } drop R(self) { record(self.id); if self.id > 0 { let child: R = R { id: self.id - 1 }; } } fn record(id: i32) -> unit { return; } fn main() -> unit { let r: R = R { id: 3 }; return; }",
    );
    assert!(output.status.success());
    assert_eq!(events, [3, 2, 1, 0]);
}

#[test]
fn slice_b_malformed_cleanup_and_receiver_ir() {
    let source = Source {
        name: "ir.cernic".into(),
        text: format!(
            "{RESOURCE} fn main() -> unit {{ let a: R = R {{ id: 1 }}; let b: R = R {{ id: 2 }}; return; }}"
        ),
    };
    let raw = crate::lowering::lower(&crate::check(&source).unwrap())
        .unwrap()
        .program()
        .clone();
    let main = raw.functions.iter().position(|f| f.name == "main").unwrap();
    let cleanup = raw.functions[main].blocks[0]
        .instructions
        .iter()
        .position(|i| matches!(i.kind, InstructionKind::Cleanup(_)))
        .unwrap();
    let invalid = |p: Program, expected: &str| {
        let e = ValidatedProgram::new(p).unwrap_err();
        assert!(e.0.contains(expected), "{e}");
    };
    let mut p = raw.clone();
    p.functions[main].blocks[0].instructions.remove(cleanup);
    invalid(p, "order");
    let mut p = raw.clone();
    p.functions[main].blocks[0]
        .instructions
        .retain(|i| !matches!(i.kind, InstructionKind::Cleanup(_)));
    invalid(p, "outstanding destruction");
    let mut p = raw.clone();
    p.functions[main].blocks[0]
        .instructions
        .swap(cleanup, cleanup + 1);
    invalid(p, "order");
    let mut p = raw.clone();
    let duplicate = p.functions[main].blocks[0].instructions[cleanup].clone();
    p.functions[main].blocks[0]
        .instructions
        .insert(cleanup, duplicate);
    invalid(p, "moved");
    let mut p = raw.clone();
    let destructor = p.structs[0].destructor.unwrap();
    p.functions[destructor].places[0].kind = PlaceKind::Parameter(0);
    invalid(p, "restricted receiver");
    let mut p = raw;
    p.functions[main].blocks[0]
        .instructions
        .iter_mut()
        .find(|i| matches!(i.kind, InstructionKind::Initialize { .. }))
        .map(|i| {
            if let InstructionKind::Initialize { place, value } = i.kind {
                i.kind = InstructionKind::Store { place, value };
            }
        })
        .unwrap();
    invalid(p, "generic store");
}

#[test]
fn slice_c_conditional_paths() {
    for flag in ["true", "false"] {
        let yes = flag == "true";
        trace(
            &format!(
                "fn f(flag: bool) -> unit {{ let a: R; if flag {{ a = R {{ id: 1 }}; }} return; }} fn main() -> unit {{ f({flag}); return; }}"
            ),
            if yes { &[1] } else { &[] },
        );
        trace(
            &format!(
                "fn f(flag: bool) -> unit {{ let a: R = R {{ id: 1 }}; if flag {{ let b: R = move a; record(2); }} record(3); return; }} fn main() -> unit {{ f({flag}); return; }}"
            ),
            if yes { &[2, 1, 3] } else { &[3, 1] },
        );
        trace(
            &format!(
                "fn f(flag: bool) -> unit {{ let a: R = R {{ id: 1 }}; if flag {{ drop a; }} record(2); return; }} fn main() -> unit {{ f({flag}); return; }}"
            ),
            if yes { &[1, 2] } else { &[2, 1] },
        );
        trace(
            &format!(
                "fn f(flag: bool) -> unit {{ var a: R; if flag {{ a = R {{ id: 1 }}; }} a = R {{ id: 2 }}; return; }} fn main() -> unit {{ f({flag}); return; }}"
            ),
            if yes { &[1, 2] } else { &[2] },
        );
    }
}

#[test]
fn slice_c_replacement_order_and_reinitialization() {
    trace(
        "fn make(id: i32, yes: bool) -> R { record(10); return R { id: id }; } fn main() -> unit { var a: R = R { id: 1 }; a = make(a.id + 1, false || true); record(a.id + 20); return; }",
        &[10, 1, 22, 2],
    );
    trace(
        "fn main() -> unit { var a: R = R { id: 1 }; let b: R = move a; a = R { id: 2 }; drop a; a = R { id: 3 }; return; }",
        &[2, 1, 3],
    );
    trace(
        "fn main() -> unit { var a: R = R { id: 1 }; let b: R = R { id: 2 }; a = R { id: 3 }; return; }",
        &[1, 2, 3],
    );
}

#[test]
fn slice_c_cyclic_conditional_obligations() {
    for limit in [0, 1, 4] {
        trace(
            &format!(
                "fn f(n: i32) -> unit {{ var i: i32 = 0; while i < n {{ let r: R; if i % 2 == 0 {{ r = R {{ id: i }}; }} i = i + 1; continue; }} return; }} fn main() -> unit {{ f({limit}); return; }}"
            ),
            match limit {
                0 => &[],
                1 => &[0],
                _ => &[0, 2],
            },
        );
        trace(
            &format!(
                "fn f(n: i32) -> unit {{ var r: R; var i: i32 = 0; while i < n {{ r = R {{ id: i }}; i = i + 1; }} return; }} fn main() -> unit {{ f({limit}); return; }}"
            ),
            match limit {
                0 => &[],
                1 => &[0],
                _ => &[0, 1, 2, 3],
            },
        );
    }
    trace(
        "fn f(flag: bool) -> unit { var r: R; loop { if flag { r = R { id: 1 }; break; } break; } return; } fn main() -> unit { f(true); f(false); return; }",
        &[1],
    );
    trace(
        "fn main() -> unit { var outer: i32 = 0; while outer < 2 { let r: R; if outer == 0 { r = R { id: 1 }; } var inner: i32 = 0; while inner < 2 { let x: R; if inner == 1 { x = R { id: 2 }; } inner = inner + 1; } outer = outer + 1; } return; }",
        &[2, 1, 2],
    );
    trace(
        "fn f(flag: bool) -> unit { let r: R; loop { if flag { r = R { id: 8 }; return; } return; } } fn main() -> unit { f(true); f(false); return; }",
        &[8],
    );
}

#[test]
fn panic_aborts_without_cleanup_unwinding() {
    for (text, expected) in [
        (format!("{RESOURCE} fn main() -> unit {{ let r: R = R {{ id: 1 }}; let n: i32 = 1 / 0; return; }}"), vec![]),
        (format!("{RESOURCE} fn main() -> unit {{ var r: R = R {{ id: 1 }}; r = R {{ id: 2 / 0 }}; return; }}"), vec![]),
        ("struct R { id: i32 } drop R(self) { record(self.id); let n: i32 = 1 / 0; } fn record(id: i32) -> unit { return; } fn main() -> unit { let other: R = R { id: 9 }; var r: R = R { id: 1 }; r = R { id: 2 }; record(3); return; }".into(), vec![1]),
        ("struct R { id: i32 } drop R(self) { record(self.id); let n: i32 = 1 / 0; } fn record(id: i32) -> unit { return; } fn main() -> unit { let a: R = R { id: 1 }; let b: R = R { id: 2 }; return; }".into(), vec![2]),
        ("struct R { id: i32 } drop R(self) { let local: R = R { id: 7 }; record(self.id); let n: i32 = 1 / 0; } fn record(id: i32) -> unit { return; } fn main() -> unit { let a: R = R { id: 1 }; return; }".into(), vec![1]),
    ] {
        let (events, output) = native(&text);
        assert_eq!(events, expected);
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("Cernic panic: division by zero"));
    }
}

#[test]
fn borrowed_return_cleanup_and_caller_observe_same_storage() {
    trace(
        "fn f(x: &mut R, flag: bool, owned: R) -> &mut R from x { let outer: R = R { id: 2 }; let conditional: R; if flag { conditional = R { id: 3 }; } { let inner: R = R { id: 4 }; let child: &mut R = &mut *x; return move child; } } fn run(flag: bool) -> unit { var owner: R = R { id: 10 }; let result: &mut R = f(&mut owner, flag, R { id: 1 }); record(result.id); result.id = 42; let moved: R = move owner; return; } fn main() -> unit { run(true); run(false); return; }",
        &[4, 3, 2, 1, 10, 42, 4, 2, 1, 10, 42],
    );
    trace(
        "fn view(x: &R) -> &R from x { let local: R = R { id: 1 }; return x; } fn main() -> unit { let owner: R = R { id: 42 }; let result: &R = view(&owner); record(result.id); drop owner; return; }",
        &[1, 42, 42],
    );
}

#[test]
fn panic_during_borrowed_return_cleanup_prevents_delivery() {
    let (events, output) = native(
        "struct R { id: i32 } drop R(self) { record(self.id); let fail: i32 = 1 / 0; } fn record(id: i32) -> unit { return; } fn f(x: &i32) -> &i32 from x { let local: R = R { id: 7 }; return x; } fn main() -> unit { let owner: i32 = 42; let result: &i32 = f(&owner); record(*result); return; }",
    );
    assert!(!output.status.success());
    assert_eq!(events, [7]);
    assert!(String::from_utf8_lossy(&output.stderr).contains("division"));
}

#[test]
fn field_mutation_and_projected_return_cleanup_preserve_whole_obligations() {
    trace(
        "fn project(x: &mut R, flag: bool, owned: R) -> &mut i32 from x.id { let outer: R = R { id: 2 }; let conditional: R; if flag { conditional = R { id: 3 }; } { let inner: R = R { id: 4 }; return &mut x.id; } } fn run(flag: bool) -> unit { var owner: R = R { id: 0 }; owner.id = 10; let direct: &mut i32 = &mut owner.id; *direct = 11; let result: &mut i32 = project(&mut owner, flag, R { id: 1 }); record(*result); *result = 42; let moved: R = move owner; owner = R { id: 5 }; owner.id = 6; return; } fn main() -> unit { run(true); run(false); return; }",
        &[4, 3, 2, 1, 11, 42, 6, 4, 2, 1, 11, 42, 6],
    );
    let (events, output) = native(
        "struct Pair { x: i32, y: i32 } drop Pair(self) { record(self.x); record(self.y); } fn record(id: i32) -> unit { return; } fn main() -> unit { var p: Pair = Pair { x: 0, y: 0 }; let x: &mut i32 = &mut p.x; let y: &mut i32 = &mut p.y; *x = 20; *y = 22; record(1); p.x = 21; let parent: &mut Pair = &mut p; parent.y = 23; p = Pair { x: 40, y: 2 }; return; }",
    );
    assert!(output.status.success());
    assert_eq!(events, [1, 21, 23, 40, 2]);
}
#[test]
fn panic_during_projected_return_cleanup_prevents_delivery() {
    let (events, output) = native(
        "struct R { id: i32 } drop R(self) { record(self.id); let fail: i32 = 1 / 0; } fn record(id: i32) -> unit { return; } fn f(x: &R) -> &i32 from x.id { let local: R = R { id: 7 }; return &x.id; } fn main() -> unit { let owner: R = R { id: 42 }; let result: &i32 = f(&owner); record(*result); return; }",
    );
    assert!(!output.status.success());
    assert_eq!(events, [7]);
    assert!(String::from_utf8_lossy(&output.stderr).contains("division"));
}

#[test]
fn recursive_cleanup_outer_first_and_reverse_declared_fields() {
    let text = "struct R {id:i32} drop R(self){record(self.id);} struct Pair {left:R,right:R} drop Pair(self){record(self.left.id+self.right.id);} struct Tree {first:Pair,last:Pair} drop Tree(self){record(100);} fn record(id:i32)->unit{return;} fn make(id:i32)->R{record(id+1000);return R{id:id};} fn main()->unit {let tree:Tree=Tree{last:Pair{right:make(40),left:make(30)},first:Pair{right:make(20),left:make(10)}};return;}";
    let (events, output) = native(text);
    assert!(output.status.success());
    assert_eq!(
        events,
        [1040, 1030, 1020, 1010, 100, 70, 40, 30, 30, 20, 10]
    );
    // Neither Container nor Wrapper has a custom destructor.
    let text = "struct R{id:i32} drop R(self){record(self.id);} struct Container{first:R,last:R} struct Wrapper{inner:Container} fn record(id:i32)->unit{return;} fn make()->Wrapper{return Wrapper{inner:Container{first:R{id:1},last:R{id:2}}};} fn pass(w:Wrapper)->Wrapper{return move w;} fn main()->unit{let a:Wrapper=make();let b:Wrapper=pass(move a);record(0);drop b;make();return;}";
    let (events, output) = native(text);
    assert!(output.status.success());
    assert_eq!(events, [0, 2, 1, 2, 1]);
}
#[test]
fn recursive_cleanup_conditionals_mutation_replacement_and_pending_construction() {
    let text = "struct R{id:i32} drop R(self){record(self.id);} struct Box{r:R,flag:bool} fn record(id:i32)->unit{return;} fn make(id:i32)->R{record(id+100);return R{id:id};} fn flag()->bool{record(9);return true;} fn run(yes:bool)->unit{var b:Box;if yes{b=Box{r:make(1),flag:false||flag()};b.r.id=2;let r:&mut i32=&mut b.r.id;*r=3;}b=Box{r:make(4),flag:true};let p:&mut Box=&mut b;p.r.id=5;return;} fn main()->unit{run(true);run(false);return;}";
    let (events, output) = native(text);
    assert!(output.status.success());
    assert_eq!(events, [101, 9, 104, 3, 5, 104, 5]);
    // Conditional cleanup itself must omit absent owners, independently of
    // conditional replacement, and reset occupancy across loop reentry.
    let text = "struct R{id:i32} drop R(self){record(self.id);} struct Pair{left:R,right:R} fn record(id:i32)->unit{return;} fn run(yes:bool)->unit{var p:Pair;if yes{p=Pair{left:R{id:1},right:R{id:2}};}return;} fn main()->unit{run(false);run(true);var i:i32=0;loop{var p:Pair;if i==0{p=Pair{left:R{id:3},right:R{id:4}};i=1;continue;}break;}return;}";
    let (events, output) = native(text);
    assert!(output.status.success());
    assert_eq!(events, [2, 1, 4, 3]);
}
#[test]
fn recursive_cleanup_before_nested_reference_return() {
    let text = "struct R{id:i32} drop R(self){record(self.id);} struct Pair{left:R,right:R} struct Owner{p:Pair} fn record(id:i32)->unit{return;} fn f(o:&mut Owner)->&mut i32 from o.p.left.id {let local:Pair=Pair{left:R{id:1},right:R{id:2}};{let p:&mut Pair=&mut o.p;return &mut p.left.id;}} fn main()->unit{var owner:Owner=Owner{p:Pair{left:R{id:10},right:R{id:20}}};let r:&mut i32=f(&mut owner);record(*r);*r=42;return;}";
    let (events, output) = native(text);
    assert!(output.status.success());
    assert_eq!(events, [2, 1, 10, 20, 42]);
}
#[test]
fn recursive_cleanup_panics_stop_remaining_obligations_and_delivery() {
    for (body, expected) in [
        (
            "let p:Pair=Pair{left:R{id:1},right:R{id:2}};return;",
            vec![100],
        ),
        (
            "var p:Plain=Plain{left:R{id:1},right:R{id:2}};p=Plain{left:R{id:3},right:R{id:4}};record(999);return;",
            vec![2],
        ),
        ("let n:i32=42;let r:&i32=f(&n);record(*r);return;", vec![2]),
        (
            "let p:Plain=Plain{left:R{id:1},right:R{id:1/0}};return;",
            vec![],
        ),
    ] {
        let text = format!(
            "struct R{{id:i32}} drop R(self){{record(self.id);let fail:i32=1/0;}} struct Plain{{left:R,right:R}} struct Pair{{left:R,right:R}} drop Pair(self){{record(100);let fail:i32=1/0;}} fn record(id:i32)->unit{{return;}} fn f(n:&i32)->&i32 from n{{let p:Plain=Plain{{left:R{{id:1}},right:R{{id:2}}}};return n;}} fn main()->unit{{{body}}}"
        );
        let (events, output) = native(&text);
        assert!(!output.status.success());
        assert_eq!(events, expected);
        assert!(String::from_utf8_lossy(&output.stderr).contains("division"));
    }
}
#[test]
fn recursive_zero_payload_destruction_keeps_distinct_obligations() {
    let text = "struct Empty{u:unit} drop Empty(self){record(7);} struct Pair{left:Empty,right:Empty} drop Pair(self){record(8);} struct Outer{p:Pair} fn record(id:i32)->unit{return;} fn unit()->unit{return;} fn make()->Outer{return Outer{p:Pair{left:Empty{u:unit()},right:Empty{u:unit()}}};} fn main()->unit{var o:Outer=make();let left:&mut Empty=&mut o.p.left;let right:&mut Empty=&mut o.p.right;left.u=unit();right.u=unit();record(1);let moved:Outer=move o;return;}";
    let (events, output) = native(text);
    assert!(output.status.success());
    assert_eq!(events, [1, 8, 7, 7]);
}
#[test]
fn array_cleanup_follows_source_construction_and_recursive_reverse_indices() {
    let text = "struct R{id:i32} drop R(self){record(self.id);} struct C{id:i32,items:[R;2]} drop C(self){record(self.id*100);} struct O{first:R,cells:[C;2]} drop O(self){record(900);} fn record(n:i32)->unit{return;} fn make(n:i32)->R{record(n+1000);return R{id:n};} fn main()->unit{let o:O=O{cells:[C{id:1,items:[make(1),make(2)]},C{id:2,items:[make(3),make(4)]}],first:make(8)};return;}";
    let (events, output) = native(text);
    assert!(output.status.success());
    assert_eq!(
        events,
        [1001, 1002, 1003, 1004, 1008, 900, 200, 4, 3, 100, 2, 1, 8]
    );
    let text = "struct R{id:i32} drop R(self){record(self.id);} struct O{items:[R;2]} fn record(n:i32)->unit{return;} fn make()->[R;2]{return [R{id:1},R{id:2}];} fn transfer(a:[R;2])->[R;2]{return move a;} fn main()->unit{let a:[R;2]=make();let o:O=O{items:transfer(move a)};record(0);drop o;make();return;}";
    let (events, output) = native(text);
    assert!(output.status.success());
    assert_eq!(events, [0, 2, 1, 2, 1]);
}
#[test]
fn array_cleanup_conditional_replacement_mutation_and_pending_initializers() {
    let text = "struct R{id:i32,flag:bool} drop R(self){record(self.id);} fn record(n:i32)->unit{return;} fn flag()->bool{record(9);return true;} fn make(n:i32)->R{record(n+100);return R{id:n,flag:true};} fn run(yes:bool)->unit{var a:[R;2];if yes{a=[make(1),R{id:2,flag:false||flag()}];a[0].id=3;let r:&mut i32=&mut a[1].id;*r=4;}a=[make(5),make(6)];let p:&mut [R;2]=&mut a;p[0].id=7;return;} fn optional(yes:bool)->unit{var a:[R;1];if yes{a=[R{id:8,flag:true}];}return;} fn main()->unit{run(true);run(false);optional(false);optional(true);return;}";
    let (events, output) = native(text);
    assert!(output.status.success());
    assert_eq!(events, [101, 9, 105, 106, 4, 3, 6, 7, 105, 106, 6, 7, 8]);
    let text = "struct R{id:i32} drop R(self){record(self.id);} fn record(n:i32)->unit{return;} fn main()->unit{var i:i32=0;loop{var a:[R;1];if i==0{a=[R{id:1}];i=1;continue;}break;}return;}";
    let (events, output) = native(text);
    assert!(output.status.success());
    assert_eq!(events, [1]);
}
#[test]
fn array_cleanup_precedes_borrowed_delivery_and_empty_arrays_have_no_elements() {
    let text = "struct E{u:unit} drop E(self){record(7);} struct O{empty:[E;0],items:[E;3]} fn record(n:i32)->unit{return;} fn unit()->unit{return;} fn empty(a:[E;0])->[E;0]{return move a;} fn f(a:&mut [i32;2])->&mut i32 from a[1]{let local:O=O{empty:empty([]),items:[E{u:unit()},E{u:unit()},E{u:unit()}]};{let p:&mut [i32;2]=&mut *a;return &mut p[1];}} fn main()->unit{var a:[i32;2]=[0,42];let r:&mut i32=f(&mut a);record(*r);let empty:[E;0]=empty([]);drop empty;return;}";
    let (events, output) = native(text);
    assert!(output.status.success());
    assert_eq!(events, [7, 7, 7, 42]);
}
#[test]
fn array_panics_stop_recursive_cleanup_replacement_and_return_delivery() {
    for (body, expected) in [
        (
            "var a:[R;3]=[R{id:1},R{id:2},R{id:3}];a=[R{id:4},R{id:5},R{id:6}];record(999);return;",
            vec![3, 2],
        ),
        ("let a:O=O{items:[R{id:1},R{id:3}]};return;", vec![100]),
        (
            "let a:[i32;1]=[42];let r:&i32=f(&a);record(*r);return;",
            vec![3, 2],
        ),
        ("let a:[R;2]=[R{id:1},R{id:1/0}];return;", vec![]),
    ] {
        let text = format!(
            "struct R{{id:i32}} drop R(self){{record(self.id);if self.id==2{{let fail:i32=1/0;}}}} struct O{{items:[R;2]}} drop O(self){{record(100);let fail:i32=1/0;}} fn record(n:i32)->unit{{return;}} fn f(a:&[i32;1])->&i32 from a[0]{{let local:[R;3]=[R{{id:1}},R{{id:2}},R{{id:3}}];return &a[0];}} fn main()->unit{{{body}}}"
        );
        let (events, output) = native(&text);
        assert!(!output.status.success());
        assert_eq!(events, expected);
        assert!(String::from_utf8_lossy(&output.stderr).contains("division"));
    }
}

#[test]
fn copied_subobjects_preserve_owner_cleanup_and_return_snapshots() {
    let (events, output) = native(
        "copy struct P{x:i32,y:i32} struct R{p:P,a:[i32;2]} drop R(self){record(self.p.x);record(self.a[0]);} fn record(n:i32)->unit{return;} fn f()->[i32;2]{let r:R=R{p:P{x:1,y:2},a:[20,22]};let p:P=r.p;record(p.y);return r.a;} fn main()->unit{let a:[i32;2]=f();record(a[0]+a[1]);let b:[i32;2]=a;drop a;record(b[0]+b[1]);return;}",
    );
    assert!(output.status.success());
    assert_eq!(events, [2, 1, 20, 42, 42]);
}
#[test]
fn zero_component_copies_and_noncopy_array_cleanup_remain_distinct() {
    let (events, output) = native(
        "copy struct U{z:[i32;0]} struct R{x:i32} drop R(self){record(self.x);} fn record(n:i32)->unit{return;} fn f()->U{let r:[R;2]=[R{x:1},R{x:2}];let u:U=U{z:[]};let a:[U;2]=[u,u];let b:[U;2]=a;drop a;return b[0];} fn main()->unit{let u:U=f();let v:U=move u;drop v;record(42);return;}",
    );
    assert!(output.status.success());
    assert_eq!(events, [2, 1, 42]);
}

#[test]
fn evaluated_constants_preserve_recursive_cleanup_and_copy_snapshots() {
    let (events, output) = native(
        "struct R{id:i32,a:[i32;1+1]} drop R(self){record(self.id);} struct O{items:[R;4/2]} drop O(self){record(100);} fn record(n:i32)->unit{return;} fn take(a:[R;2+0])->[R;3-1]{return move a;} fn f(yes:bool)->unit{var a:[R;1+1];if yes{a=[R{id:1,a:[20,22]},R{id:2,a:[0,0]}];let b:[i32;4/2]=a[1-1].a;record(b[0]+b[2-1]);a[1+0].id=3;}a=[R{id:4,a:[0,0]},R{id:5,a:[0,0]}];let o:O=O{items:take(move a)};return;} fn main()->unit{f(true);f(false);return;}",
    );
    assert!(output.status.success());
    assert_eq!(events, [42, 3, 1, 100, 5, 4, 100, 5, 4]);
    let (events, output) = native(
        "struct E{u:unit} drop E(self){record(7);} fn record(n:i32)->unit{return;} fn u()->unit{return;} fn get(a:&mut [i32;2*1])->&mut i32 from a[2-1]{let empty:[E;2-2]=[];let local:[E;1+1]=[E{u:u()},E{u:u()}];return &mut a[3-2];} fn main()->unit{var a:[i32;4/2]=[0,42];let r:&mut i32=get(&mut a);record(*r);return;}",
    );
    assert!(output.status.success());
    assert_eq!(events, [7, 7, 42]);
}

#[test]
fn named_constants_materialize_without_cleanup_obligations() {
    let (events, out) = native(
        "const N:i32=2;const FIRST:i32=0;const LAST:i32=N-1;const VALUE:i32=20;const_assert(N==2);struct R{id:i32}drop R(self){record(self.id);}fn record(n:i32)->unit{return;}fn main()->unit{var a:[R;N]=[R{id:VALUE},R{id:22}];let r:&mut i32=&mut a[LAST].id;*r=*r|8;record(a[FIRST].id);return;}",
    );
    assert!(out.status.success());
    assert_eq!(events, [20, 30, 20]);
}

#[test]
fn repetition_and_materialization_preserve_cleanup_execution_boundaries() {
    let (events, out) = native(
        "struct R{id:i32}drop R(self){record(self.id);}struct P{x:i32}const O:P=P{x:42};fn record(n:i32)->unit{return;}fn make(n:i32)->i32{let r:R=R{id:n};return n;}fn main()->unit{let a:[i32;0]=[make(1);0];let b:[i32;1]=[make(2);1];let c:[i32;3]=[make(3);3];let p:P=O;drop p;let q:P=O;let r:R=R{id:q.x};return;}",
    );
    assert!(out.status.success());
    assert_eq!(events, [2, 3, 42]);
}

#[test]
fn zero_repetition_does_not_transfer_or_destroy_existing_owners() {
    let (events, out) = native(
        "struct R{id:i32}drop R(self){record(self.id);}fn record(n:i32)->unit{return;}fn consume(r:R)->i32{record(99);return r.id;}fn main()->unit{let r:R=R{id:7};let a:[i32;0]=[consume(move r);0];record(r.id);return;}",
    );
    assert!(out.status.success());
    assert_eq!(events, [7, 7]);
    let (events, out) = native(
        "struct R{id:i32}drop R(self){record(self.id);}fn record(n:i32)->unit{return;}fn consume(r:R)->i32{record(99);return r.id;}fn main()->unit{let r:R=R{id:7};let a:[i32;3]=[consume(move r);3];record(a[2]);return;}",
    );
    assert!(out.status.success());
    assert_eq!(events, [99, 7, 7]);
}

#[test]
fn budgeted_cleanup_keeps_nested_destruction_and_return_path_multiplicity() {
    let (events, out) = native(
        "struct R{id:i32}drop R(self){record(self.id);}struct S{a:R,b:R}drop S(self){record(100);}fn record(n:i32)->unit{return;}fn consume(r:R)->i32{return 42;}fn f(early:bool)->unit{let s:S=S{a:R{id:1},b:R{id:2}};{let r:R=R{id:3};let z:[i32;0]=[consume(R{id:9});0];let a:[i32;2]=[consume(R{id:4});2];if early{return;}}return;}fn main()->unit{f(true);f(false);return;}",
    );
    assert!(out.status.success());
    assert_eq!(events, [4, 3, 100, 2, 1, 4, 3, 100, 2, 1]);
}

#[test]
fn defaulted_owners_preserve_cleanup_order_multiplicity_and_explicit_call_order() {
    for construction in ["R{}", "R{id:7,p:P{x:42}}"] {
        let source = format!(
            "struct P{{x:i32=42}}struct R{{id:i32=7,p:P=P{{}}}}drop R(self){{record(self.id);}}fn record(id:i32)->unit{{return;}}fn make()->R{{return {construction};}}fn f(early:bool)->unit{{var a:R=make();let b:R=R{{id:8}};a=R{{id:9}};if early{{return;}}let c:R=move a;drop b;let d:R={construction};return;}}fn main()->unit{{f(true);f(false);return;}}"
        );
        let (events, output) = native(&source);
        assert!(output.status.success());
        assert_eq!(events, [7, 8, 9, 7, 8, 7, 9]);
    }
    let (events, output) = native(
        "struct P{x:i32=42}struct R{id:i32=7,p:P=P{}}drop R(self){record(self.id);}struct Pair{a:R,b:R,u:unit=()}fn record(id:i32)->unit{return;}fn make(id:i32)->R{record(id);return R{id:id};}fn main()->unit{let p:Pair=Pair{b:make(2),a:make(1)};return;}",
    );
    assert!(output.status.success());
    assert_eq!(events, [2, 1, 2, 1]);
}
#[test]
fn zero_repetition_with_defaulted_destructor_arguments_has_no_execution_effects() {
    let (events, output) = native(
        "struct R{id:i32=7}drop R(self){record(self.id);}copy struct P{x:i32=42}fn record(id:i32)->unit{return;}fn take(r:R)->P{return P{};}fn main()->unit{let z:[P;0]=[take(R{});0];let p:[P;3]=[take(R{});3];return;}",
    );
    assert!(output.status.success());
    assert_eq!(events, [7]);
}

#[test]
fn static_reference_returns_preserve_local_cleanup_and_abort_delivery() {
    let (events, output) = native(
        "static S:i32=42;struct R{id:i32}drop R(self){record(self.id);}fn record(id:i32)->unit{return;}fn main()->unit{var n:i32=0;while n<2{let r:R=R{id:n};let p:&i32=&S;record(*p);n=n+1;}return;}",
    );
    assert!(output.status.success());
    assert_eq!(events, [42, 0, 42, 1]);
    let (events, output) = native(
        "static S:i32=42;struct R{id:i32}drop R(self){record(self.id);}fn record(id:i32)->unit{return;}fn get(early:bool)->&i32 from S{let a:R=R{id:1};{let b:R=R{id:2};if early{return &S;}}let c:R=R{id:3};return &S;}fn main()->unit{let a:&i32=get(true);record(*a);let b:&i32=get(false);record(*b);return;}",
    );
    assert!(output.status.success());
    assert_eq!(events, [2, 1, 42, 2, 3, 1, 42]);
    let (events, output) = native(
        "static S:i32=42;struct R{id:i32}drop R(self){record(self.id);let bad:i32=1/0;}fn record(id:i32)->unit{return;}fn get()->&i32 from S{let a:R=R{id:7};return &S;}fn main()->unit{let r:&i32=get();record(*r);return;}",
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Cernic panic"));
    assert_eq!(events, [7]);
}

#[test]
fn runtime_indices_execute_once_in_projection_order_and_before_rhs() {
    let text = "fn record(i:i32)->unit{return;}fn index(mark:i32,value:i32)->i32{record(mark);return value;}fn rhs()->i32{record(3);return 42;}fn main()->unit{var a:[[i32;2];2]=[[0,0],[0,0]];a[index(1,1)][index(2,0)]=rhs();record(a[index(4,1)][index(5,0)]);return;}";
    let (events, output) = native(text);
    assert!(output.status.success());
    assert_eq!(events, [1, 2, 3, 4, 5, 42]);
    let (events, output) = native(&text.replace("index(1,1)", "index(1,2)"));
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("array index out of bounds"));
    assert_eq!(events, [1]);
    let (events, output) = native(&text.replace("index(2,0)", "index(2,2)"));
    assert!(!output.status.success());
    assert_eq!(events, [1, 2]);
}
#[test]
fn runtime_index_calls_nested_reads_and_zero_sized_values_keep_effects() {
    let (events, output) = native(
        "fn record(i:i32)->unit{return;}fn idx()->i32{record(1);return 0;}fn rhs()->unit{record(2);return;}fn main()->unit{var a:[unit;1]=[()];a[idx()]=rhs();record(42);return;}",
    );
    assert!(output.status.success());
    assert_eq!(events, [1, 2, 42]);

    let (events, output) = native(
        "fn record(i:i32)->unit{return;}fn idx(mark:i32,value:i32)->i32{record(mark);return value;}fn main()->unit{let indices:[i32;2]=[1,0];let a:[unit;2]=[();2];let u:unit=a[idx(1,indices[idx(2,0)])];record(42);return;}",
    );
    assert!(output.status.success());
    assert_eq!(events, [2, 1, 42]);
}
#[test]
fn runtime_writes_are_visible_to_destructors_after_move_and_return() {
    let (events, output) = native(
        "struct R{x:i32}drop R(self){let i:i32=0;record(self.x);}fn record(i:i32)->unit{return;}fn pass(a:[R;2])->[R;2]{return move a;}fn main()->unit{var a:[R;2]=[R{x:1},R{x:2}];let i:i32=1;a[i].x=42;let b:[R;2]=pass(move a);return;}",
    );
    assert!(output.status.success());
    assert_eq!(events, [42, 1]);
}
#[test]
fn runtime_index_receiver_inspection_preserves_abort_only_cleanup() {
    let (events, output) = native(
        "struct R{a:[i32;1]}drop R(self){let i:i32=0;record(self.a[i]);}fn record(i:i32)->unit{return;}fn main()->unit{let r:R=R{a:[42]};return;}",
    );
    assert!(output.status.success());
    assert_eq!(events, [42]);
}

#[test]
fn enum_inspection_preserves_receiver_cleanup_and_comparison_order() {
    let (events, out) = native(
        "enum E{A,B}struct R{e:E,id:i32}drop R(self){if self.e==E::B{record(self.id);}}struct S{first:R,second:R,e:E}fn record(n:i32)->unit{return;}fn make(n:i32)->E{record(n);return E::B;}fn take(e:E)->E{drop e;record(3);return E::B;}fn main()->unit{let s:S=S{first:R{e:E::B,id:4},second:R{e:E::B,id:5},e:E::A};if make(1)==make(2){record(42);}let e:E=E::A;if e!=take(move e){record(43);}return;}",
    );
    assert!(out.status.success(), "{out:?}");
    assert_eq!(events, [1, 2, 42, 3, 43, 5, 4]);
}

#[test]
fn enum_runtime_inspection_bounds_failure_precedes_rhs_and_cleanup() {
    for length in [0, 1] {
        let initializer = if length == 0 { "[]" } else { "[E::A]" };
        let text = format!(
            "enum E{{A}}struct R{{n:i32}}drop R(self){{record(self.n);}}fn record(n:i32)->unit{{return;}}fn rhs()->E{{record(2);return E::A;}}fn index()->i32{{record(1);return {length};}}fn main()->unit{{let r:R=R{{n:9}};let a:[E;{length}]={initializer};let b:bool=a[index()]==rhs();return;}}"
        );
        let (events, out) = native(&text);
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("array index out of bounds"));
        assert_eq!(events, [1]);
    }
}

#[test]
fn match_assignment_orders_result_arm_cleanup_old_cleanup_and_installation() {
    let (events, out) = native(
        "struct R{id:i32}drop R(self){record(self.id);}enum E{R(R)}enum S{Parts{keep:R,discard:R}}fn record(n:i32)->unit{return;}fn scrutinee()->S{record(1);return S::Parts{keep:R{id:6},discard:R{id:3}};}fn result(r:R)->E{record(2);return E::R(move r);}fn main()->unit{var e:E=E::R(R{id:4});e=match scrutinee(){S::Parts{discard:d,keep:k}=>result(move k)};match e{E::R(_)=>{record(5);},}return;}",
    );
    assert!(out.status.success(), "{out:?}");
    assert_eq!(events, [1, 2, 3, 4, 5, 6]);
}
fn match_assignment_panic(text: &str, expected: &[i32]) {
    let (events, out) = native(text);
    assert_eq!(events, expected);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("Cernic panic"),
        "{out:?}"
    );
    #[cfg(windows)]
    assert_eq!(out.status.code(), Some(0xE043434Eu32 as i32));
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(out.status.signal(), Some(6));
    }
}
#[test]
fn match_assignment_rhs_and_arm_cleanup_aborts_preserve_old_owner() {
    match_assignment_panic(
        "struct R{id:i32}drop R(self){record(self.id);}enum E{R(R)}fn record(n:i32)->unit{return;}fn fail()->E{record(2);let n:i32=1/0;return E::R(R{id:n});}fn main()->unit{var e:E=E::R(R{id:4});e=match E::R(R{id:3}){E::R(r)=>fail()};record(5);return;}",
        &[2],
    );
    match_assignment_panic(
        "struct R{id:i32}drop R(self){record(self.id);if self.id==3{let n:i32=1/0;}}enum E{R(R)}fn record(n:i32)->unit{return;}fn make()->E{record(2);return E::R(R{id:6});}fn main()->unit{var e:E=E::R(R{id:4});e=match E::R(R{id:3}){E::R(r)=>make()};record(5);return;}",
        &[2, 3],
    );
}
#[test]
fn match_assignment_old_cleanup_abort_prevents_installation() {
    match_assignment_panic(
        "struct R{id:i32}drop R(self){record(self.id);if self.id==4{let n:i32=1/0;}}enum E{R(R)}fn record(n:i32)->unit{return;}fn make()->E{record(2);return E::R(R{id:6});}fn main()->unit{var e:E=E::R(R{id:4});e=match E::R(R{id:3}){E::R(r)=>make()};record(5);return;}",
        &[2, 3, 4],
    );
}
#[test]
fn match_assignment_index_capture_and_bounds_precede_scrutinee() {
    let (events, out) = native(
        "enum E{V(i32)}fn record(n:i32)->unit{return;}fn idx(i:i32)->i32{record(1);return i;}fn scrutinee(p:&mut i32)->E{record(2);*p=1;return E::V(42);}fn arm(n:i32)->i32{record(3);return n;}fn main()->unit{var a:[i32;2]=[0,7];var i:i32=0;a[idx(i)]=match scrutinee(&mut i){E::V(n)=>arm(n)};record(a[0]);record(a[1]);record(i);return;}",
    );
    assert!(out.status.success(), "{out:?}");
    assert_eq!(events, [1, 2, 3, 42, 7, 1]);
    match_assignment_panic(
        "enum E{V(i32)}fn record(n:i32)->unit{return;}fn idx()->i32{record(1);return 1;}fn scrutinee()->E{record(2);return E::V(42);}fn arm(n:i32)->i32{record(3);return n;}fn main()->unit{var a:[i32;1]=[0];a[idx()]=match scrutinee(){E::V(n)=>arm(n)};record(4);return;}",
        &[1],
    );
}

#[test]
fn advanced_consuming_hidden_owners_use_depth_first_declaration_order() {
    let (events, out) = native(
        "struct R{id:i32}drop R(self){record(self.id);}struct S{first:R,second:R}enum E{V{a:R,b:S,c:R}}fn record(n:i32)->unit{return;}fn take(e:E)->R{return match move e{E::V{c:c,b:S{second:keep,first:_},a:_}=>finish(move keep)};}fn finish(r:R)->R{let later:R=R{id:5};return move r;}fn main()->unit{let result:R=take(E::V{c:R{id:4},b:S{first:R{id:2},second:R{id:3}},a:R{id:1}});record(42);return;}",
    );
    assert!(out.status.success(), "{out:?}");
    assert_eq!(events, [5, 4, 2, 1, 42, 3]);
}
#[test]
fn advanced_alternative_cleanup_uses_selected_path_order() {
    let (events, out) = native(
        "struct R{id:i32}drop R(self){record(self.id);}enum E{A(R,R),B(R,R)}fn record(n:i32)->unit{return;}fn take(e:E)->R{return match move e{E::A(x,y)|E::B(y,x)=>move x};}fn main()->unit{let a:R=take(E::A(R{id:1},R{id:2}));let b:R=take(E::B(R{id:3},R{id:4}));record(42);return;}",
    );
    assert!(out.status.success(), "{out:?}");
    assert_eq!(events, [2, 3, 42, 4, 1]);
}
#[test]
fn advanced_guard_cleanup_precedes_commit_and_false_guard_retains_owner() {
    for flag in ["true", "false"] {
        let (events, out) = native(&format!(
            "struct R{{id:i32}}drop R(self){{record(self.id);}}enum E{{V(R,i32)}}fn record(n:i32)->unit{{return;}}fn guard(r:R)->bool{{return {flag};}}fn main()->unit{{match E::V(R{{id:1}},42){{E::V(_,n) if guard(R{{id:9}})=>{{record(n);}},E::V(_,n)=>{{record(n);}},}}return;}}"
        ));
        assert!(out.status.success(), "{out:?}");
        assert_eq!(events, [9, 42, 1]);
    }
}
#[test]
fn advanced_reference_capture_retains_owner_through_false_guard_cleanup() {
    trace(
        "enum E{V(R,i32)}fn make()->E{record(1);return E::V(R{id:7},42);}fn guard(r:R)->bool{record(2);return false;}fn main()->unit{let e:E=make();let p:&E=&e;match *p{E::V(_,n) if guard(R{id:9})=>{record(99);},E::V(_,n)=>{record(n);},}return;}",
        &[1, 2, 9, 42, 7],
    );
}
#[test]
fn advanced_guard_abort_suppresses_commit_and_cleanup() {
    match_assignment_panic(
        "struct R{id:i32}drop R(self){record(self.id);if self.id==9{let n:i32=1/0;}}enum E{V(R)}fn record(n:i32)->unit{return;}fn guard(r:R)->bool{return true;}fn main()->unit{match E::V(R{id:1}){E::V(_) if guard(R{id:9})=>{record(42);},E::V(_)=>{record(43);},}return;}",
        &[9],
    );
}
#[test]
fn advanced_capture_keeps_index_identity_across_guard_effects() {
    let (events, out) = native(
        "enum E{V(i32)}fn record(n:i32)->unit{return;}fn idx()->i32{record(1);return 0;}fn guard(i:&mut i32)->bool{record(2);*i=1;return true;}fn main()->unit{let a:[E;2]=[E::V(42),E::V(7)];var i:i32=0;let result:i32=match a[idx()]{E::V(n) if guard(&mut i)=>n,E::V(_)=>0};record(result);record(i);return;}",
    );
    assert!(out.status.success(), "{out:?}");
    assert_eq!(events, [1, 2, 42, 1]);
}
