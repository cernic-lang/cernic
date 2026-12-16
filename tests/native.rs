#![cfg(all(
    target_arch = "x86_64",
    any(
        all(target_os = "windows", target_env = "msvc"),
        all(target_os = "linux", target_env = "gnu")
    )
))]

use cernic::{
    backend::{self, TemporaryDirectory},
    source::Source,
};
use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

#[path = "support/process.rs"]
mod process;
use process::bounded;
#[cfg(target_os = "linux")]
use process::bounded_for;
#[cfg(target_os = "linux")]
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
#[test]
fn timeout_terminates_descendant_process() {
    let dir = directory();
    let pid_path = dir.path().join("child.pid");
    let working_dir = dir.path();
    let result = std::panic::catch_unwind(|| {
        // Capture only the path: Command is not unwind-safe on Linux.
        let mut command = Command::new("/bin/sh");
        command
            .current_dir(working_dir)
            .args(["-c", "sleep 60 & echo $! > child.pid; wait"]);
        bounded_for(command, Duration::from_secs(2))
    });
    let panic = result.expect_err("the process must time out");
    assert_eq!(
        panic.downcast_ref::<String>().map(String::as_str),
        Some("native process exceeded 2s timeout"),
        "only the expected timeout panic may satisfy this regression"
    );
    let pid = std::fs::read_to_string(pid_path).expect("descendant must have started");
    let status_path = format!("/proc/{}/status", pid.trim());
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match std::fs::read_to_string(&status_path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Ok(status)
                if status
                    .lines()
                    .any(|line| line.starts_with("State:") && line.contains("Z (zombie)")) =>
            {
                break;
            }
            _ if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            status => panic!("timed-out descendant is still running: {status:?}"),
        }
    }
}
fn directory() -> TemporaryDirectory {
    TemporaryDirectory::new(&std::env::temp_dir()).unwrap()
}
fn source_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/native")
        .join(name)
}
fn compile(path: &Path, directory: &Path) -> PathBuf {
    let source = Source::load(path).unwrap();
    let ir = cernic::lowering::lower(&cernic::check(&source).unwrap()).unwrap();
    let output = directory.join(if cfg!(windows) {
        "native program.exe"
    } else {
        "native program"
    });
    backend::build(&ir, &source, path, &output, false).unwrap_or_else(|e| {
        panic!("native compilation/linking unavailable or failed (not skipped): {e}")
    })
}
fn execute_text(text: &str) -> Output {
    let dir = directory();
    let path = dir.path().join("source with spaces.cernic");
    std::fs::write(&path, text).unwrap();
    bounded(Command::new(compile(&path, dir.path())))
}

