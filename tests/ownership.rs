use cernic::{ir::*, ir_validation::validate, source::Source};
const PREFIX: &str = "struct Point { x: i32, y: i32 } fn consume(p: Point) -> i32 { return p.x + p.y; } fn pass(p: Point) -> Point { return move p; } ";
fn raw(body: &str) -> Program {
    let source = Source::new(
        "ownership",
        format!("{PREFIX} fn main() -> i32 {{ {body} }}"),
    );
    cernic::lowering::lower(&cernic::check(&source).unwrap())
        .unwrap()
        .program()
        .clone()
}
#[test]
fn check_rejects_invalid_moves_including_cyclic_and_reserved_destinations() {
    for body in [
        "let a: i32 = 1; let b: i32 = move a; return a;",
        "let a: i32 = 1; let b: i32 = move a; a = 2; return b;",
        "let p: Point = Point { x: 1, y: 2 }; let q: Point = p; return 0;",
        "let p: Point = Point { x: 1, y: 2 }; let q: Point = move p; return p.x;",
        "let p: Point = Point { x: 1, y: 2 }; let q: Point = move p; let r: Point = move p; return 0;",
        "var p: Point = Point { x: 1, y: 2 }; p = move (p); return 0;",
        "var p: Point = Point { x: 1, y: 2 }; p = pass(move p); return 0;",
        "let p: Point = Point { x: 1, y: 2 }; loop { consume(move p); }",
        "let p: Point = Point { x: 1, y: 2 }; if true { consume(move p); } return p.x;",
        "let p: Point = Point { x: 1, y: 2 }; let x: i32 = move p.x; return x;",
        "return move 1;",
        "let p: Point = Point { x: 1, y: 2 }; let q: Point = move p; p = Point { x: 3, y: 4 }; return 0;",
    ] {
        let source = Source::new("invalid", format!("{PREFIX} fn main() -> i32 {{ {body} }}"));
        assert!(cernic::check(&source).is_err(), "{body}");
    }
}
#[test]
fn valid_moves_reinitialization_and_scope_reentry() {
    for body in [
        "let a: i32 = 42; let b: i32 = a; return a + b;",
        "var a: i32 = 1; let b: i32 = move a; a = 42; a = a; return a;",
        "var p: Point; p = Point { x: 1, y: 2 }; let q: Point = move p; p = Point { x: 20, y: 22 }; return consume(move p);",
        "var p: Point = Point { x: 1, y: 2 }; if true { consume(move p); } p = Point { x: 20, y: 22 }; return p.x + p.y;",
        "var n: i32 = 0; while n < 3 { let p: Point = Point { x: n, y: 1 }; n = consume(move p); } return n;",
        "let p: Point = Point { x: 1, y: 2 }; if true { return consume(move p); } return p.x;",
    ] {
        validate(&raw(body)).unwrap();
    }
}
#[test]
fn malformed_ir_cannot_copy_or_duplicate_owned_temporaries() {
    let original = raw("let p: Point = Point { x: 20, y: 22 }; return consume(move p);");
    let mut p = original.clone();
    for block in &mut p.functions[2].blocks {
        for i in &mut block.instructions {
            if let InstructionKind::Move(place) = i.kind {
                i.kind = InstructionKind::Load(place);
            }
        }
    }
    assert!(validate(&p).unwrap_err().0.contains("non-Copy"));
    let mut p = original;
    let places = p.functions[2].places.clone();
    let block = &mut p.functions[2].blocks[0];
    let index = block
        .instructions
        .iter()
        .position(|i| matches!(i.kind, InstructionKind::Store { place, .. } if matches!(places[place.0].ty, cernic::semantic::Type::Struct(_))))
        .unwrap();
    let duplicate = block.instructions[index].clone();
    block.instructions.insert(index + 1, duplicate);
    assert!(validate(&p).unwrap_err().0.contains("consumed twice"));
}

#[test]
fn malformed_owned_ir_rejects_inactive_places_invalid_construction_and_cycles() {
    let original = raw("let p: Point = Point { x: 20, y: 22 }; return consume(move p);");
    let mut p = original.clone();
    for b in &mut p.functions[2].blocks {
        b.instructions
            .retain(|i| !matches!(i.kind, InstructionKind::Declare(_)));
    }
    assert!(validate(&p).unwrap_err().0.contains("inactive"));
    let mut p = original.clone();
    for b in &mut p.functions[2].blocks {
        for i in &mut b.instructions {
            if let InstructionKind::Construct { fields, .. } = &mut i.kind {
                fields.pop();
            }
        }
    }
    assert!(validate(&p).unwrap_err().0.contains("incomplete aggregate"));
    let mut p = original;
    p.functions[2].places[0].ty = cernic::semantic::Type::Struct(99);
    assert!(validate(&p).unwrap_err().0.contains("invalid nominal"));
    let mut p = raw(
        "var p: Point = Point { x: 1, y: 2 }; loop { consume(move p); p = Point { x: 20, y: 22 }; }",
    );
    for b in &mut p.functions[2].blocks {
        // Remove only the loop's reinitialization; the next dynamic move is invalid.
        b.instructions.retain(|i| {
            !(i.scope == 1
                && matches!(
                    i.kind,
                    InstructionKind::Store {
                        place: PlaceId(0),
                        ..
                    }
                ))
        });
    }
    assert!(validate(&p).is_err());
}
