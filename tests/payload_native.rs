#![cfg(all(
    target_arch = "x86_64",
    any(
        all(target_os = "windows", target_env = "msvc"),
        all(target_os = "linux", target_env = "gnu")
    )
))]
use cernic::{backend, check, lowering, source::Source};
use cranelift_object::object::{self, Object, ObjectSection, ObjectSymbol};
#[path = "support/process.rs"]
mod process;
#[test]
fn active_payload_bytes_padding_alignment_symbols_and_native_full_width_reads() {
    let text = "copy enum E{A,P{byte:u8,wide:u64,small:i16},U(unit)}struct S{a:E,b:E}static S:S=S{a:E::P{small:-1234,byte:0x81,wide:0xfedcba9876543210},b:E::A};fn id(e:E)->E{return e;}fn main()->i32{let r:&S=&S;let p:E=id(r.a);return match p{E::A=>0,E::U(u)=>0,E::P{wide,byte,small}=>match r.b{E::A=>match E::U(()){E::U(u)=>i32.checked(byte)-87,E::A=>0,E::P{byte:b,wide:w,small:s}=>0},_=>0}};}";
    let source = Source::new("payload object", text);
    let p = lowering::lower(&check(&source).unwrap()).unwrap();
    let bytes = backend::cranelift::object(&p, &source, None).unwrap();
    let file = object::File::parse(bytes.as_slice()).unwrap();
    let symbol = file
        .symbols()
        .find(|s| s.name() == Ok("__cernic_static_0"))
        .unwrap();
    let section = file
        .section_by_index(symbol.section_index().unwrap())
        .unwrap();
    let mut expected = [0u8; 64];
    expected[..4].copy_from_slice(&1u32.to_le_bytes());
    expected[8] = 0x81;
    expected[16..24].copy_from_slice(&0xfedcba9876543210u64.to_le_bytes());
    expected[24..26].copy_from_slice(&(-1234i16).to_le_bytes());
    let start = (symbol.address() - section.address()) as usize;
    assert_eq!(&section.data().unwrap()[start..start + 64], &expected);
    assert!(section.align() >= 8);
    assert_ne!(section.kind(), object::SectionKind::Data);
    assert!(file.sections().any(|s| s.relocations().next().is_some()));
    // Full-width predicates execute in the generated program before returning 42.
    let text=text.replace("return match p", "let valid:bool=match p{E::P{byte,wide,small}=>byte==0x81&&wide==0xfedcba9876543210&&small == -1234,_=>false};if !valid{return 1;}return match p");
    run(&text);
}
fn run(text: &str) {
    let dir = backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let input = dir.path().join("payload.cernic");
    std::fs::write(&input, text).unwrap();
    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_cernic"));
    cmd.arg("run").arg(&input).current_dir(dir.path());
    let out = process::bounded(cmd);
    assert_eq!(out.status.code(), Some(42), "{out:?}");
}
#[test]
fn zero_payload_components_nested_enums_and_array_transport() {
    run(
        "copy enum Z{A,U(unit),N([unit;0])}copy enum E{A,Z(Z),Wide(i64)}static A:[E;3]=[E::Z(Z::U(())),E::Wide(-9223372036854775808),E::Z(Z::N([]))];fn id(a:[E;3])->[E;3]{return a;}fn main()->i32{let p:&[E;3]=&A;let a:[E;3]=id(*p);let x:i32=match a[0]{E::Z(z)=>match z{Z::U(u)=>20,_=>0},_=>0};let wide:i64=match a[1]{E::Wide(n)=>n,_=>0};let y:i32=match a[2]{E::Z(z)=>match z{Z::N(u)=>22,_=>0},_=>0};if wide == -9223372036854775808{return x+y;}return 0;}",
    );
}

#[test]
fn nested_union_array_stride_and_outer_padding_match_independent_bytes() {
    let text = "copy enum I{A,U(u8)}copy enum O{A,I(I),W(u64)}struct S{lead:u8,a:[O;2],tail:i16}static S:S=S{lead:7,a:[O::I(I::U(129)),O::W(18446744073709551615)],tail:-2};fn main()->i32{let s:&S=&S;let small:u8=match s.a[0]{O::I(i)=>match i{I::U(n)=>n,I::A=>0},_=>0};let wide:u64=match s.a[1]{O::W(n)=>n,_=>0};if small==129&&wide==18446744073709551615&&s.lead==7&&s.tail == -2{return 42;}return 0;}";
    let source = Source::new("nested payload object", text);
    let p = lowering::lower(&check(&source).unwrap()).unwrap();
    let bytes = backend::cranelift::object(&p, &source, None).unwrap();
    let file = object::File::parse(bytes.as_slice()).unwrap();
    let symbol = file
        .symbols()
        .find(|s| s.name() == Ok("__cernic_static_0"))
        .unwrap();
    let section = file
        .section_by_index(symbol.section_index().unwrap())
        .unwrap();
    // I: size 8, alignment 4. O: payload starts at 8, size/stride 16.
    // S: lead at 0, array at 8, tail at 40, rounded extent 48.
    let mut expected = [0u8; 48];
    expected[0] = 7;
    expected[8..12].copy_from_slice(&1u32.to_le_bytes());
    expected[16..20].copy_from_slice(&1u32.to_le_bytes());
    expected[20] = 129;
    expected[24..28].copy_from_slice(&2u32.to_le_bytes());
    expected[32..40].copy_from_slice(&u64::MAX.to_le_bytes());
    expected[40..42].copy_from_slice(&(-2i16).to_le_bytes());
    let start = (symbol.address() - section.address()) as usize;
    assert_eq!(&section.data().unwrap()[start..start + 48], &expected);
    assert!(section.align() >= 8);
    assert_ne!(section.kind(), object::SectionKind::Data);
    run(text);
}
