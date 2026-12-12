use std::{path::Path, process::Command};

fn command() -> Result<Command, String> {
    super::host()?;
    let configured = std::env::var_os("CERNIC_LINKER");
    #[cfg(all(windows, target_env = "msvc"))]
    {
        let detected = find_msvc_tools::find("x86_64-pc-windows-msvc", "link.exe");
        if let Some(path) = configured {
            let mut command = Command::new(path);
            if let Some(detected) = detected {
                for (key, value) in detected.get_envs() {
                    if let Some(value) = value {
                        command.env(key, value);
                    }
                }
            }
            return Ok(command);
        }
        detected.ok_or_else(|| "MSVC linker/Windows SDK not found; install Visual Studio C++ Build Tools and Windows SDK, or configure CERNIC_LINKER in a developer environment".into())
    }
    #[cfg(not(all(windows, target_env = "msvc")))]
    {
        Ok(Command::new(configured.unwrap_or_else(|| "cc".into())))
    }
}
pub fn link(object: &Path, output: &Path) -> Result<(), String> {
    let mut command = command()?;
    if cfg!(windows) {
        command.args([
            "/NOLOGO",
            "/MACHINE:X64",
            "/SUBSYSTEM:CONSOLE",
            "/INCREMENTAL:NO",
        ]);
        command
            .arg(format!("/OUT:{}", output.display()))
            .arg(object);
        command.args([
            "libcmt.lib",
            "libvcruntime.lib",
            "libucrt.lib",
            "kernel32.lib",
        ]);
    } else {
        command.arg(object).arg("-o").arg(output);
    }
    let name = command.get_program().to_string_lossy().into_owned();
    let result = command.output().map_err(|e| format!("cannot invoke linker '{name}': {e}; install the host system C toolchain or configure CERNIC_LINKER"))?;
    if !result.status.success() {
        return Err(format!(
            "linker '{name}' failed ({}):\n{}{}",
            result.status,
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    if !output.is_file() {
        return Err(format!(
            "linker '{name}' reported success without producing an executable"
        ));
    }
    Ok(())
}
