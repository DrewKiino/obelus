use std::io::Read;
use std::path::PathBuf;
use std::process::{ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const FALLBACK_SHELL: &str = "/bin/zsh";
const SECTION_START: &str = "__OBELISK_PATH_START__";
const SECTION_END: &str = "__OBELISK_PATH_END__";
const PRINT_PATH: &str =
    "printf '%s' __OBELISK_PATH_START__; printf '%s' \"$PATH\"; printf '%s' __OBELISK_PATH_END__";
const SHELL_START_LIMIT: Duration = Duration::from_secs(10);

fn login_shell() -> PathBuf {
    std::env::var("SHELL")
        .ok()
        .filter(|shell| !shell.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(FALLBACK_SHELL))
}

fn marked_section(printed: &str) -> Option<String> {
    let start = printed.find(SECTION_START)? + SECTION_START.len();
    let length = printed[start..].find(SECTION_END)?;
    Some(printed[start..start + length].to_string())
}

fn read_marked_section(mut stdout: ChildStdout) -> Option<String> {
    let mut printed = Vec::new();
    let mut buffer = [0u8; 8192];
    loop {
        match stdout.read(&mut buffer) {
            Ok(0) | Err(_) => return None,
            Ok(count) => {
                printed.extend_from_slice(&buffer[..count]);
                if let Some(section) = marked_section(&String::from_utf8_lossy(&printed)) {
                    return Some(section);
                }
            }
        }
    }
}

fn login_path() -> Result<String, String> {
    let shell = login_shell();
    let mut child = Command::new(&shell)
        .args(["-l", "-i", "-c", PRINT_PATH])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("{} could not start: {error}", shell.display()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("{} gave no output", shell.display()))?;
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(read_marked_section(stdout));
    });
    let printed = receiver.recv_timeout(SHELL_START_LIMIT);
    if printed.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    match printed {
        Ok(Some(path)) if !path.is_empty() => Ok(path),
        Ok(_) => Err(format!("{} printed no PATH", shell.display())),
        Err(_) => Err(format!(
            "{} took more than {} seconds to start",
            shell.display(),
            SHELL_START_LIMIT.as_secs()
        )),
    }
}

pub fn adopt() {
    match login_path() {
        Ok(path) => unsafe { std::env::set_var("PATH", path) },
        Err(problem) => eprintln!("obelisk: language servers keep the app's PATH: {problem}"),
    }
}