#[test]
fn local_reference_storage_and_capabilities() {
    for (source, expected) in [
        (
            "fn main() -> i32 { let n: i32 = 42; let a: &i32 = &n; let b: &i32 = &n; return *a + *b; }",
            84,
        ),
        (
            "fn main() -> i32 { var n: i32 = 10; let r: &mut i32 = &mut n; *r = *r + 32; return n; }",
            42,
        ),
        (
            "fn main() -> i32 { let n: i32 = 42; let a: &i32 = &n; let b: &i32 = a; drop a; return *b; }",
            42,
        ),
        (
            "fn main() -> i32 { var n: i32 = 10; let a: &mut i32 = &mut n; let b: &mut i32 = move a; *b = 42; return n; }",
            42,
        ),
        (
            "fn unit() -> unit { return; } fn main() -> i32 { var n: unit = unit(); let a: &mut unit = &mut n; *a = unit(); let b: unit = *a; return 42; }",
            42,
        ),
        (
            "fn main() -> i32 { let a: i32 = 20; let b: i32 = 42; var r: &i32; r = &a; let old: i32 = *r; r = &b; return *r; }",
            42,
        ),
    ] {
        let output = execute_text(source);
        assert_eq!(
            output.status.code(),
            Some(expected),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn nonlexical_reference_paths_and_loops_execute() {
    for source in [
        "fn main() -> i32 { var n: i32 = 10; let r: &i32 = &n; let previous: i32 = *r; n = 32; return previous + n; }",
        "fn main() -> i32 { var n: i32 = 0; let r: &mut i32 = &mut n; while *r < 42 { *r = *r + 1; } return n; }",
        "fn choose(flag: bool) -> i32 { let a: i32 = 20; let b: i32 = 22; let r: &i32; if flag { r = &a; } else { r = &b; } return *r; } fn main() -> i32 { return choose(true) + choose(false); }",
        "fn main() -> i32 { var i: i32 = 0; var total: i32 = 0; while i < 3 { let n: i32 = 14; let r: &i32 = &n; total = total + *r; i = i + 1; continue; } return total; }",
    ] {
        assert_eq!(execute_text(source).status.code(), Some(42));
    }
}
fn expect_panic(output: Output, message: &str) {
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Cernic panic:"), "{stderr}");
    assert!(stderr.contains(message), "{stderr}");
    assert!(stderr.contains(".cernic:"), "{stderr}");
    #[cfg(windows)]
    assert_eq!(output.status.code().map(|c| c as u32), Some(0xE043434E));
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(output.status.signal(), Some(6)); // SIGABRT on Linux.
    }
}
fn cli(dir: &Path, args: &[&std::ffi::OsStr]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_cernic"));
    command.current_dir(dir).args(args);
    command
}

#[test]
fn native_programs_cover_calls_recursion_units_scopes_control_flow_and_integers() {
    for (name, code) in [
        ("basic.cernic", 42),
        ("unit.cernic", 0),
        ("control.cernic", 42),
        ("integers.cernic", 42),
        ("short_circuit.cernic", 42),
    ] {
        let dir = directory();
        let executable = compile(&source_path(name), dir.path());
        let output = bounded(Command::new(&executable));
        assert_eq!(
            output.status.code(),
            Some(code),
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stderr.is_empty(), "{name}");
        // Direct launch uses only the executable and system runtime, not cernic.
        let bytes = std::fs::read(executable).unwrap();
        assert!(if cfg!(windows) {
            bytes.starts_with(b"MZ")
        } else {
            bytes.starts_with(b"\x7fELF")
        });
    }
}

#[test]
fn native_overflow_underflow_zero_and_negation_checks_all_integer_widths() {
    for (ty, min, max, is_signed) in [
        ("i32", "-2147483648", "2147483647", true),
        ("i64", "-9223372036854775808", "9223372036854775807", true),
        ("u32", "0", "4294967295", false),
        ("u64", "0", "18446744073709551615", false),
    ] {
        for (op, a, b, message) in [
            ("+", max, "1", "addition overflow"),
            ("-", min, "1", "subtraction overflow"),
            ("*", max, "2", "multiplication overflow"),
            ("/", "42", "0", "division by zero"),
            ("%", "42", "0", "remainder by zero"),
        ] {
            let text = format!(
                "fn calculate(a: {ty}, b: {ty}) -> {ty} {{ return a {op} b; }} fn main() -> i32 {{ let result: {ty} = calculate({a}, {b}); return 0; }}"
            );
            expect_panic(execute_text(&text), message);
        }
        if is_signed {
            for (expression, message) in [
                ("a / b", "signed division overflow"),
                ("-a", "negation overflow"),
                ("a * b", "multiplication overflow"),
            ] {
                let text = format!(
                    "fn calculate(a: {ty}, b: {ty}) -> {ty} {{ return {expression}; }} fn main() -> i32 {{ let result: {ty} = calculate({min}, -1); return 0; }}"
                );
                expect_panic(execute_text(&text), message);
            }
            let text = format!(
                "fn remainder(a: {ty}, b: {ty}) -> {ty} {{ return a % b; }} fn main() -> i32 {{ if remainder({min}, -1) == 0 {{ return 42; }} return 1; }}"
            );
            assert_eq!(
                execute_text(&text).status.code(),
                Some(42),
                "MIN % -1 for {ty}"
            );
        }
    }
}

#[test]
fn intermediate_overflow_occurs_before_widening() {
    expect_panic(
        execute_text(
            "fn f(a: i32, b: i64) -> i64 { return (a + a) + b; } fn main() -> i32 { let value: i64 = f(2147483647, 0); return 0; }",
        ),
        "addition overflow",
    );
}

#[test]
fn required_short_circuit_paths_execute_and_arguments_keep_written_order() {
    for expression in [
        "true && dangerous()",
        "false || dangerous()",
        "true && (false || dangerous())",
    ] {
        let text = format!(
            "fn dangerous() -> bool {{ let x: i32 = 1; let zero: i32 = 0; let bad: i32 = x / zero; return true; }} fn main() -> i32 {{ let result: bool = {expression}; return 0; }}"
        );
        expect_panic(execute_text(&text), "division by zero");
    }
    let dir = directory();
    expect_panic(
        bounded(Command::new(compile(
            &source_path("argument_order.cernic"),
            dir.path(),
        ))),
        "division by zero",
    );
    // Erasing a unit ABI payload must not erase evaluation of its argument.
    expect_panic(
        execute_text(
            "fn dangerous() -> unit { let z: i32 = 0; let v: i32 = 1 / z; return; } fn sink(x: unit) -> i32 { return 42; } fn main() -> i32 { return sink(dangerous()); }",
        ),
        "division by zero",
    );
}

#[test]
fn build_cli_handles_default_names_spaces_object_only_and_run_status() {
    let dir = directory();
    let input = dir.path().join("hello world.v1.cernic");
    std::fs::write(&input, "fn main() -> i32 { return 42; }").unwrap();
    let output = bounded(cli(dir.path(), &["build".as_ref(), input.as_os_str()]));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let executable = dir.path().join(if cfg!(windows) {
        "hello world.v1.exe"
    } else {
        "hello world.v1"
    });
    assert_eq!(bounded(Command::new(&executable)).status.code(), Some(42));
    let explicit = dir.path().join("another program.exe");
    assert!(
        bounded(cli(
            dir.path(),
            &[
                "build".as_ref(),
                input.as_os_str(),
                "-o".as_ref(),
                explicit.as_os_str()
            ]
        ))
        .status
        .success()
    );
    let run = bounded(cli(dir.path(), &["run".as_ref(), input.as_os_str()]));
    assert_eq!(run.status.code(), Some(42));
    assert!(run.stdout.is_empty() && run.stderr.is_empty());
    for code in [1, 255, 256, -1] {
        std::fs::write(&input, format!("fn main() -> i32 {{ return {code}; }}")).unwrap();
        let result = bounded(cli(dir.path(), &["run".as_ref(), input.as_os_str()]));
        assert_eq!(
            result.status.code(),
            Some(if cfg!(windows) { code } else { code & 255 })
        );
        assert!(result.stderr.is_empty());
    }
    let panic_run = bounded(cli(
        dir.path(),
        &[
            "run".as_ref(),
            source_path("panic_division.cernic").as_os_str(),
        ],
    ));
    assert!(String::from_utf8_lossy(&panic_run.stderr).contains("Cernic panic: division by zero"));
    assert!(!panic_run.status.success());
    std::fs::write(&input, "fn helper() -> unit { return; }").unwrap();
    let object = bounded(cli(
        dir.path(),
        &[
            "build".as_ref(),
            input.as_os_str(),
            "--emit".as_ref(),
            "obj".as_ref(),
        ],
    ));
    assert!(
        object.status.success(),
        "{}",
        String::from_utf8_lossy(&object.stderr)
    );
    let object_path = dir
        .path()
        .join(format!("hello world.v1.{}", backend::object_suffix()));
    let bytes = std::fs::read(object_path).unwrap();
    assert!(if cfg!(windows) {
        bytes.starts_with(&[0x64, 0x86])
    } else {
        bytes.starts_with(b"\x7fELF")
    });
}

#[test]
fn source_errors_entry_errors_and_output_failures_do_not_publish_artifacts() {
    let dir = directory();
    let input = dir.path().join("input.cernic");
    let output = dir.path().join("old executable.exe");
    std::fs::write(&output, b"old artifact").unwrap();
    for text in [
        "fn helper() -> unit { return; }",
        "fn main(x: i32) -> i32 { return x; }",
        "fn main() -> bool { return true; }",
        "fn main() -> i32 { return missing; }",
    ] {
        std::fs::write(&input, text).unwrap();
        let result = bounded(cli(
            dir.path(),
            &[
                "build".as_ref(),
                input.as_os_str(),
                "-o".as_ref(),
                output.as_os_str(),
            ],
        ));
        assert!(!result.status.success());
        assert!(!result.stderr.is_empty());
        assert_eq!(std::fs::read(&output).unwrap(), b"old artifact");
    }
    let text = "fn main() -> i32 { return 42; }";
    std::fs::write(&input, text).unwrap();
    let alias = dir.path().join(".").join("input.cernic");
    let result = bounded(cli(
        dir.path(),
        &[
            "build".as_ref(),
            input.as_os_str(),
            "-o".as_ref(),
            alias.as_os_str(),
        ],
    ));
    assert!(String::from_utf8_lossy(&result.stderr).contains("replace the input"));
    assert_eq!(std::fs::read_to_string(&input).unwrap(), text);
    let missing = dir.path().join("absent").join("program.exe");
    assert!(
        !bounded(cli(
            dir.path(),
            &[
                "build".as_ref(),
                input.as_os_str(),
                "-o".as_ref(),
                missing.as_os_str()
            ]
        ))
        .status
        .success()
    );
    assert!(
        !bounded(cli(
            dir.path(),
            &["build".as_ref(), "absent.cernic".as_ref()]
        ))
        .status
        .success()
    );
    assert!(
        !bounded(cli(
            dir.path(),
            &["build".as_ref(), input.as_os_str(), "-o".as_ref()]
        ))
        .status
        .success()
    );
    let mut command = cli(
        dir.path(),
        &[
            "build".as_ref(),
            input.as_os_str(),
            "-o".as_ref(),
            output.as_os_str(),
        ],
    );
    command.env("CERNIC_LINKER", dir.path().join("nonexistent linker.exe"));
    let result = bounded(command);
    assert!(String::from_utf8_lossy(&result.stderr).contains("cannot invoke linker"));
    assert_eq!(std::fs::read(&output).unwrap(), b"old artifact");
    // A real executable with an incompatible CLI forces a nonzero linker exit.
    let mut command = cli(
        dir.path(),
        &[
            "build".as_ref(),
            input.as_os_str(),
            "-o".as_ref(),
            output.as_os_str(),
        ],
    );
    command.env("CERNIC_LINKER", env!("CARGO_BIN_EXE_cernic"));
    let result = bounded(command);
    assert!(String::from_utf8_lossy(&result.stderr).contains("linker"));
    assert!(!result.status.success());
    assert_eq!(std::fs::read(&output).unwrap(), b"old artifact");
    assert!(!std::fs::read_dir(dir.path()).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".cernic-")
    }));
}

