use std::{
    path::Path,
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};
pub fn bounded(command: Command) -> Output {
    bounded_for(command, Duration::from_secs(30))
}

pub fn bounded_for(mut command: Command, timeout: Duration) -> Output {
    // Keep any system-generated core dump beside the isolated test artifact.
    if command.get_current_dir().is_none() {
        let parent = Path::new(command.get_program())
            .parent()
            .unwrap()
            .to_path_buf();
        command.current_dir(parent);
    }
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        // Include the generated executable launched by 'cernic run'.
        command.process_group(0);
    }
    let mut child = command.spawn().expect("native process must start");
    let deadline = Instant::now() + timeout;
    loop {
        if child.try_wait().unwrap().is_some() {
            return child.wait_with_output().unwrap();
        }
        if Instant::now() >= deadline {
            #[cfg(windows)]
            {
                // Also terminate the generated child of a timed-out 'cernic run'.
                let _ = Command::new("taskkill")
                    .args(["/PID", &child.id().to_string(), "/T", "/F"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            #[cfg(target_os = "linux")]
            {
                let status = Command::new("/bin/kill")
                    .args(["-KILL", "--", &format!("-{}", child.id())])
                    .status();
                if !matches!(status, Ok(status) if status.success()) {
                    eprintln!("failed to kill timed-out native process group: {status:?}");
                }
            }
            let _ = child.kill();
            let _ = child.wait();
            panic!("native process exceeded {timeout:?} timeout");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
