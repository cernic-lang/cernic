//! Native-only instrumentation: replace the body of an ordinary `record`
//! test helper, never a destructor or a cleanup site. Production has no Trace IR.
use crate::{backend, ir::*, semantic::Type, source::Source};
use std::process::{Command, Output};
#[path = "../tests/support/process.rs"]
mod process;

const RESOURCE: &str =
    "struct R { id: i32 } drop R(self) { record(self.id); } fn record(id: i32) -> unit { return; }";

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
