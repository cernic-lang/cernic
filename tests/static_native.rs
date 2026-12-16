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
fn immutable_objects_have_exact_data_alignment_symbols_and_relocations() {
    let text = "struct Config{enabled:bool,port:u32,timeout:u64}static CONFIG:Config=Config{enabled:true,port:8080,timeout:30000};static OTHER:Config=Config{enabled:true,port:8080,timeout:30000};static U:unit=();static E:[u64;0]=[];fn first()->&Config from CONFIG{return &CONFIG;}fn again()->&Config from CONFIG{return &CONFIG;}fn second()->&Config from OTHER{return &OTHER;}fn empty()->&[u64;0] from E{return &E;}";
    let source = Source::new("static objects", text);
    let p = lowering::lower(&check(&source).unwrap()).unwrap();
    let bytes = backend::cranelift::object(&p, &source, None).unwrap();
    let file = object::File::parse(bytes.as_slice()).unwrap();
    let expected = [1, 0, 0, 0, 0x90, 0x1f, 0, 0, 0x30, 0x75, 0, 0, 0, 0, 0, 0];
    let symbols: Vec<_> = file
        .symbols()
        .filter(|s| s.name().is_ok_and(|n| n.starts_with("__cernic_static_")))
        .collect();
    assert_eq!(
        symbols.len(),
        4,
        "one object symbol per declaration, independent of borrow count"
    );
    let mut data_sections = std::collections::HashSet::new();
    for symbol in symbols {
        assert!(!symbol.is_global(), "implementation-private symbol");
        let section_id = symbol.section_index().unwrap();
        data_sections.insert(section_id);
        let section = file.section_by_index(section_id).unwrap();
        assert_eq!(section.kind(), object::SectionKind::ReadOnlyData);
        let data = section.data().unwrap();
        let offset = (symbol.address() - section.address()) as usize;
        let suffix = symbol.name().unwrap().rsplit('_').next().unwrap();
        if suffix == "0" || suffix == "1" {
            assert!(section.align() >= 8);
            assert_eq!(offset % 8, 0);
            assert_eq!(&data[offset..offset + 16], &expected);
        } else if suffix == "3" {
            assert!(section.align() >= 8);
            assert_eq!(offset % 8, 0);
            assert_eq!(&data[offset..offset + 8], &[0; 8]);
        } else {
            assert_eq!(data[offset], 0);
        }
        match section.flags() {
            object::SectionFlags::Coff { characteristics } => {
                assert_eq!((characteristics & object::pe::IMAGE_SCN_MEM_WRITE).0, 0)
            }
            object::SectionFlags::Elf { sh_flags, .. } => {
                assert_eq!((sh_flags & object::elf::SHF_WRITE).0, 0)
            }
            flags => panic!("unexpected target flags {flags:?}"),
        }
    }
    let relocations = file
        .sections()
        .flat_map(|s| s.relocations().collect::<Vec<_>>())
        .filter(|(_, r)| match r.target() {
            object::RelocationTarget::Symbol(id) => {
                let sym = file.symbol_by_index(id).unwrap();
                sym.name().is_ok_and(|n| n.contains("__cernic_static_"))
                    || sym
                        .section_index()
                        .is_some_and(|s| data_sections.contains(&s))
            }
            object::RelocationTarget::Section(id) => data_sections.contains(&id),
            _ => false,
        })
        .count();
    assert!(
        relocations >= 4,
        "static address references must use object relocations: {relocations}"
    );
}

#[test]
fn nested_static_encodings_preserve_widths_padding_and_array_strides() {
    let text = "struct P{a:bool,b:u64,c:u32}struct S{a:[P;2],n:i64}static S:S=S{a:[P{a:true,b:18446744073709551615,c:4294967295},P{a:false,b:42,c:7}],n:-9223372036854775808};";
    let source = Source::new("nested bytes", text);
    let p = lowering::lower(&check(&source).unwrap()).unwrap();
    let bytes = backend::cranelift::object(&p, &source, None).unwrap();
    let file = object::File::parse(bytes.as_slice()).unwrap();
    let sym = file
        .symbols()
        .find(|s| s.name() == Ok("__cernic_static_0"))
        .unwrap();
    let section = file.section_by_index(sym.section_index().unwrap()).unwrap();
    let start = (sym.address() - section.address()) as usize;
    let data = &section.data().unwrap()[start..start + 56];
    let mut expected = [0u8; 56];
    expected[0] = 1;
    expected[8..16].copy_from_slice(&u64::MAX.to_le_bytes());
    expected[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
    expected[32..40].copy_from_slice(&42u64.to_le_bytes());
    expected[40..44].copy_from_slice(&7u32.to_le_bytes());
    expected[48..56].copy_from_slice(&i64::MIN.to_le_bytes());
    assert_eq!(data, expected);
}

#[test]
fn linked_static_data_remains_read_only_and_pointer_loads_execute() {
    let text = "struct Config{enabled:bool,port:u32,timeout:u64}static CONFIG:Config=Config{enabled:true,port:8080,timeout:30000};fn get()->&Config from CONFIG{return &CONFIG;}fn main()->i32{let c:&Config=get();if c.enabled&&c.port==8080&&c.timeout==30000{return 42;}return 0;}";
    let dir = backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let input = dir.path().join("static.cernic");
    std::fs::write(&input, text).unwrap();
    let source = Source::load(&input).unwrap();
    let p = lowering::lower(&check(&source).unwrap()).unwrap();
    let executable = dir
        .path()
        .join(format!("static{}", backend::executable_suffix()));
    backend::build(&p, &source, &input, &executable, false).unwrap();
    let result = std::process::Command::new(&executable).output().unwrap();
    assert_eq!(result.status.code(), Some(42), "{result:?}");
    let bytes = std::fs::read(executable).unwrap();
    let file = object::File::parse(bytes.as_slice()).unwrap();
    let expected = [1, 0, 0, 0, 0x90, 0x1f, 0, 0, 0x30, 0x75, 0, 0, 0, 0, 0, 0];
    let section = file
        .sections()
        .find(|s| {
            s.data()
                .is_ok_and(|d| d.windows(expected.len()).any(|w| w == expected))
        })
        .expect("encoded initializer in linked image");
    match section.flags() {
        object::SectionFlags::Coff { characteristics } => {
            assert_eq!((characteristics & object::pe::IMAGE_SCN_MEM_WRITE).0, 0)
        }
        object::SectionFlags::Elf { sh_flags, .. } => {
            assert_eq!((sh_flags & object::elf::SHF_WRITE).0, 0)
        }
        flags => panic!("unexpected linked target flags {flags:?}"),
    }
}
