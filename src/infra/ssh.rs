use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use language_servers::locked;
use uml::PortError;

use crate::domain::link::{Dialer, Wire};

const NOT_INSTALLED: i32 = 127;
const LINK_OPTIONS: [&str; 12] = [
    "-T",
    "-C",
    "-o",
    "BatchMode=yes",
    "-o",
    "ConnectTimeout=10",
    "-o",
    "ServerAliveInterval=5",
    "-o",
    "ServerAliveCountMax=3",
    "-o",
    "ControlPath=none",
];

pub struct Ssh;

fn remote_command(arguments: &str) -> String {
    format!(
        "for program in \"$HOME/.local/bin/obelus\" /Applications/Obelus.app/Contents/MacOS/Obelus; \
         do [ -x \"$program\" ] && exec \"$program\" {arguments}; done; \
         echo 'Obelus is not installed there' >&2; exit {NOT_INSTALLED}"
    )
}

pub fn check(target: &str) -> Result<(), String> {
    let status = Command::new("ssh")
        .args(["-o", "ConnectTimeout=10", "--", target])
        .arg(remote_command("link --check"))
        .stdout(Stdio::null())
        .status()
        .map_err(|error| format!("ssh could not start: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{target} did not answer: check that ssh {target} works and that its Obelus is up to date"
        ))
    }
}

impl Dialer for Ssh {
    fn dial(&self, target: &str) -> Result<Wire, PortError> {
        let lost = |part: &str| PortError(format!("ssh gave no {part}"));
        let mut child = Command::new("ssh")
            .args(LINK_OPTIONS)
            .args(["--", target])
            .arg(remote_command("link"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| PortError(format!("ssh could not start: {error}")))?;
        let writer = child.stdin.take().ok_or_else(|| lost("input"))?;
        let reader = child.stdout.take().ok_or_else(|| lost("output"))?;
        let errors = child.stderr.take().ok_or_else(|| lost("errors"))?;
        let last_error = Arc::new(Mutex::new(None));
        let kept_error = last_error.clone();
        let error_reader = Mutex::new(Some(std::thread::spawn(move || {
            for line in BufReader::new(errors).lines().map_while(Result::ok) {
                if !line.trim().is_empty() {
                    *locked(&kept_error) = Some(line.trim().to_string());
                }
            }
        })));
        let child = Mutex::new(child);
        Ok(Wire {
            reader: Box::new(BufReader::new(reader)),
            writer: Box::new(writer),
            close: Box::new(move || {
                let mut child = locked(&child);
                let _ = child.kill();
                let _ = child.wait();
            }),
            problem: Box::new(move || {
                if let Some(reader) = locked(&error_reader).take() {
                    let _ = reader.join();
                }
                locked(&last_error).clone()
            }),
        })
    }
}
