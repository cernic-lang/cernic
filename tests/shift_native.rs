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
fn shifted_static_literals_preserve_exact_layout_and_symbol_addresses() {
    let text = "struct P{a:u8,b:i16,c:u32,d:u64}static DATA:[P;2]=[P{a:0xFF<<1,b:-0x8000>>8,c:0x89AB_CDEF,d:1<<63},P{a:0b1<<7,b:-3>>1,c:0o52,d:0xFFFF_FFFF_FFFF_FFFF>>1}];fn get()->&[P;2] from DATA{return &DATA;}fn main()->i32{let p:&[P;2]=get();let i:u8=1;if p[0].a==254&&p[0].b==-128&&p[0].c==0x89AB_CDEF&&p[0].d==0x8000_0000_0000_0000&&p[i].a==128&&p[i].b==-2&&p[i].c==42&&p[i].d==9223372036854775807{return 42;}return 0;}";
    let source = Source::new("shift static", text);
    let p = lowering::lower(&check(&source).unwrap()).unwrap();
    let bytes = backend::cranelift::object(&p, &source, None).unwrap();
    let file = object::File::parse(bytes.as_slice()).unwrap();
    let sym = file
        .symbols()
        .find(|s| s.name() == Ok("__cernic_static_0"))
        .unwrap();
    assert!(!sym.is_global());
    let sid = sym.section_index().unwrap();
    let sec = file.section_by_index(sid).unwrap();
    assert_eq!(sec.kind(), object::SectionKind::ReadOnlyData);
    assert!(sec.align() >= 8);
    // P offsets 0,2,4,8; array stride 16. Explicit bytes are independent of the encoder.
    let want = [
        0xfe, 0, 0x80, 0xff, 0xef, 0xcd, 0xab, 0x89, 0, 0, 0, 0, 0, 0, 0, 0x80, 0x80, 0, 0xfe,
        0xff, 0x2a, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f,
    ];
    let start = (sym.address() - sec.address()) as usize;
    assert_eq!(&sec.data().unwrap()[start..start + 32], &want);
    match sec.flags() {
        object::SectionFlags::Coff { characteristics } => {
            assert_eq!((characteristics & object::pe::IMAGE_SCN_MEM_WRITE).0, 0)
        }
        object::SectionFlags::Elf { sh_flags, .. } => {
            assert_eq!((sh_flags & object::elf::SHF_WRITE).0, 0)
        }
        _ => panic!("unsupported test target"),
    }
    assert!(
        file.sections()
            .flat_map(|s| s.relocations().collect::<Vec<_>>())
            .any(|(_, r)| match r.target() {
                object::RelocationTarget::Symbol(id) => {
                    let s = file.symbol_by_index(id).unwrap();
                    s.section_index() == Some(sid)
                        || s.name().is_ok_and(|n| n.contains("__cernic_static_"))
                }
                object::RelocationTarget::Section(id) => id == sid,
                _ => false,
            })
    );
    let dir = backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("shift.cernic");
    std::fs::write(&path, text).unwrap();
    let exe = dir
        .path()
        .join(format!("shift{}", backend::executable_suffix()));
    backend::build(&p, &source, &path, &exe, false).unwrap();
    let out = std::process::Command::new(exe).output().unwrap();
    assert_eq!(out.status.code(), Some(42), "{out:?}");
}