#[test]
fn iterative_programs_execute_with_bounded_processes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (path, expected) in [
        ("examples/factorial.cernic", 120),
        ("examples/gcd.cernic", 21),
        ("examples/hello.cernic", 42),
        ("examples/maximum.cernic", 42),
        ("tests/fixtures/loops/sum.cernic", 55),
        ("tests/fixtures/loops/exits.cernic", 35),
        ("tests/fixtures/loops/fibonacci.cernic", 55),
        ("tests/fixtures/loops/continue.cernic", 25),
        ("tests/fixtures/loops/nested.cernic", 12),
        ("tests/fixtures/loops/mixed.cernic", 12),
        ("tests/fixtures/loops/scopes.cernic", 62),
        ("tests/fixtures/loops/conditions.cernic", 4),
        ("tests/fixtures/loops/unit_return.cernic", 42),
        ("tests/fixtures/loops/loop_continue.cernic", 9),
    ] {
        let dir = directory();
        let executable = compile(&root.join(path), dir.path());
        let output = bounded(Command::new(executable));
        assert_eq!(output.status.code(), Some(expected), "{path}: {output:?}");
        assert!(output.stderr.is_empty(), "{path}: {output:?}");
    }
}

#[test]
fn loop_arithmetic_panics_and_noncompleting_functions_compile() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/loops");
    let dir = directory();
    let executable = compile(&root.join("panic.cernic"), dir.path());
    expect_panic(bounded(Command::new(executable)), "addition overflow");
    // Deliberately compile but do not execute infinite programs.
    let dir = directory();
    assert!(compile(&root.join("infinite.cernic"), dir.path()).is_file());
}

#[test]
fn explicit_primitive_initialization_executes() {
    let dir = directory();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/initialization.cernic");
    let output = bounded(Command::new(compile(&path, dir.path())));
    assert_eq!(output.status.code(), Some(42), "{output:?}");
}

#[test]
fn primitive_struct_construction_calls_and_indirect_returns_execute() {
    let text = "struct Point { x: i32, y: i64, flag: bool, u: unit, } struct EmptyPayload { u: unit } fn unit() -> unit { return; } fn make() -> Point { return Point { y: 22, x: 20, flag: true, u: unit(), }; } fn total(p: Point, q: Point) -> i32 { if p.x + q.x != 40 || p.y + q.y != 44 || !p.flag { return 1; } return 42; } fn empty() -> EmptyPayload { return EmptyPayload { u: unit() }; } fn consume(p: EmptyPayload) -> unit { return p.u; } fn main() -> i32 { consume(empty()); return total(make(), make()); }";
    let output = execute_text(text);
    assert_eq!(output.status.code(), Some(42), "{output:?}");
}

#[test]
fn ownership_transfers_native_loops_reinitialization_and_argument_order() {
    let dir = directory();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/ownership.cernic");
    assert_eq!(
        bounded(Command::new(compile(&path, dir.path())))
            .status
            .code(),
        Some(42)
    );
    let text = "struct P { n: i64, yes: bool } fn take(a: i64, p: P, b: bool) -> i32 { if a != p.n || !b { return 99; } return 42; } fn main() -> i32 { var p: P = P { n: 0, yes: true }; var i: i32 = 0; while i < 4 { let old: P = move p; p = P { n: old.n + 1, yes: old.yes }; i = i + 1; } let n: i64 = p.n; return take(n, move p, true && (false || true)); }";
    assert_eq!(execute_text(text).status.code(), Some(42));
    let bad = "struct P { n: i32 } fn f(p: P, n: i32) -> i32 { return n; } fn main() -> i32 { let p: P = P { n: 42 }; return f(move p, p.n); }";
    assert!(cernic::check(&Source::new("order", bad)).is_err());
}

#[test]
fn aggregate_construction_order_widths_and_nominal_unit_ownership() {
    let text = "struct Mixed { signed: i64, unsigned: u64, small: u32, yes: bool, empty: unit } fn unit() -> unit { return; } fn make() -> Mixed { return Mixed { unsigned: 18446744073709551615, empty: unit(), yes: false || true, signed: -9223372036854775808, small: 4294967295 }; } fn main() -> i32 { let original: Mixed = make(); let p: Mixed = move original; if p.signed != -9223372036854775808 || p.unsigned != 18446744073709551615 || p.small != 4294967295 || !p.yes { return 1; } return 42; }";
    assert_eq!(execute_text(text).status.code(), Some(42));
    let text = "struct Pair { x: i32, y: i32 } fn first() -> i32 { return 1 / 0; } fn second() -> i32 { return 2147483647 + 1; } fn main() -> i32 { let p: Pair = Pair { y: first(), x: second() }; return p.x; }";
    expect_panic(execute_text(text), "division by zero");
}

#[test]
fn ownership_fixture_errors_are_rejected_by_check_cli() {
    for name in [
        "uninitialized",
        "implicit_move",
        "use_after_move",
        "immutable_reinitialization",
        "loop_move",
    ] {
        let dir = directory();
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/ownership")
            .join(format!("{name}.cernic"));
        let output = bounded(cli(dir.path(), &["check".as_ref(), path.as_os_str()]));
        assert!(!output.status.success(), "{name}");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains("Semantic"), "{name}: {error}");
        assert!(!error.contains("compiler implementation error"), "{error}");
    }
}

#[test]
fn protected_assignments_survive_short_circuit_rhs_and_loop_reentry() {
    let text = "fn main() -> i32 { var n: i32 = 0; var b: bool = false; while n < 4 { b = n < 2 || (n == 3 && true); let old: i32 = move n; n = old + 1; } if b { return 42; } return 1; }";
    assert_eq!(execute_text(text).status.code(), Some(42));
    let text = "struct P { value: bool } fn make(b: bool) -> P { return P { value: b }; } fn main() -> i32 { var p: P = make(false); p = make(true && (false || true)); if p.value { return 42; } return 1; }";
    assert_eq!(execute_text(text).status.code(), Some(42));
}

#[test]
fn borrowed_parameters_struct_layout_and_storage_transfers() {
    for text in [
        "fn read(r: &i32) -> i32 { return *r; } fn inc(r: &mut i32) -> unit { *r = *r + 1; return; } fn main() -> i32 { var n: i32 = 41; inc(&mut n); return read(&n); }",
        "fn sum(a: &i32, b: &i32) -> i32 { return *a + *b; } fn main() -> i32 { let n: i32 = 21; return sum(&n, &n); }",
        "fn recurse(r: &mut i32, n: i32) -> unit { if n == 0 { return; } *r = *r + 1; recurse(move r, n - 1); return; } fn main() -> i32 { var n: i32 = 0; recurse(&mut n, 42); return n; }",
        "struct P { x: i32, y: i32 } fn update(r: &mut P) -> unit { r.x = 20; r.y = 22; return; } fn sum(p: P) -> i32 { return p.x + p.y; } fn make() -> P { var p: P = P { x: 1, y: 2 }; update(&mut p); return move p; } fn main() -> i32 { return sum(make()); }",
        "struct P { a: bool, b: i64, u: unit, c: u32, d: u64, e: i32 } fn unit() -> unit { return; } fn change(r: &mut P) -> unit { r.a = true; r.b = -9223372036854775808; r.u = unit(); r.c = 4294967295; r.d = 18446744073709551615; r.e = 42; return; } fn main() -> i32 { var p: P = P { a: false, b: 0, u: unit(), c: 0, d: 0, e: 0 }; change(&mut p); let r: &P = &p; if !r.a || r.b != -9223372036854775808 || r.c != 4294967295 || r.d != 18446744073709551615 { return 1; } let u: unit = r.u; return p.e; }",
        "struct Empty { u: unit } fn unit() -> unit { return; } fn change(r: &mut Empty) -> unit { r.u = unit(); return; } fn main() -> i32 { var p: Empty = Empty { u: unit() }; change(&mut p); let q: Empty = move p; return 42; }",
    ] {
        assert_eq!(execute_text(text).status.code(), Some(42), "{text}");
    }
}

