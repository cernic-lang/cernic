use std::{
    path::PathBuf,
    process::{Command, Output},
};

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cernic"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn successful_commands() {
    for args in [
        vec!["check", "examples/hello.cernic"],
        vec!["check", "examples/destruction.cernic"],
        vec!["check", "examples/cleanup.cernic"],
        vec!["ir", "examples/destruction.cernic"],
        vec!["check", "examples/borrowing.cernic"],
        vec!["ir", "examples/borrowing.cernic"],
        vec!["check", "examples/reborrowing.cernic"],
        vec!["ir", "examples/reborrowing.cernic"],
        vec!["tokens", "examples/reborrowing.cernic"],
        vec!["ast", "examples/reborrowing.cernic"],
        vec!["tokens", "examples/hello.cernic"],
        vec!["ast", "examples/hello.cernic"],
        vec!["ir", "examples/hello.cernic"],
        vec!["ir", "examples/maximum.cernic"],
        vec!["--version"],
        vec!["--help"],
    ] {
        let output = cli(&args);
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stderr.is_empty());
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(!stdout.is_empty());
        match args[0] {
            "tokens" => {
                assert!(stdout.contains("Fn 0..2"));
                assert!(stdout.contains("Eof"));
            }
            "ast" => assert!(stdout.contains("Function")),
            "ir" => {
                assert!(stdout.contains("bb0:"));
                assert!(stdout.contains("return %"));
            }
            "--version" => assert!(stdout.contains(env!("CARGO_PKG_VERSION"))),
            "--help" => assert!(stdout.contains("Usage:")),
            _ => {}
        }
    }
}

#[test]
fn borrowed_return_commands_expose_contracts_and_reject_invalid_source() {
    for example in [
        "examples/borrowed_returns.cernic",
        "examples/returned_reborrows.cernic",
    ] {
        for command in ["check", "tokens", "ast", "ir"] {
            let output = cli(&[command, example]);
            assert!(output.status.success(), "{output:?}");
            let text = String::from_utf8(output.stdout).unwrap();
            if command == "ast" {
                assert!(text.contains("return_origin: Some"));
            }
            if command == "ir" {
                assert!(text.contains("from arg0"));
            }
        }
    }
    for (name, reason) in [
        ("return_missing_origin", "explicit 'from'"),
        ("return_local", "local place"),
        ("return_wrong_input", "parameter #1 ('second')"),
        ("return_escalation", "exclusive access"),
        ("return_destroyed_origin", "conflicting access"),
    ] {
        let path = format!("tests/fixtures/borrowing/{name}.cernic");
        let output = cli(&["check", &path]);
        assert_eq!(output.status.code(), Some(1));
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(text.contains(reason), "{text}");
        assert!(text.contains(".cernic:"), "{text}");
        assert!(!text.contains("compiler implementation error"));
    }
}

#[test]
fn invalid_source_usage_and_loading_fail_on_stderr() {
    for args in [
        vec!["check", "tests/fixtures/invalid/initializer.cernic"],
        vec![
            "check",
            "tests/fixtures/destruction/drop_before_initialization.cernic",
        ],
        vec!["check", "tests/fixtures/destruction/receiver_move.cernic"],
        vec!["check", "tests/fixtures/borrowing/conflict.cernic"],
        vec!["tokens", "tests/fixtures/invalid/comment.cernic"],
        vec!["ast", "tests/fixtures/invalid/eof.cernic"],
        vec!["ir", "tests/fixtures/invalid/return_path.cernic"],
        vec!["ir", "tests/fixtures/invalid/condition_type.cernic"],
        vec!["check", "tests/fixtures/does-not-exist.cernic"],
        vec![],
        vec!["build", "examples/hello.cernic", "--emit", "bad"],
        vec!["run", "examples/hello.cernic", "extra"],
        vec!["check"],
        vec!["--version", "extra"],
        vec!["--help", "extra"],
        vec!["check", "examples/hello.cernic", "extra"],
    ] {
        let output = cli(&args);
        assert!(!output.status.success(), "{args:?}");
        assert!(!output.stderr.is_empty(), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
    }
    let output = cli(&["check", "tests/fixtures/invalid/initializer.cernic"]);
    assert!(String::from_utf8_lossy(&output.stderr).contains(":2:22"));
}

#[test]
fn invalid_utf8_is_a_loading_error_without_panic() {
    let path: PathBuf =
        std::env::temp_dir().join(format!("cernic-invalid-utf8-{}.cernic", std::process::id()));
    std::fs::write(&path, [0xff, 0xfe]).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cernic"))
        .arg("check")
        .arg(&path)
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("cannot load"), "{stderr}");
    assert!(!stderr.contains("panicked"));
}

#[test]
fn ast_does_not_require_semantic_validity() {
    assert!(
        cli(&["ast", "tests/fixtures/invalid/undefined.cernic"])
            .status
            .success()
    );
}

#[test]
fn check_reports_destruction_errors_as_source_diagnostics() {
    for name in [
        "drop_before_initialization",
        "drop_after_move",
        "repeated_drop",
        "immutable_after_drop",
        "receiver_move",
    ] {
        let path = format!("tests/fixtures/destruction/{name}.cernic");
        let output = cli(&["check", &path]);
        assert!(!output.status.success());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(".cernic:"), "{error}");
        assert!(!error.contains("compiler implementation error"), "{error}");
    }
}
