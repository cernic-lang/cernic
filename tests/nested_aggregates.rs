use cernic::{check, lowering, source::Source};
const TYPES: &str = "struct Scene { rect: Rectangle, visible: bool } struct Rectangle { origin: Point, width: i32 } struct Point { x: i32, y: i32 }";
const INIT: &str = "var scene: Scene = Scene { rect: Rectangle { origin: Point { x: 20, y: 22 }, width: 100 }, visible: true };";
fn accepts(s: &str) {
    let c = check(&Source::new("nested", s)).unwrap_or_else(|e| panic!("{e:?}\n{s}"));
    lowering::lower(&c).unwrap_or_else(|e| panic!("{e}\n{s}"));
}
fn rejects(s: &str, reason: &str) {
    let e = check(&Source::new("nested", s)).unwrap_err();
    assert!(e.message.contains(reason), "{e:?}\n{s}");
    let directory = cernic::backend::TemporaryDirectory::new(&std::env::temp_dir()).unwrap();
    let path = directory.path().join("nested-invalid.cernic");
    std::fs::write(&path, s).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_cernic"))
        .arg("check")
        .arg(&path)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(reason),
        "{output:?}"
    );
}
#[test]
fn nested_construction_whole_ownership_and_primitive_access() {
    for body in [
        "return scene.rect.origin.x + scene.rect.origin.y;",
        "scene.rect.origin.x = 21; scene.rect.origin.y = 21; return scene.rect.origin.x + scene.rect.origin.y;",
        "let moved: Scene = move scene; return moved.rect.origin.x + moved.rect.origin.y;",
        "let p: Point = Point {x:20,y:22}; let r: Rectangle = Rectangle {width:1,origin:move p}; return r.origin.x+r.origin.y;",
    ] {
        accepts(&format!("{TYPES} fn main() -> i32 {{ {INIT} {body} }}"));
    }
    accepts(&format!(
        "{TYPES} fn take(p: Point) -> Rectangle {{return Rectangle {{origin:move p,width:0}};}} fn main()->i32 {{let r:Rectangle=take(Point{{x:20,y:22}});return r.origin.x+r.origin.y;}}"
    ));
    for (body, reason) in [
        ("let p: Point = scene.rect.origin; return 0;", "extraction"),
        ("let p: Point = move scene.rect.origin; return 0;", "whole"),
        ("drop scene.rect.origin; return 0;", "whole"),
        (
            "scene.rect.origin = Point {x:0,y:0}; return 0;",
            "aggregate-field replacement",
        ),
        ("return scene.rect.origin.x.bad;", "struct"),
        (
            "let moved: Scene = move scene; return scene.rect.origin.x;",
            "moved",
        ),
        (
            "drop scene; scene.rect.origin.x = 2; return 0;",
            "destroyed",
        ),
    ] {
        rejects(
            &format!("{TYPES} fn main()->i32 {{ {INIT} {body} }}"),
            reason,
        );
    }
    rejects(
        &format!("{TYPES} fn f()->unit {{var s:Scene;s.rect.origin.x=1;return;}}"),
        "uninitialized",
    );
    rejects(
        &format!("{TYPES} fn f(s:Scene)->unit {{s.rect.origin.x=1;return;}}"),
        "mutable owner",
    );
    rejects(
        &format!("{TYPES} drop Scene(self) {{ self.rect.origin.x = 1; }}"),
        "receiver",
    );
}
#[test]
fn nested_type_graphs_and_resource_limits() {
    for text in [
        "struct A {child:A}",
        "struct A {child:B} struct B {child:A}",
        "struct A {child:B} struct B {child:C} struct C {child:A}",
    ] {
        rejects(text, "recursive by-value");
    }
    rejects("struct A {r:&i32}", "reference fields");
    rejects("struct A {r:Missing}", "unknown");
    let mut deep = String::from("struct A0 {x:unit}");
    for n in 1..65 {
        deep += &format!("struct A{n} {{x:A{}}}", n - 1);
    }
    rejects(&deep, "depth resource limit");
    let mut wide = String::from("struct A0 {x:unit}");
    for n in 1..12 {
        wide += &format!("struct A{n} {{left:A{},right:A{}}}", n - 1, n - 1);
    }
    rejects(&wide, "resource limit");
    let mut valid = String::from("struct A0 {x:unit}");
    for n in 1..64 {
        valid += &format!("struct A{n} {{x:A{}}}", n - 1);
    }
    accepts(&valid);
    accepts("struct A {p:B} struct B{x:i32} fn f()->i32 {let a:A=A{p:B{x:42}};return a.p.x;}");
}