#[test]
fn reborrows_restore_parents_and_preserve_read_modify_write() {
    for text in [
        "fn main() -> i32 { var n: i32 = 10; let p: &mut i32 = &mut n; let c: &mut i32 = &mut *p; *c = 20; *p = 42; return n; }",
        "fn main() -> i32 { var n: i32 = 10; let p: &mut i32 = &mut n; let a: &i32 = &*p; let b: &i32 = &*p; let c: &i32 = &*a; let previous: i32 = *p + *b + *c; *p = previous + 12; return n; }",
        "fn inc(r: &mut i32) -> unit { *r = *r + 1; return; } fn main() -> i32 { var n: i32 = 0; let p: &mut i32 = &mut n; while *p < 41 { inc(&mut *p); } *p = *p + 1; return n; }",
        "fn read(r: &i32) -> i32 { return *r; } fn main() -> i32 { var n: i32 = 10; let p: &mut i32 = &mut n; *p = read(&*p) + 32; return n; }",
        "fn read(r: &i32) -> i32 { return *r; } fn main() -> i32 { var n: i32 = 10; n = read(&n) + 32; return n; }",
        "fn main() -> i32 { var b: bool = false; let p: &mut bool = &mut b; *p = *p || (true && true); if b { return 42; } return 1; }",
        "fn f(flag: bool) -> i32 { var a: i32 = 0; var b: i32 = 0; let p: &mut i32; if flag { p = &mut a; } else { p = &mut b; } let c: &mut i32 = &mut *p; *c = 21; return *p; } fn main() -> i32 { return f(true) + f(false); }",
    ] {
        assert_eq!(execute_text(text).status.code(), Some(42), "{text}");
    }
}

#[test]
fn borrowed_returns_execute_native_pointer_convention() {
    for source in [
        include_str!("../examples/borrowed_returns.cernic"),
        include_str!("../examples/returned_reborrows.cernic"),
        include_str!("fixtures/borrowing/returned_shared.cernic"),
        include_str!("fixtures/borrowing/returned_exclusive.cernic"),
        include_str!("fixtures/borrowing/returned_recursion.cernic"),
        include_str!("fixtures/borrowing/returned_struct.cernic"),
        "fn view(x: &mut i32) -> &i32 from x { return &*x; } fn main() -> i32 { var n: i32 = 10; let p: &mut i32 = &mut n; let c: &i32 = view(&mut *p); let old: i32 = *c; *p = 32; return old + n; }",
        "fn unit() -> unit { return; } struct Empty { u: unit } fn e(x: &mut Empty) -> &mut Empty from x { return move x; } fn u(x: &unit) -> &unit from x { return x; } fn main() -> i32 { let zero: unit = unit(); let r: &unit = u(&zero); let value: unit = *r; var empty: Empty = Empty { u: value }; let q: &mut Empty = e(&mut empty); q.u = unit(); return 42; }",
        "fn f(x: &mut u64) -> &mut u64 from x { return move x; } fn b(x: &bool) -> &bool from x { return x; } fn main() -> i32 { var n: u64 = 0; let r: &mut u64 = f(&mut n); *r = 18446744073709551615; let good: bool = n == 18446744073709551615; let result: &bool = b(&good); if *result { return 42; } return 0; }",
        "fn f(x: &mut i32) -> &mut i32 from x { return &mut *x; } fn main() -> i32 { var n: i32 = 0; let p: &mut i32 = &mut n; while *p < 42 { let c: &mut i32 = f(&mut *p); *c = *c + 1; } return n; }",
    ] {
        let output = execute_text(source);
        assert_eq!(output.status.code(), Some(42), "{source}\n{output:?}");
    }
    for flag in ["true", "false"] {
        let output = execute_text(&format!(
            "fn f(x: &i32, flag: bool) -> &i32 from x {{ if flag {{ {{ let c: &i32 = &*x; return c; }} }} return x; }} fn main() -> i32 {{ let a: i32 = 42; let b: i32 = 42; let r: &i32; if {flag} {{ r = f(&a, {flag}); }} else {{ r = f(&b, {flag}); }} return *r; }}"
        ));
        assert_eq!(output.status.code(), Some(42));
    }
}

