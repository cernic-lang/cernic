#![cfg(all(
    target_arch = "x86_64",
    any(
        all(target_os = "windows", target_env = "msvc"),
        all(target_os = "linux", target_env = "gnu")
    )
))]
use cernic::{backend, check, lowering, source::Source};
use cranelift_object::object::{self, Object, ObjectSection, ObjectSymbol};
fn run(text: &str) {
    let dir = backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("native.cernic");
    std::fs::write(&path, text).unwrap();
    let source = Source::load(&path).unwrap();
    let p = lowering::lower(&check(&source).unwrap()).unwrap();
    let exe = dir
        .path()
        .join(format!("native{}", backend::executable_suffix()));
    backend::build(&p, &source, &path, &exe, false).unwrap();
    let out = std::process::Command::new(exe).output().unwrap();
    assert_eq!(out.status.code(), Some(42), "{out:?}");
}
#[test]
fn packet_and_nested_data_use_exact_shared_width_alignment_and_relocations() {
    let text = "struct PacketHeader{kind:u8,flags:u8,length:u16,id:u32}struct P{a:i8,b:i16,c:u8}static HEADER:PacketHeader=PacketHeader{kind:1,flags:255,length:4660,id:2309737967};static N:[P;2]=[P{a:-128,b:-32768,c:255},P{a:127,b:32767,c:42}];fn h()->&PacketHeader from HEADER{return &HEADER;}fn n()->&i16 from N[1].b{return &N[1].b;}";
    let source = Source::new("narrow object bytes", text);
    let p = lowering::lower(&check(&source).unwrap()).unwrap();
    let bytes = backend::cranelift::object(&p, &source, None).unwrap();
    let obj = object::File::parse(bytes.as_slice()).unwrap();
    for (id, alignment, want) in [
        (0, 4, &[1, 255, 0x34, 0x12, 0xef, 0xcd, 0xab, 0x89][..]),
        (1, 2, &[128, 0, 0, 128, 255, 0, 127, 0, 255, 127, 42, 0][..]),
    ] {
        let name = format!("__cernic_static_{id}");
        let sym = obj
            .symbols()
            .find(|s| s.name() == Ok(name.as_str()))
            .unwrap();
        let sec = obj.section_by_index(sym.section_index().unwrap()).unwrap();
        assert_eq!(sec.kind(), object::SectionKind::ReadOnlyData);
        assert!(sec.align() >= alignment);
        let start = (sym.address() - sec.address()) as usize;
        assert_eq!(&sec.data().unwrap()[start..start + want.len()], want);
    }
    assert!(
        obj.sections()
            .map(|s| s.relocations().count())
            .sum::<usize>()
            >= 2
    );
    run(&(text.to_string()
        + "fn main()->i32{let p:&PacketHeader=h();let v:&i16=n();if p.kind==1&&p.flags==255&&p.length==4660&&p.id==2309737967&&*v==32767{return 42;}return 0;}"));
}
#[test]
fn narrow_stores_preserve_adjacent_payloads_and_owned_aggregate_abi() {
    run(
        "copy struct P{a:u8,b:u8,c:u16,d:u8}fn relay(p:P)->P{return p;}fn update(p:&mut P)->unit{p.b=42;p.c=65535;return;}fn main()->i32{var p:P=relay(P{a:19,b:0,c:0,d:29});update(&mut p);var a:[u8;3]=[17,0,31];let i:u8=1;a[i]=42;let r:&mut u8=&mut a[0];*r=18;if p.a==19&&p.b==42&&p.c==65535&&p.d==29&&a[0]==18&&a[1]==42&&a[2]==31{return 42;}return 0;}",
    );
}
#[test]
fn narrow_arguments_results_borrows_and_full_width_widening() {
    for (ty, value, wide) in [
        ("i8", "-128", "i64"),
        ("u8", "255", "u64"),
        ("i16", "-32768", "i64"),
        ("u16", "65535", "u64"),
    ] {
        run(&format!(
            "fn id(x:{ty})->{ty}{{return x;}}fn borrow(x:&{ty})->&{ty} from x{{return x;}}fn main()->i32{{let x:{ty}=id({value});let r:&{ty}=borrow(&x);let w:{wide}=*r;if w=={value}{{return 42;}}return 0;}}"
        ));
    }
}

#[test]
fn adjacent_signed_and_halfword_stores_copy_snapshots_and_recursive_mixed_abi() {
    run(
        "copy struct P{a:i8,b:i8,c:u16,d:u16}fn relay(p:P)->P{return p;}fn step(n:u8,x:i16,y:u16,z:i8)->i32{if n==0{return i32.checked(x)+i32.checked(y)+i32.checked(z);}return step(n-1,x,y,z);}fn main()->i32{var p:P=P{a:-19,b:0,c:0,d:65535};let old:P=p;let moved:P=move p;p=relay(moved);let r:&mut P=&mut p;r.b=-42;r.c=4660;if p.a==-19&&p.b==-42&&p.c==4660&&p.d==65535&&old.b==0&&old.c==0&&step(8,-32768,65535,-128)==32639{return 42;}return 0;}",
    );
}
