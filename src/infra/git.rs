use std::ffi::OsStr;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::common::error::AppError;

pub const GIT_BINARY: &str = "/usr/bin/git";
const LOCALE: &str = "en_US.UTF-8";
const REMOVED_VARIABLES: [&str; 12] = [
    "__XCODE_BUILT_PRODUCTS_DIR_PATHS",
    "__XPC_DYLD_FRAMEWORK_PATH",
    "__XPC_DYLD_LIBRARY_PATH",
    "DYLD_FRAMEWORK_PATH",
    "DYLD_LIBRARY_PATH",
    "GIT_EDITOR",
    "GIT_SEQUENCE_EDITOR",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_COMMON_DIR",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitAccess {
    Read,
    Write,
}

#[derive(Debug)]
pub struct GitOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub code: Option<i32>,
}

impl GitOutput {
    pub fn succeeded(&self) -> bool {
        self.code == Some(0)
    }

    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).trim().to_string()
    }
}

pub fn run_git<A: AsRef<OsStr>>(root: &Path, access: GitAccess, args: &[A], stdin: Option<&[u8]>) -> Result<GitOutput, AppError> {
    let mut command = Command::new(GIT_BINARY);
    command.current_dir(root).arg("--no-pager").args(args);
    for variable in REMOVED_VARIABLES {
        command.env_remove(variable);
    }
    command.env("LANG", LOCALE).env("LC_ALL", LOCALE).env("GIT_PAGER", "cat").env("GIT_TERMINAL_PROMPT", "0");
    if access == GitAccess::Read {
        command.env("GIT_OPTIONAL_LOCKS", "0");
    }
    command.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| AppError::Git(format!("could not start {GIT_BINARY}: {error}")))?;
    if let Some(bytes) = stdin {
        let mut pipe = child.stdin.take().ok_or_else(|| AppError::Git("git stdin closed".to_string()))?;
        let written = std::thread::scope(|scope| {
            let writer = scope.spawn(move || pipe.write_all(bytes));
            let output = child.wait_with_output();
            (writer.join(), output)
        });
        let (write_result, output) = written;
        write_result.map_err(|_| AppError::Git("git stdin writer stopped".to_string()))?.map_err(|error| AppError::Git(format!("writing to git: {error}")))?;
        let output = output.map_err(|error| AppError::Git(error.to_string()))?;
        return Ok(GitOutput { stdout: output.stdout, stderr: output.stderr, code: output.status.code() });
    }
    let output = child.wait_with_output().map_err(|error| AppError::Git(error.to_string()))?;
    Ok(GitOutput { stdout: output.stdout, stderr: output.stderr, code: output.status.code() })
}

pub fn git_succeeded<A: AsRef<OsStr>>(root: &Path, access: GitAccess, args: &[A], stdin: Option<&[u8]>) -> Result<Vec<u8>, AppError> {
    let output = run_git(root, access, args, stdin)?;
    if output.succeeded() {
        Ok(output.stdout)
    } else {
        Err(AppError::Git(output.stderr_text()))
    }
}
