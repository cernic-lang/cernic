use cernic::{backend, lexer, parser, source::Source};
use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
};

const HELP: &str = "Cernic compiler\n\nUsage: cernic <check|tokens|ast|ir> <file.cernic>\n       cernic build <file.cernic> [-o output] [--emit obj]\n       cernic run <file.cernic>\n       cernic --version\n       cernic --help\n\ncheck   Validate source (no main required)\ntokens  Display tokens and spans\nast     Display parsed syntax\nir      Display validated typed IR\nbuild   Generate a host-native executable or object\nrun     Build temporarily and execute; propagate program status\n";

fn checked_ir(source: &Source) -> Result<cernic::ir::ValidatedProgram, String> {
    let checked = cernic::check(source).map_err(|d| d.render(source))?;
    cernic::lowering::lower(&checked).map_err(|e| format!("compiler implementation error: {e}"))
}
fn program_status(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        #[cfg(windows)]
        match code as u32 {
            0xE043434E => eprintln!(
                "program terminated with Cernic panic status 0xE043434E; see the runtime diagnostic"
            ),
            0xC0000005 | 0xC000001D | 0xC0000094 | 0xC0000095 | 0xC00000FD | 0xC0000409 => {
                eprintln!(
                    "program terminated abnormally (Windows status 0x{:08X})",
                    code as u32
                );
            }
            _ => {}
        }
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            eprintln!("program terminated by signal {signal}");
            return 128 + signal;
        }
    }
    eprintln!("program terminated abnormally: {status}");
    1
}
fn run(args: Vec<OsString>) -> Result<i32, String> {
    if args.len() == 1 {
        if args[0] == "--help" {
            print!("{HELP}");
            return Ok(0);
        }
        if args[0] == "--version" {
            println!("cernic {}", env!("CARGO_PKG_VERSION"));
            return Ok(0);
        }
    }
    let usage = || format!("invalid command usage\n{HELP}");
    if args.len() < 2 {
        return Err(usage());
    }
    let command = args[0].to_str().ok_or_else(usage)?;
    if !matches!(command, "check" | "tokens" | "ast" | "ir" | "build" | "run") {
        return Err(usage());
    }
    let path = Path::new(&args[1]);
    let mut output = None;
    let mut object_only = false;
    if command == "build" {
        let mut i = 2;
        while i < args.len() {
            match args[i].to_str() {
                Some("-o") if output.is_none() && i + 1 < args.len() => {
                    output = Some(PathBuf::from(&args[i + 1]));
                }
                Some("--emit") if !object_only && args.get(i + 1).is_some_and(|v| v == "obj") => {
                    object_only = true;
                }
                _ => return Err(usage()),
            }
            i += 2;
        }
    } else if args.len() != 2 {
        return Err(usage());
    }
    let source =
        Source::load(path).map_err(|e| format!("cannot load '{}': {e}", path.display()))?;
    match command {
        "check" => {
            cernic::check(&source).map_err(|d| d.render(&source))?;
            println!("checked {}", source.name);
        }
        "tokens" => {
            for token in lexer::lex(&source.text).map_err(|d| d.render(&source))? {
                println!(
                    "{:?} {}..{} {:?}",
                    token.kind,
                    token.span.start,
                    token.span.end,
                    &source.text[token.span.start..token.span.end]
                );
            }
        }
        "ast" => println!(
            "{:#?}",
            parser::parse(&source.text).map_err(|d| d.render(&source))?
        ),
        "ir" => print!("{}", checked_ir(&source)?),
        "build" => {
            let ir = checked_ir(&source)?;
            let output = output.unwrap_or_else(|| {
                let mut name = path.file_stem().unwrap_or_default().to_os_string();
                let suffix = if object_only {
                    backend::object_suffix()
                } else {
                    backend::executable_suffix()
                };
                if !suffix.is_empty() {
                    name.push(".");
                    name.push(suffix);
                }
                PathBuf::from(name)
            });
            let output = backend::build(&ir, &source, path, &output, object_only)?;
            println!("built {}", output.display());
        }
        "run" => {
            let ir = checked_ir(&source)?;
            let temp = backend::TemporaryDirectory::new(&env::temp_dir())?;
            let output = temp.path().join(if cfg!(windows) {
                "program.exe"
            } else {
                "program"
            });
            let output = backend::build(&ir, &source, path, &output, false)?;
            let status = Command::new(output)
                .status()
                .map_err(|e| format!("cannot execute generated program: {e}"))?;
            return Ok(program_status(status));
        }
        _ => unreachable!(),
    }
    Ok(0)
}
fn main() {
    let status = match run(env::args_os().skip(1).collect()) {
        Ok(status) => status,
        Err(message) => {
            eprintln!("cernic: {message}");
            1
        }
    };
    std::process::exit(status);
}