const HELPERS: &str = "fn pair(x:&mut i32,y:&mut i32)->unit {*x=20;*y=22;return;} fn update(y:&mut i32)->i32 {*y=20;return 22;} fn identity(x:&mut i32)->&mut i32 from x {return move x;} fn origin(s:&mut Scene)->&mut Point from s.rect.origin {return &mut s.rect.origin;} fn x(p:&Point)->&i32 from p.x {return &p.x;} fn nested_x(s:&Scene)->&i32 from s.rect.origin.x {return x(&s.rect.origin);} fn recursive(s:&mut Scene,n:i32)->&mut i32 from s.rect.origin.x {if n==0 {return &mut s.rect.origin.x;}return mutual(move s,n-1);} fn mutual(s:&mut Scene,n:i32)->&mut i32 from s.rect.origin.x {return recursive(move s,n);}";
#[test]
fn hierarchical_regions_calls_and_protection() {
    for body in [
        "let x:&mut i32=&mut scene.rect.origin.x;let y:&mut i32=&mut scene.rect.origin.y;*x=20;*y=22;return scene.rect.origin.x+scene.rect.origin.y;",
        "let p:&mut Point=&mut scene.rect.origin;let w:&mut i32=&mut scene.rect.width;p.x=20;*w=22;return p.x+*w;",
        "let parent:&mut Scene=&mut scene;let p:&mut Point=&mut parent.rect.origin;let x:&mut i32=&mut (*p).x;parent.rect.width=22;p.y=2;*x=20;return scene.rect.origin.x+scene.rect.width;",
        "let p:&Point=&scene.rect.origin;let x:&i32=&p.x;let copy:&i32=x;return *copy+p.y;",
        "pair(&mut scene.rect.origin.x,&mut scene.rect.origin.y);return scene.rect.origin.x+scene.rect.origin.y;",
        "let p:&mut Point=origin(&mut scene);let x:&mut i32=identity(&mut p.x);*x=20;p.y=22;return p.x+p.y;",
        "let r:&i32=nested_x(&scene);return *r+scene.rect.origin.y;",
        "let r:&mut i32=recursive(&mut scene,3);*r=42;return scene.rect.origin.x;",
        "scene.rect.origin.x=update(&mut scene.rect.origin.y);return scene.rect.origin.x+scene.rect.origin.y;",
        "let p:&mut Scene=&mut scene;p.rect.origin.x=update(&mut p.rect.origin.y);return p.rect.origin.x+p.rect.origin.y;",
        "var r:&i32=&scene.rect.origin.x;r=&scene.rect.origin.y;scene.rect.origin.x=20;return *r+scene.rect.origin.x;",
        "let r:&i32;if true {r=&scene.rect.origin.x;}else{r=&scene.rect.origin.y;}return *r;",
        "var i:i32=0;while i<2 {let x:&mut i32=recursive(&mut scene,1);*x=*x+1;i=i+1;continue;}return scene.rect.origin.x;",
    ] {
        accepts(&format!(
            "{TYPES} {HELPERS} fn main()->i32 {{ {INIT} {body} }}"
        ));
    }
    for (body, reason) in [
        (
            "let p:&mut Point=&mut scene.rect.origin;let x:&mut i32=&mut scene.rect.origin.x;return p.x+*x;",
            "conflicting access",
        ),
        (
            "let parent:&mut Scene=&mut scene;let p:&mut Point=&mut parent.rect.origin;let x:&i32=&p.x;return scene.rect.width+*x;",
            "conflicting access",
        ),
        (
            "let parent:&mut Scene=&mut scene;let p:&mut Point=&mut parent.rect.origin;let x:&mut i32=&mut p.x;p.x=1;return *x;",
            "conflicting access",
        ),
        (
            "let p:&mut Point=&mut scene.rect.origin;let x:&i32=&p.x;let moved:&mut Point=move p;return *x;",
            "parent reference",
        ),
        (
            "let x:&i32=&scene.rect.origin.x;drop scene;return *x;",
            "conflicting access",
        ),
        (
            "let x:&i32=&scene.rect.origin.x;let q:Scene=move scene;return *x;",
            "conflicting access",
        ),
        (
            "scene.rect.origin.x=update(identity(&mut scene.rect.origin.x));return 0;",
            "protected destination",
        ),
        (
            "scene.rect.origin.x=update(recursive(&mut scene,0));return 0;",
            "protected destination",
        ),
        (
            "let parent:&Scene=&scene;let p:&mut Point=&mut parent.rect.origin;return p.x;",
            "exclusive reference",
        ),
        (
            "let x:&i32;if true{x=&scene.rect.origin.x;}else{x=&scene.rect.origin.y;}scene.rect.origin.y=1;return *x;",
            "conflicting access",
        ),
        (
            "let n:i32=0;var saved:&i32=&n;loop {let local:Point=Point{x:0,y:0};if true {saved=&local.x;}else{return *saved;}}",
            "conflicting access",
        ),
    ] {
        rejects(
            &format!("{TYPES} {HELPERS} fn main()->i32 {{ {INIT} {body} }}"),
            reason,
        );
    }
}
#[test]
fn exact_nested_return_regions_and_relative_composition() {
    for f in [
        "fn f(s:&mut Scene)->&mut Point from s.rect.origin {return origin(move s);}",
        "fn f(s:&mut Scene)->&mut i32 from s.rect.origin.x {return identity(recursive(move s,0));}",
        "fn f(s:&mut Scene)->&i32 from s.rect.origin.x {{let p:&mut Point=&mut s.rect.origin;let x:&i32=&p.x;return x;}}",
        "fn f(s:&Scene)->&i32 from s.rect.origin.x {return x(&s.rect.origin);}",
    ] {
        accepts(&format!("{TYPES} {HELPERS} {f}"));
    }
    for (f, reason) in [
        (
            "fn f(s:&Scene)->&i32 from s.rect.origin.x {return &s.rect.origin.y;}",
            "declared origin",
        ),
        (
            "fn f(s:&Scene)->&Point from s.rect.origin {let p:Point=Point{x:0,y:0};return &p;}",
            "declared origin",
        ),
        (
            "fn f(s:&Scene,owned:Scene)->&i32 from s.rect.origin.x {return &owned.rect.origin.x;}",
            "declared origin",
        ),
        (
            "fn f(s:&Scene)->&Rectangle from s.rect.origin {loop{}}",
            "referent must match",
        ),
        (
            "fn f(s:&Scene)->&i32 from s.rect.origin.bad {loop{}}",
            "unknown return origin field",
        ),
        (
            "fn f(s:&Scene)->&mut Point from s.rect.origin {loop{}}",
            "exclusive access",
        ),
        (
            "fn f(s:&Scene)->&i32 from s.rect.origin.y {return nested_x(s);}",
            "declared origin",
        ),
    ] {
        rejects(&format!("{TYPES} {HELPERS} {f}"), reason);
    }
}
