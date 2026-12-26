use std::process::Command;

const UNNAMED: &str = "unnamed";

fn printed(program: &str, arguments: &[&str]) -> Option<String> {
    let output = Command::new(program).args(arguments).output().ok()?;
    let name = String::from_utf8_lossy(&output.stdout)
        .trim()
        .to_lowercase();
    (output.status.success() && !name.is_empty()).then_some(name)
}

pub fn own_name() -> String {
    printed("/usr/sbin/scutil", &["--get", "LocalHostName"])
        .or_else(|| printed("/bin/hostname", &["-s"]))
        .unwrap_or_else(|| UNNAMED.to_string())
}
