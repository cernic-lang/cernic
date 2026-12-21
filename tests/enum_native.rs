#![cfg(all(
    target_arch = "x86_64",
    any(
        all(target_os = "windows", target_env = "msvc"),
        all(target_os = "linux", target_env = "gnu")
    )
))]
use cernic::{backend, check, lowering, source::Source};
use cranelift_object::object::{self, Object, ObjectSection, ObjectSymbol};

#[test]
fn enum_static_objects_have_independent_tags_padding_alignment_and_relocations() {
    let source = Source::new(
        "enum data",
        "enum E{A,B,C}enum One{Only}struct P{byte:u8,e:E,half:u16}struct S{flag:bool,items:[P;2],last:One,wide:u64}static S:S=S{flag:true,items:[P{byte:0x81,e:E::C,half:0xabcd},P{byte:0xfe,e:E::B,half:0x1234}],last:One::Only,wide:0xfedcba9876543210};static O:One=One::Only;fn get()->&S from S{return &S;}fn one()->&One from O{return &O;}",
    );
    let p = lowering::lower(&check(&source).unwrap()).unwrap();
    let bytes = backend::cranelift::object(&p, &source, None).unwrap();
    let file = object::File::parse(bytes.as_slice()).unwrap();
    // P: byte@0, enum@4, u16@8, extent12/alignment4.
    // S: flag@0, items@4 and16, single-variant enum@28, u64@32, extent40/alignment8.
    let mut expected = [0u8; 40];
    expected[0] = 1;
    expected[4] = 0x81;
    expected[8..12].copy_from_slice(&2u32.to_le_bytes());
    expected[12..14].copy_from_slice(&0xabcdu16.to_le_bytes());
    expected[16] = 0xfe;
    expected[20..24].copy_from_slice(&1u32.to_le_bytes());
    expected[24..26].copy_from_slice(&0x1234u16.to_le_bytes());
    expected[32..40].copy_from_slice(&0xfedcba9876543210u64.to_le_bytes());
    let mut sections = std::collections::HashSet::new();
    for (name, data, alignment) in [
        ("__cernic_static_0", expected.as_slice(), 8),
        ("__cernic_static_1", &[0u8; 4][..], 4),
    ] {
        let symbol = file.symbols().find(|s| s.name() == Ok(name)).unwrap();
        assert!(!symbol.is_global());
        let section = file
            .section_by_index(symbol.section_index().unwrap())
            .unwrap();
        sections.insert(section.index());
        let start = (symbol.address() - section.address()) as usize;
        assert_eq!(section.kind(), object::SectionKind::ReadOnlyData);
        assert!(section.align() >= alignment);
        assert_eq!(start % alignment as usize, 0);
        assert_eq!(&section.data().unwrap()[start..start + data.len()], data);
        match section.flags() {
            object::SectionFlags::Coff { characteristics } => {
                assert_eq!((characteristics & object::pe::IMAGE_SCN_MEM_WRITE).0, 0)
            }
            object::SectionFlags::Elf { sh_flags, .. } => {
                assert_eq!((sh_flags & object::elf::SHF_WRITE).0, 0)
            }
            other => panic!("{other:?}"),
        }
    }
    assert!(
        file.sections()
            .flat_map(|s| s.relocations().collect::<Vec<_>>())
            .filter(|(_, r)| match r.target() {
                object::RelocationTarget::Symbol(id) => {
                    let s = file.symbol_by_index(id).unwrap();
                    s.name().is_ok_and(|n| n.contains("__cernic_static_"))
                        || s.section_index().is_some_and(|s| sections.contains(&s))
                }
                object::RelocationTarget::Section(id) => sections.contains(&id),
                _ => false,
            })
            .count()
            >= 2
    );
}

#[test]
fn enum_addressed_aggregate_copies_and_full_width_payloads_execute() {
    let text = "copy enum E{A,B,C}copy struct P{a:u8,e:E,b:u16}copy struct S{p:[P;2],wide:u64}static S:S=S{p:[P{a:0x81,e:E::C,b:0xabcd},P{a:0xfe,e:E::B,b:0x1234}],wide:0xfedcba9876543210};fn get()->&S from S{return &S;}fn pass(s:S)->S{return s;}fn main()->i32{let r:&S=get();var s:S=pass(*r);let q:&E=&s.p[1].e;if *q!=E::B{return 1;}s.p[0].a=42;let i:i32=1;if s.p[i].e==E::B&&s.p[0].e==E::C&&r.p[0].a==0x81&&s.p[0].a==42&&s.p[0].b==0xabcd&&s.p[1].b==0x1234&&s.wide==0xfedcba9876543210{return 42;}return 0;}";
    let dir = backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let input = dir.path().join("enum.cernic");
    std::fs::write(&input, text).unwrap();
    let source = Source::load(&input).unwrap();
    let p = lowering::lower(&check(&source).unwrap()).unwrap();
    let exe = dir
        .path()
        .join(format!("enum{}", backend::executable_suffix()));
    backend::build(&p, &source, &input, &exe, false).unwrap();
    let out = std::process::Command::new(&exe).output().unwrap();
    assert_eq!(out.status.code(), Some(42), "{out:?}");
}

#[test]
fn highest_supported_variant_keeps_all_tag_bits_in_data_and_native_reads() {
    let variants = (0..4096)
        .map(|n| format!("V{n}"))
        .collect::<Vec<_>>()
        .join(",");
    let text = format!(
        "enum E{{{variants}}}static S:E=E::V4095;fn main()->i32{{let r:&E=&S;if *r==E::V4095&&*r!=E::V255{{return 42;}}return 0;}}"
    );
    let dir = backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let input = dir.path().join("highest.cernic");
    std::fs::write(&input, text).unwrap();
    let source = Source::load(&input).unwrap();
    let p = lowering::lower(&check(&source).unwrap()).unwrap();
    let object = backend::cranelift::object(&p, &source, None).unwrap();
    let file = object::File::parse(object.as_slice()).unwrap();
    let symbol = file
        .symbols()
        .find(|s| s.name() == Ok("__cernic_static_0"))
        .unwrap();
    let section = file
        .section_by_index(symbol.section_index().unwrap())
        .unwrap();
    let start = (symbol.address() - section.address()) as usize;
    assert_eq!(
        &section.data().unwrap()[start..start + 4],
        &[0xff, 0x0f, 0, 0]
    );
    let exe = dir
        .path()
        .join(format!("highest{}", backend::executable_suffix()));
    backend::build(&p, &source, &input, &exe, false).unwrap();
    let out = std::process::Command::new(exe).output().unwrap();
    assert_eq!(out.status.code(), Some(42), "{out:?}");
}
