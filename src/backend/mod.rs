//! Host-native object generation and linking from validated Cernic IR.
pub mod cranelift;
pub mod linker;

use crate::{ir::ValidatedProgram, semantic::Type, source::Source};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

pub fn host() -> Result<&'static str, String> {
    if cfg!(all(
        target_arch = "x86_64",
        target_os = "windows",
        target_env = "msvc"
    )) {
        Ok("x86_64-pc-windows-msvc")
    } else if cfg!(all(
        target_arch = "x86_64",
        target_os = "linux",
        target_env = "gnu"
    )) {
        Ok("x86_64-unknown-linux-gnu")
    } else {
        Err(format!(
            "unsupported native host: {}-{}; supported: x86-64 Windows MSVC and Linux GNU",
            std::env::consts::ARCH,
            std::env::consts::OS
        ))
    }
}
pub fn executable_entry(program: &ValidatedProgram) -> Result<usize, String> {
    let (id, main) = program
        .program()
        .functions
        .iter()
        .enumerate()
        .find(|(_, f)| f.name == "main")
        .ok_or("executable build requires fn main() -> i32 or unit")?;
    if !main.parameters.is_empty() || !matches!(main.result, Type::I32 | Type::Unit) {
        return Err(
            "executable entry must be fn main() -> i32 or fn main() -> unit, without parameters"
                .into(),
        );
    }
    Ok(id)
}
pub fn object_suffix() -> &'static str {
    if cfg!(windows) { "obj" } else { "o" }
}
pub fn executable_suffix() -> &'static str {
    if cfg!(windows) { "exe" } else { "" }
}

/// Private, uniquely created directory; only this compiler's artifacts are removed.
pub struct TemporaryDirectory {
    path: PathBuf,
}
impl TemporaryDirectory {
    pub fn new(parent: &Path) -> Result<Self, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        for _ in 0..100 {
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| e.to_string())?
                .as_nanos();
            let path = parent.join(format!(
                ".cernic-{}-{nonce}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::create_dir(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    return Err(format!(
                        "cannot create temporary build directory in '{}': {e}",
                        parent.display()
                    ));
                }
            }
        }
        Err("cannot allocate a unique temporary build directory".into())
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
}
impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Stage both object and executable beside the destination, publishing only a
/// completed artifact. A failed build never modifies the prior output.
pub fn build(
    program: &ValidatedProgram,
    source: &Source,
    input: &Path,
    output: &Path,
    object_only: bool,
) -> Result<PathBuf, String> {
    host()?;
    let input = input
        .canonicalize()
        .map_err(|e| format!("cannot resolve input: {e}"))?;
    let output = if output.is_absolute() {
        output.to_owned()
    } else {
        std::env::current_dir()
            .map_err(|e| e.to_string())?
            .join(output)
    };
    let parent = output
        .parent()
        .ok_or("output has no parent directory")?
        .canonicalize()
        .map_err(|e| format!("cannot access output directory: {e}"))?;
    let output = parent.join(output.file_name().ok_or("output has no filename")?);
    if output == input || output.canonicalize().is_ok_and(|p| p == input) {
        return Err("output path would replace the input source file".into());
    }
    if output.is_dir() {
        return Err("output path is a directory".into());
    }
    let entry = if object_only {
        None
    } else {
        Some(executable_entry(program)?)
    };
    let bytes = cranelift::object(program, source, entry)?;
    let temp = TemporaryDirectory::new(&parent)?;
    let object = temp.path().join(format!("program.{}", object_suffix()));
    std::fs::write(&object, bytes).map_err(|e| format!("cannot write object: {e}"))?;
    let artifact = if object_only {
        object
    } else {
        let executable = temp.path().join(if cfg!(windows) {
            "program.exe"
        } else {
            "program"
        });
        linker::link(&object, &executable)?;
        executable
    };
    std::fs::rename(&artifact, &output)
        .map_err(|e| format!("cannot publish '{}': {e}", output.display()))?;
    Ok(output)
}