#[test]
fn field_regions_projected_returns_and_protection_execute() {
    let declarations = "struct Point { x: i32, y: i32 } fn pair(x: &mut i32, y: &mut i32) -> unit { *x = 20; *y = 22; return; } fn update(y: &mut i32) -> i32 { *y = 20; return 22; } fn project(p: &mut Point) -> &mut i32 from p.x { return &mut p.x; } fn view(p: &Point) -> &i32 from p.x { return &p.x; } fn forward(p: &mut Point) -> &mut i32 from p.x { return project(move p); } fn recurse(p: &mut Point, n: i32) -> &mut i32 from p.x { if n == 0 { return &mut p.x; } return mutual(move p, n - 1); } fn mutual(p: &mut Point, n: i32) -> &mut i32 from p.x { return recurse(move p, n); }";
    for body in [
        "p.x = 20; p.y = 22; return p.x + p.y;",
        "let x: &i32 = &p.x; p.y = 22; return *x + p.y;",
        "let parent: &mut Point = &mut p; let x: &mut i32 = &mut parent.x; let y: &mut i32 = &mut (*parent).y; *x = 20; *y = 22; return p.x + p.y;",
        "let parent: &mut Point = &mut p; let x: &mut i32 = &mut parent.x; parent.y = 22; *x = 20; return p.x + p.y;",
        "pair(&mut p.x, &mut p.y); return p.x + p.y;",
        "let parent: &mut Point = &mut p; pair(&mut parent.x, &mut parent.y); return p.x + p.y;",
        "let x: &i32 = view(&p); return *x + 22;",
        "let x: &mut i32 = project(&mut p); *x = 42; return p.x;",
        "let x: &mut i32 = forward(&mut p); *x = 42; return p.x;",
        "let x: &mut i32 = recurse(&mut p, 3); *x = 42; return p.x;",
        "let x: &mut i32 = &mut p.x; let y: &mut i32 = &mut p.y; *x = 20; p.x = 21; *y = 21; return p.x + p.y;",
        "p.x = update(&mut p.y); return p.x + p.y;",
        "let parent: &mut Point = &mut p; parent.x = update(&mut parent.y); return p.x + p.y;",
        "var i: i32 = 0; while i < 2 { let x: &mut i32 = project(&mut p); *x = *x + 11; i = i + 1; } return p.x;",
    ] {
        let source = format!(
            "{declarations} fn main() -> i32 {{ var p: Point = Point {{ x: 20, y: 0 }}; {body} }}"
        );
        let output = execute_text(&source);
        assert_eq!(
            output.status.code(),
            Some(42),
            "{source}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    for source in [
        include_str!("../examples/field_borrowing.cernic"),
        include_str!("../examples/projected_returns.cernic"),
    ] {
        assert_eq!(execute_text(source).status.code(), Some(42));
    }
    // Exercise both runtime paths and a result selected between sibling fields.
    let output = execute_text(
        "struct Point { x: i32, y: i32 } fn f(flag: bool) -> i32 { var p: Point = Point { x: 20, y: 22 }; let r: &i32; if flag { r = &p.x; } else { r = &p.y; } let old: i32 = *r; p.x = 0; return old; } fn main() -> i32 { return f(true) + f(false); }",
    );
    assert_eq!(output.status.code(), Some(42));
}
#[test]
fn projected_layout_full_width_and_zero_sized_fields_execute() {
    let output = execute_text(
        "struct Mixed { a: unit, flag: bool, signed: i64, unsigned: u64, z: unit } fn unit() -> unit { return; } fn end(p: &mut Mixed) -> &mut unit from p.z { return &mut p.z; } fn wide(p: &mut Mixed) -> &mut i64 from p.signed { return &mut p.signed; } fn main() -> i32 { var p: Mixed = Mixed { a: unit(), flag: false, signed: 0, unsigned: 0, z: unit() }; p.signed = 4294967297; let r: &mut i64 = wide(&mut p); *r = *r + 4294967296; p.unsigned = 18446744073709551615; p.flag = true; let a: &mut unit = &mut p.a; let z: &mut unit = &mut p.z; *a = unit(); *z = unit(); let tail: &mut unit = end(&mut p); *tail = unit(); if p.signed == 8589934593 && p.unsigned == 18446744073709551615 && p.flag { return 42; } return 1; }",
    );
    assert_eq!(
        output.status.code(),
        Some(42),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = execute_text(
        "struct Empty { x: unit, y: unit } fn unit() -> unit { return; } fn field(p: &mut Empty) -> &mut unit from p.y { return &mut p.y; } fn main() -> i32 { var p: Empty = Empty { x: unit(), y: unit() }; let x: &mut unit = &mut p.x; let y: &mut unit = &mut p.y; *x = unit(); *y = unit(); let r: &mut unit = field(&mut p); *r = unit(); p.x = unit(); return 42; }",
    );
    assert_eq!(output.status.code(), Some(42));
}

#[test]
fn nested_values_regions_and_returns_execute() {
    let types = "struct Scene{rect:Rectangle,visible:bool} struct Rectangle{origin:Point,width:i32} struct Point{x:i32,y:i32} fn pair(x:&mut i32,y:&mut i32)->unit{*x=20;*y=22;return;} fn origin(s:&mut Scene)->&mut Point from s.rect.origin {return &mut s.rect.origin;} fn x(p:&Point)->&i32 from p.x{return &p.x;} fn view(s:&Scene)->&i32 from s.rect.origin.x {return x(&s.rect.origin);} fn update(x:&mut i32)->i32{*x=20;return 22;} fn recur(s:&mut Scene,n:i32)->&mut i32 from s.rect.origin.x {if n==0{return &mut s.rect.origin.x;}return mutual(move s,n-1);} fn mutual(s:&mut Scene,n:i32)->&mut i32 from s.rect.origin.x {return recur(move s,n);} fn transfer(s:Scene)->Scene{return move s;}";
    for body in [
        "return scene.rect.origin.x+scene.rect.origin.y;",
        "let moved:Scene=transfer(move scene);return moved.rect.origin.x+moved.rect.origin.y;",
        "scene.rect.origin.x=21;scene.rect.origin.y=21;return scene.rect.origin.x+scene.rect.origin.y;",
        "let x:&mut i32=&mut scene.rect.origin.x;let y:&mut i32=&mut scene.rect.origin.y;*x=20;*y=22;return scene.rect.origin.x+scene.rect.origin.y;",
        "let p:&mut Point=&mut scene.rect.origin;let w:&mut i32=&mut scene.rect.width;p.x=20;*w=22;return p.x+*w;",
        "let p:&mut Scene=&mut scene;let inner:&mut Point=&mut p.rect.origin;let x:&mut i32=&mut inner.x;p.rect.width=22;inner.y=0;*x=20;return scene.rect.origin.x+scene.rect.width;",
        "pair(&mut scene.rect.origin.x,&mut scene.rect.origin.y);return scene.rect.origin.x+scene.rect.origin.y;",
        "let p:&mut Point=origin(&mut scene);p.x=42;return p.x;",
        "let r:&i32=view(&scene);return *r+scene.rect.origin.y;",
        "let r:&mut i32=recur(&mut scene,3);*r=42;return scene.rect.origin.x;",
        "scene.rect.origin.x=update(&mut scene.rect.origin.y);return scene.rect.origin.x+scene.rect.origin.y;",
        "let p:&mut Scene=&mut scene;p.rect.origin.x=update(&mut p.rect.origin.y);return p.rect.origin.x+p.rect.origin.y;",
        "var i:i32=0;while i<2 {let r:&mut i32=recur(&mut scene,1);*r=*r+11;i=i+1;}return scene.rect.origin.x;",
    ] {
        let text = format!(
            "{types} fn main()->i32 {{var scene:Scene=Scene{{rect:Rectangle{{origin:Point{{x:20,y:22}},width:100}},visible:true}};{body}}}"
        );
        let output = execute_text(&text);
        assert_eq!(
            output.status.code(),
            Some(42),
            "{text}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    for text in [
        include_str!("../examples/nested_aggregates.cernic"),
        include_str!("../examples/nested_borrowing.cernic"),
    ] {
        assert_eq!(execute_text(text).status.code(), Some(42));
    }
    let text = "struct P{x:i32,y:i32} struct O{p:P} fn f(flag:bool)->i32{var o:O=O{p:P{x:20,y:22}};let r:&i32;if flag{r=&o.p.x;}else{r=&o.p.y;}let result:i32=*r;o.p.x=0;return result;} fn main()->i32{return f(true)+f(false);}";
    assert_eq!(execute_text(text).status.code(), Some(42));
}
#[test]
fn nested_recursive_layout_and_zero_payload_paths_execute() {
    let text = "struct Inner{flag:bool,signed:i64,zero:unit} struct Outer{tag:i32,inner:Inner,unsigned:u64,end:unit} struct Root{prefix:i32,outer:Outer} fn unit()->unit{return;} fn transfer(r:Root)->Root{return move r;} fn projected(r:&mut Root)->&mut Inner from r.outer.inner{return &mut r.outer.inner;} fn tail(r:&mut Root)->&mut unit from r.outer.inner.zero{return &mut r.outer.inner.zero;} fn main()->i32{var r:Root=Root{prefix:1,outer:Outer{tag:2,inner:Inner{flag:false,signed:0,zero:unit()},unsigned:0,end:unit()}};r.outer.inner.signed=4294967297;let p:&mut Inner=projected(&mut r);let n:&mut i64=&mut p.signed;*n=*n+4294967296;p.flag=true;r.outer.unsigned=18446744073709551615;let z:&mut unit=tail(&mut r);*z=unit();let result:Root=transfer(move r);if result.prefix==1 && result.outer.tag==2 && result.outer.inner.flag && result.outer.inner.signed==8589934593 && result.outer.unsigned==18446744073709551615{return 42;}return 1;}";
    assert_eq!(execute_text(text).status.code(), Some(42));
    let text = "struct E{a:unit,b:unit} struct Pair{left:E,right:E} struct Root{n:i64,p:Pair,tail:unit} fn unit()->unit{return;} fn right(r:&mut Root)->&mut E from r.p.right{return &mut r.p.right;} fn b(e:&mut E)->&mut unit from e.b{return &mut e.b;} fn main()->i32{var r:Root=Root{n:42,p:Pair{left:E{a:unit(),b:unit()},right:E{a:unit(),b:unit()}},tail:unit()};let left:&mut E=&mut r.p.left;let sibling:&mut E=&mut r.p.right;left.a=unit();sibling.b=unit();let z:&mut unit=b(right(&mut r));*z=unit();r.tail=unit();if r.n==42{return 42;}return 1;}";
    assert_eq!(execute_text(text).status.code(), Some(42));
}
#[test]
fn arrays_indexed_regions_and_owned_returns_execute() {
    let prefix = "struct P{x:i32,y:i32} struct O{points:[P;2],rows:[[i32;2];2]} fn update(x:&mut i32)->i32{*x=20;return 22;} fn pair(a:&mut i32,b:&mut i32)->unit{*a=20;*b=22;return;} fn row(o:&mut O)->&mut [i32;2] from o.rows[0]{return &mut o.rows[0];} fn first(a:&mut [i32;2])->&mut i32 from a[0]{return &mut a[0];} fn composed(o:&mut O)->&mut i32 from o.rows[0][0]{return first(row(move o));} fn recur(o:&mut O,n:i32)->&mut i32 from o.points[0].x{if n==0{return &mut o.points[0].x;}return other(move o,n-1);} fn other(o:&mut O,n:i32)->&mut i32 from o.points[0].x{return recur(move o,n);} fn transfer(a:[[i32;2];2])->[[i32;2];2]{return move a;}";
    for body in [
        "return o.points[0].x+o.points[0].y;",
        "let a:[[i32;2];2]=transfer([[10,12],[8,12]]);return a[0][0]+a[0][1]+a[1][0]+a[1][1];",
        "let a:[i32;2]=[20,22];let b:[i32;2]=move a;if a.len==2{return b[0]+b[1];}return 1;",
        "o.rows[0][0]=21;o.rows[0][1]=21;return o.rows[0][0]+o.rows[0][1];",
        "let a:&mut P=&mut o.points[0];let b:&mut P=&mut o.points[1];a.x=20;b.x=22;return a.x+b.x;",
        "let parent:&mut O=&mut o;let rows:&mut [[i32;2];2]=&mut parent.rows;let row:&mut [i32;2]=&mut rows[0];let x:&mut i32=&mut row[0];rows[1][0]=22;row[1]=20;*x=22;return rows[0][0]+rows[0][1];",
        "let a:&mut i32=&mut o.rows[0][0];let b:&mut i32=&mut o.rows[0][1];*a=20;o.rows[0][0]=21;*b=21;return o.rows[0][0]+o.rows[0][1];",
        "pair(&mut o.rows[0][0],&mut o.rows[1][0]);return o.rows[0][0]+o.rows[1][0];",
        "o.points[0].x=update(&mut o.points[1].x);return o.points[0].x+o.points[1].x;",
        "let p:&mut [P;2]=&mut o.points;p[0].x=update(&mut p[1].x);return p[0].x+p[1].x;",
        "let r:&mut i32=composed(&mut o);*r=42;return o.rows[0][0];",
        "let r:&mut i32=recur(&mut o,2);*r=42;return o.points[0].x;",
        "let p:&mut O=&mut o;let r:&mut i32=&mut (*p).rows[0][0];*r=42;return o.rows[0][0];",
    ] {
        let text = format!(
            "{prefix} fn main()->i32{{var o:O=O{{points:[P{{x:20,y:22}},P{{x:8,y:12}}],rows:[[20,22],[8,12]]}};{body}}}"
        );
        let output = execute_text(&text);
        assert_eq!(
            output.status.code(),
            Some(42),
            "{text}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    for text in [
        include_str!("../examples/fixed_arrays.cernic"),
        include_str!("../examples/indexed_borrowing.cernic"),
        "fn f(flag:bool)->i32{var a:[i32;2]=[20,22];let r:&i32;if flag{r=&a[0];}else{r=&a[1];}let n:i32=*r;a[0]=0;return n;} fn main()->i32{return f(true)+f(false);}",
    ] {
        assert_eq!(execute_text(text).status.code(), Some(42));
    }
}
#[test]
fn arrays_native_layout_stride_and_zero_component_transfers_execute() {
    for text in [
        "struct P{flag:bool,wide:i64,empty:[i64;0],unsigned:u64,end:unit} struct O{prefix:i32,items:[P;3],tail:[unit;3],after:i64} fn unit()->unit{return;} fn make()->P{return P{flag:false,wide:0,empty:[],unsigned:0,end:unit()};} fn select(o:&mut O)->&mut P from o.items[1]{return &mut o.items[1];} fn transfer(o:O)->O{return move o;} fn main()->i32{var o:O=O{prefix:1,items:[make(),make(),make()],tail:[unit(),unit(),unit()],after:9};o.items[0].wide=4294967297;let p:&mut P=select(&mut o);p.wide=8589934593;p.unsigned=18446744073709551615;p.flag=true;let r:&mut i64=&mut o.items[2].wide;*r=12884901889;let a:&mut unit=&mut o.tail[0];let b:&mut unit=&mut o.tail[2];*a=unit();*b=unit();let result:O=transfer(move o);if result.prefix==1 && result.after==9 && result.items[0].wide==4294967297 && result.items[1].wide==8589934593 && result.items[2].wide==12884901889 && result.items[1].unsigned==18446744073709551615 && result.items[1].flag{return 42;}return 1;}",
        "fn empty(a:[i64;0])->[i64;0]{return move a;} fn reference(a:&mut [i64;0])->&mut [i64;0] from a{return move a;} fn row(a:&mut [[i64;0];3])->&mut [i64;0] from a[2]{return &mut a[2];} fn main()->i32{let initial:[i64;0]=empty([]);var a:[[i64;0];3]=[move initial,empty([]),[]];let x:&mut [i64;0]=&mut a[0];let y:&mut [i64;0]=&mut a[1];if x.len==0 && y.len==0{let z:&mut [i64;0]=reference(row(&mut a));if z.len==0 && a.len==3{return 42;}}return 1;}",
        "fn main()->i32{let a:[i32;42];var b:[i32;2]=[1,2];let r:&mut [i32;2]=&mut b;drop b;if a.len==42 && r.len==2{return 42;}return 1;}",
    ] {
        let output = execute_text(text);
        assert_eq!(
            output.status.code(),
            Some(42),
            "{text}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn structural_copy_native_values_and_borrowed_regions() {
    for text in [
        "fn main()->i32{var a:[i32;2]=[20,22];var b:[i32;2]=a;b[0]=100;return a[0]+b[1];}",
        "copy struct P{x:i32,y:i32} struct C{p:P,rows:[[i32;2];2]} fn main()->i32{let c:C=C{p:P{x:20,y:22},rows:[[1,2],[20,22]]};let p:P=c.p;var row:[i32;2]=c.rows[1];row[0]=0;return p.x+c.rows[1][1];}",
        "fn copy(a:[i32;2])->[i32;2]{return a;} fn main()->i32{var a:[i32;2];a=[20,22];a=a;let b:[i32;2]=copy(a);let c:[i32;2]=move a;a=c;drop c;return a[0]+b[1];}",
        "fn duplicate(a:&[i32;2])->[i32;2]{return *a;} fn main()->i32{var a:[i32;2]=[20,22];var b:[i32;2]=duplicate(&a);let x:&mut i32=&mut a[0];let y:&mut i32=&mut b[0];*x=10;*y=20;return b[0]+a[1];}",
        "fn row(a:&mut [[i32;2];2])->&mut [i32;2] from a[1]{return &mut a[1];} fn main()->i32{var a:[[i32;2];2]=[[1,2],[0,22]];let r:&mut [i32;2]=row(&mut a);r[0]=20;let b:[i32;2]=*r;r[0]=0;return b[0]+b[1];}",
        "fn main()->i32{var a:[[i32;2];2]=[[20,22],[0,0]];let p:&mut [[i32;2];2]=&mut a;let r:&mut [i32;2]=&mut p[1];let b:[i32;2]=p[0];r[0]=9;return b[0]+b[1];}",
        "fn f(flag:bool)->i32{var a:[[i32;2];2]=[[20,22],[22,20]];let r:&[i32;2];if flag{r=&a[0];}else{r=&a[1];}let b:[i32;2]=*r;drop a;return b[0]+b[1];} fn main()->i32{if f(true)==42&&f(false)==42{return 42;}return 1;}",
        "fn unit()->unit{return;} copy struct U{a:unit,b:[i32;0]} fn empty(a:[U;2])->[U;2]{return a;} fn main()->i32{let u:U=U{a:unit(),b:[]};let a:[U;2]=[u,u];let b:[U;2]=empty(a);let c:U=b[1];drop a;drop c;var z:[i32;0]=[];let r:&mut [i32;0]=&mut z;let q:[i32;0]=*r;drop z;let w:[i32;0]=q;return 42;}",
    ] {
        assert_eq!(execute_text(text).status.code(), Some(42), "{text}");
    }
}
#[test]
fn structural_copy_native_snapshots_and_padded_relative_paths() {
    for text in [
        "fn change(a:&mut [i32;2])->i32{a[0]=99;return 0;} fn sum(a:[i32;2],n:i32)->i32{return a[0]+a[1];} fn main()->i32{var a:[i32;2]=[20,22];return sum(a,change(&mut a));}",
        "fn change(a:&mut [i32;2])->[i32;2]{a[0]=99;return [1,2];} fn main()->i32{var a:[i32;2]=[20,22];let b:[[i32;2];2]=[a,change(&mut a)];return b[0][0]+b[0][1];}",
        "struct C{a:[i32;2],b:bool} fn change(a:&mut [i32;2])->bool{a[0]=99;return true;} fn main()->i32{var a:[i32;2]=[20,22];let c:C=C{a:a,b:false||change(&mut a)};return c.a[0]+c.a[1];}",
        "fn change(a:&mut [i32;2])->bool{a[0]=99;return true;} fn sum(a:[i32;2],b:bool)->i32{return a[0]+a[1];} fn main()->i32{var a:[i32;2]=[20,22];return sum(a,false||change(&mut a));}",
        "fn unit()->unit{return;} copy struct P{b:bool,x:i64,z:[i32;0],y:u64,u:unit} struct C{prefix:i32,a:[P;3]} fn main()->i32{let p:P=P{b:true,x:5000000000,z:[],y:18446744073709551615,u:unit()};var c:C=C{prefix:7,a:[p,p,p]};let view:&mut [P;3]=&mut c.a;view[1].x=-5000000000;let q:P=view[1];let shared:&[P;3]=&*view;let a:[P;3]=*shared;var b:[P;3]=a;let r:&mut i64=&mut b[1].x;*r=7;if q.x==-5000000000&&q.y==18446744073709551615&&q.b&&a[1].x==-5000000000&&a[2].x==5000000000&&b[1].x==7&&c.a[0].x==5000000000{return 42;}return 1;}",
    ] {
        assert_eq!(execute_text(text).status.code(), Some(42), "{text}");
    }
}

#[test]
fn required_constants_match_native_typed_arithmetic() {
    // Corresponds to the evaluator's explicit typed-intermediate fixtures.
    for (from, to, literal, expected) in [
        ("i32", "i64", "2147483647", "2147483648"),
        ("u32", "i64", "4294967295", "4294967296"),
        ("u32", "u64", "4294967295", "4294967296"),
    ] {
        assert_eq!(execute_text(&format!("fn add(a:{from},b:{to})->{to}{{return a+b;}} fn main()->i32{{if add({literal},1)=={expected}{{return 42;}}return 1;}}")).status.code(),Some(42));
    }

    use cernic::{
        ast::StatementKind,
        const_eval::{Budget, ConstValue, evaluate},
        semantic::Type,
    };
    let eval = |expression: &str, ty: Type| {
        let ast = cernic::parser::parse(&format!("fn f()->{ty}{{return {expression};}}")).unwrap();
        let StatementKind::Return(Some(e)) = &ast.functions[0].body[0].kind else {
            panic!()
        };
        evaluate(e, Some(ty), &mut Budget::default())
    };
    for (ty, min, max) in [
        (Type::I32, "-2147483648", "2147483647"),
        (Type::I64, "-9223372036854775808", "9223372036854775807"),
        (Type::U32, "0", "4294967295"),
        (Type::U64, "0", "18446744073709551615"),
    ] {
        for expression in [
            "7+3".into(),
            "7-3".into(),
            "7*3".into(),
            "7/3".into(),
            "7%3".into(),
            format!("{max}-1"),
        ] {
            let expected = match eval(&expression, ty).unwrap() {
                ConstValue::I32(n) => n.to_string(),
                ConstValue::I64(n) => n.to_string(),
                ConstValue::U32(n) => n.to_string(),
                ConstValue::U64(n) => n.to_string(),
                _ => panic!(),
            };
            let text = format!(
                "fn main()->i32{{let x:{ty}={expression};if x=={expected}{{return 42;}}return 1;}}"
            );
            assert_eq!(
                execute_text(&text).status.code(),
                Some(42),
                "{ty}: {expression}"
            );
        }
        for (expression, message) in [
            (format!("{max}+1"), "addition overflow"),
            (format!("{min}-1"), "subtraction overflow"),
            (format!("{max}*2"), "multiplication overflow"),
            ("42/0".into(), "division by zero"),
            ("42%0".into(), "remainder by zero"),
        ] {
            assert!(eval(&expression, ty).unwrap_err().message.contains(message));
            expect_panic(
                execute_text(&format!(
                    "fn main()->i32{{let x:{ty}={expression};return 0;}}"
                )),
                message,
            );
        }
        if matches!(ty, Type::I32 | Type::I64) {
            for (expression, expected) in [
                (format!("{min}%-1"), "0"),
                ("-7/3".into(), "-2"),
                ("-7%3".into(), "-1"),
            ] {
                let n = eval(&expression, ty).unwrap();
                assert_eq!(
                    match n {
                        ConstValue::I32(n) => n.to_string(),
                        ConstValue::I64(n) => n.to_string(),
                        _ => panic!(),
                    },
                    expected
                );
                assert_eq!(execute_text(&format!("fn main()->i32{{let x:{ty}={expression};if x=={expected}{{return 42;}}return 1;}}")).status.code(), Some(42));
            }
            for (expression, message) in [
                (format!("{min}/-1"), "signed division overflow"),
                (format!("-({min})"), "negation overflow"),
            ] {
                assert!(eval(&expression, ty).unwrap_err().message.contains(message));
                expect_panic(
                    execute_text(&format!(
                        "fn main()->i32{{let x:{ty}={expression};return 0;}}"
                    )),
                    message,
                );
            }
        }
    }
    for (expression, expected) in [
        ("false && (1/0==0)", false),
        ("true || (1/0==0)", true),
        ("!(7<3) && (7>=7) && (7!=3)", true),
    ] {
        assert_eq!(
            eval(expression, Type::Bool).unwrap(),
            ConstValue::Bool(expected)
        );
        assert_eq!(
            execute_text(&format!(
                "fn main()->i32{{if ({expression})=={expected}{{return 42;}}return 1;}}"
            ))
            .status
            .code(),
            Some(42)
        );
    }
}

#[test]
fn evaluated_shape_and_projection_examples_execute() {
    for text in [
        include_str!("../examples/constant_arrays.cernic"),
        include_str!("../examples/constant_projections.cernic"),
    ] {
        let out = execute_text(text);
        assert_eq!(out.status.code(), Some(42), "{out:?}");
    }
}

#[test]
fn named_constants_and_strict_bitwise_operations_match_native_full_width_results() {
    use cernic::const_eval::ConstValue;
    for (ty, min, max) in [
        ("i32", i128::from(i32::MIN), i128::from(i32::MAX)),
        ("i64", i128::from(i64::MIN), i128::from(i64::MAX)),
        ("u32", 0, i128::from(u32::MAX)),
        ("u64", 0, i128::from(u64::MAX)),
    ] {
        for (a, b) in [
            (0, 0),
            (max, 0),
            (max, max),
            (min, max),
            (12, 10),
            (1431655765, 715827882),
        ] {
            for op in ["&", "|", "^", "~"] {
                let n = match op {
                    "&" => a & b,
                    "|" => a | b,
                    "^" => a ^ b,
                    _ => !a,
                };
                let expected = match ty {
                    "i32" => i128::from(n as i32),
                    "i64" => i128::from(n as i64),
                    "u32" => i128::from(n as u32),
                    _ => i128::from(n as u64),
                };
                let constant = if op == "~" {
                    "~A".to_string()
                } else {
                    format!("A{op}B")
                };
                let runtime = if op == "~" {
                    "~a".to_string()
                } else {
                    format!("a{op}b")
                };
                let text = format!(
                    "const A:{ty}={a};const B:{ty}={b};const E:{ty}={constant};const_assert(E=={expected});fn compute(a:{ty},b:{ty})->{ty}{{return {runtime};}}fn main()->i32{{if compute(A,B)=={expected}{{return 42;}}return 1;}}"
                );
                let checked = cernic::check(&Source::new("parity", &text)).unwrap();
                let actual = match checked.constants[2].value {
                    ConstValue::I32(n) => i128::from(n),
                    ConstValue::I64(n) => i128::from(n),
                    ConstValue::U32(n) => i128::from(n),
                    ConstValue::U64(n) => i128::from(n),
                    _ => panic!(),
                };
                assert_eq!(actual, expected, "{ty}: {constant}");
                assert_eq!(execute_text(&text).status.code(), Some(42), "{text}");
            }
        }
    }
}
#[test]
fn named_values_shadowing_loans_and_eager_bitwise_order_execute() {
    for text in [
        include_str!("../examples/named_constants.cernic"),
        "const VALUE:i32=10;fn f()->i32{let VALUE:i32=VALUE+1;return VALUE;}fn main()->i32{if f()==11{return 42;}return 1;}",
        "const N:i32=2;const I:i32=0;const J:u32=1;copy struct P{x:i32}fn get(a:&mut [P;N])->&mut i32 from a[J].x{return &mut a[1].x;}fn main()->i32{var a:[P;N]=[P{x:20},P{x:0}];let r:&mut i32=get(&mut a);*r=22;let b:[P;2]=a;return b[I].x+b[J].x;}",
        "const N:i32=42;struct P{x:i32}fn pass(x:i32)->i32{return x;}fn main()->i32{let p:P=P{x:pass(N)};var n:i32=0;n=N;if n==N{return p.x;}return 0;}",
        "fn mark(s:&mut i32,n:i32,v:i32)->i32{*s=*s*10+n;return v;}fn yes(s:&mut i32)->bool{*s=*s*10+2;return true;}fn select(b:bool)->i32{if b{return 10;}return 0;}fn main()->i32{var s:i32=0;let v:i32=mark(&mut s,1,12)&select(false||yes(&mut s));if s==12&&v==8{return 42;}return 1;}",
    ] {
        assert_eq!(execute_text(text).status.code(), Some(42), "{text}");
    }
    for op in ["&", "|", "^"] {
        let text = format!(
            "fn mark(s:&mut i32,n:i32)->i32{{*s=*s*10+n;return 0;}}fn main()->i32{{var s:i32=0;let v:i32=mark(&mut s,1){op}mark(&mut s,2);if s==12{{return 42;}}return 1;}}"
        );
        assert_eq!(execute_text(&text).status.code(), Some(42));
        expect_panic(
            execute_text(&format!(
                "fn fail()->i32{{return 1/0;}}fn main()->i32{{return 0{op}fail();}}"
            )),
            "division by zero",
        );
    }
    assert_eq!(execute_text("const M:u32=15;const R:u64=M|16;fn f(a:u32)->u64{return a|16;}fn main()->i32{if f(M)==R{return 42;}return 1;}").status.code(),Some(42));
}

#[test]
fn aggregate_constants_materialize_independent_native_owners() {
    for text in [
        include_str!("../examples/aggregate_constants.cernic"),
        "struct P{x:i32}const O:P=P{x:20};fn make()->P{return O;}fn take(p:P)->i32{return p.x;}fn main()->i32{var a:P=O;var b:P=make();let p:&mut i32=&mut a.x;let q:&mut i32=&mut b.x;*p=42;*q=22;let c:P=move a;drop b;let d:P=O;if c.x==42&&d.x==20&&take(O)==20{return 42;}return 0;}",
        "struct P{x:i32}struct L{a:P,b:[P;2]}const V:L=L{a:P{x:10},b:[P{x:20},P{x:22}]};fn make()->P{return V.b[1];}fn main()->i32{var a:P=V.b[1];let b:P=make();a.x=1;var l:L=V;l=V;let n:i32=b.x+l.b[0].x;drop l;let c:L=V;if c.b[1].x==22&&a.x==1{return n;}return 0;}",
        "struct W{a:u64,b:i64,c:u32}const V:W=W{a:18446744073709551615,b:-9223372036854775808,c:4294967295};fn make()->W{return V;}fn main()->i32{let x:W=make();if x.a==18446744073709551615&&x.b==-9223372036854775808&&x.c==4294967295{return 42;}return 0;}",
        "const U:unit=();struct Z{u:unit}const Z0:Z=Z{u:()};fn id(u:unit)->unit{return u;}fn make()->Z{return Z0;}fn main()->i32{let z:Z=make();let u:unit=id(z.u);let a:[unit;3]=[U;3];drop a;return 42;}",
        "const I:[u32;2]=[0,1];fn get(a:&mut [i32;2])->&mut i32 from a[I[1]]{return &mut a[1];}fn main()->i32{var a:[i32;2]=[20,0];let r:&mut i32=get(&mut a);*r=22;return a[0]+a[1];}",
    ] {
        assert_eq!(execute_text(text).status.code(), Some(42), "{text}");
    }
}
#[test]
fn array_repetition_native_execution_is_zero_or_exactly_once() {
    for text in [
        "fn mark(s:&mut i32)->i32{*s=*s+1;return 14;}fn main()->i32{var s:i32=0;let a:[i32;3]=[mark(&mut s);3];if s==1{return a[0]+a[1]+a[2];}return 0;}",
        "fn mark(s:&mut i32)->i32{*s=*s+1;return 42;}fn main()->i32{var s:i32=0;let a:[i32;1]=[mark(&mut s);1];if s==1{return a[0];}return 0;}",
        "fn fail()->i32{return 1/0;}fn main()->i32{let a:[i32;0]=[fail();0];return 42;}",
        "fn consume(x:i32)->i32{return x;}fn main()->i32{let x:i32=42;let a:[i32;0]=[consume(move x);0];return x;}",
        "fn mark(s:&mut i32)->bool{*s=*s+1;return true;}fn value(b:bool)->i32{if b{return 21;}return 0;}fn main()->i32{var s:i32=0;let a:[i32;2]=[value(false||mark(&mut s));2];if s==1{return a[0]+a[1];}return 0;}",
        "copy struct P{x:i32}fn make(s:&mut i32)->P{*s=*s+1;return P{x:21};}fn main()->i32{var s:i32=0;var a:[P;2]=[make(&mut s);2];a[0].x=1;if s==1&&a[1].x==21{return 42;}return 0;}",
        "fn mark(s:&mut i32)->i32{*s=*s+1;return 7;}fn main()->i32{var s:i32=0;let a:[[i32;3];2]=[[mark(&mut s);3];2];if s==1{return a[0][0]+a[0][1]+a[0][2]+a[1][0]+a[1][1]+a[1][2];}return 0;}",
        "fn take(a:[i32;0])->i32{return 42;}fn mark(s:&mut i32)->i32{*s=0;return 1;}fn main()->i32{var x:i32=20;var y:i32=7;x=take([mark(&mut y);0]);if y==7{return x;}return 0;}",
    ] {
        assert_eq!(execute_text(text).status.code(), Some(42), "{text}");
    }
    expect_panic(
        execute_text(
            "fn fail()->i32{return 1/0;}fn main()->i32{let a:[i32;1]=[fail();1];return a[0];}",
        ),
        "division by zero",
    );
}
