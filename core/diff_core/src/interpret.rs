use crate::Error;
use crate::diff::Read;
use crate::sequences::Sequences;
use crate::words;
use regex::Regex;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const HEAD_PROMPT: &str = include_str!("head_prompt.md");
pub const DEFAULT_MODEL: &str = "claude-opus-5-5";
pub const EFFORT: &str = "high";
pub const CALL_CEILING: Duration = Duration::from_secs(900);
const READ_TOOLS: &str = "Read,Glob,Grep";
const EXIT_POLL: Duration = Duration::from_millis(200);

static JSON_FENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)```json\s*(.*?)```").unwrap());

pub fn prompt(read: &Read) -> String {
    let moved: Vec<String> = read
        .signal
        .moved
        .iter()
        .map(|moved| {
            format!(
                "- {}: from `{}` into `{}`",
                moved.reference, moved.from, moved.to
            )
        })
        .collect();
    let moved = if moved.is_empty() {
        "- none".to_string()
    } else {
        moved.join("\n")
    };
    format!(
        "{HEAD_PROMPT}# Moved lines\n\n{moved}\n\n# The diff\n\n{}\n# Approved words\n\n{}\n",
        read.annotated,
        words::approved_words()
    )
}

pub fn sequences_from(result: &str) -> Result<Sequences, String> {
    let text = result.trim();
    let text = JSON_FENCE
        .captures(text)
        .and_then(|fence| fence.get(1))
        .map_or(text, |inside| inside.as_str());
    let (Some(start), Some(end)) = (text.find('{'), text.rfind('}')) else {
        return Err("the answer holds no JSON object".to_string());
    };
    if end < start {
        return Err("the answer holds no JSON object".to_string());
    }
    serde_json::from_str(&text[start..=end]).map_err(|error| error.to_string())
}

struct HeadCopy(PathBuf);

impl HeadCopy {
    fn of(repo: &Path, head: &str) -> Result<HeadCopy, Error> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        let folder = std::env::temp_dir().join(format!("obelisk-{}-{stamp}", std::process::id()));
        std::fs::create_dir_all(&folder)
            .map_err(|error| Error::Io(format!("{}: {error}", folder.display())))?;
        let copy = HeadCopy(folder);
        let mut archive = Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(["archive", "--format=tar", head])
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| Error::Git(format!("git archive could not start: {error}")))?;
        let tar_input = archive.stdout.take().map_or(Stdio::null(), Stdio::from);
        let unpacked = Command::new("tar")
            .arg("-x")
            .arg("-C")
            .arg(&copy.0)
            .stdin(tar_input)
            .status()
            .map_err(|error| Error::Io(format!("tar could not start: {error}")))?;
        let archived = archive
            .wait()
            .map_err(|error| Error::Git(format!("git archive: {error}")))?;
        if !archived.success() || !unpacked.success() {
            return Err(Error::Git(format!(
                "could not copy {head} out of {}",
                repo.display()
            )));
        }
        Ok(copy)
    }
}

impl Drop for HeadCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn claude_answer(prompt: &str, folder: &Path, model: &str) -> Result<String, Error> {
    let mut child = Command::new("claude")
        .args([
            "-p",
            "--output-format",
            "json",
            "--model",
            model,
            "--effort",
            EFFORT,
        ])
        .args(["--tools", READ_TOOLS, "--allowedTools", READ_TOOLS])
        .args(["--strict-mcp-config", "--setting-sources", ""])
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| Error::Claude(format!("claude could not start: {error}")))?;
    let mut stdin = child.stdin.take();
    let prompt = prompt.to_string();
    let writer = thread::spawn(move || {
        if let Some(stdin) = stdin.as_mut() {
            let _ = stdin.write_all(prompt.as_bytes());
        }
    });
    let mut stdout = child.stdout.take();
    let reader = thread::spawn(move || {
        let mut text = String::new();
        if let Some(stdout) = stdout.as_mut() {
            let _ = stdout.read_to_string(&mut text);
        }
        text
    });
    let mut stderr = child.stderr.take();
    let error_reader = thread::spawn(move || {
        let mut text = String::new();
        if let Some(stderr) = stderr.as_mut() {
            let _ = stderr.read_to_string(&mut text);
        }
        text
    });
    let deadline = Instant::now() + CALL_CEILING;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::Claude(format!(
                    "claude gave no answer in {}s",
                    CALL_CEILING.as_secs()
                )));
            }
            Ok(None) => thread::sleep(EXIT_POLL),
            Err(error) => return Err(Error::Claude(error.to_string())),
        }
    };
    let _ = writer.join();
    let stdout = reader.join().unwrap_or_default();
    let stderr = error_reader.join().unwrap_or_default();
    if !status.success() {
        return Err(Error::Claude(format!(
            "claude exited with {status}: {}",
            stderr.trim()
        )));
    }
    let envelope: serde_json::Value = serde_json::from_str(&stdout)
        .map_err(|error| Error::Claude(format!("claude printed no JSON result: {error}")))?;
    if envelope["is_error"].as_bool() == Some(true) {
        return Err(Error::Claude(format!(
            "claude reported an error: {}",
            envelope["result"]
        )));
    }
    envelope["result"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| Error::Claude("the claude result holds no text".to_string()))
}

pub fn sequences(repo: &Path, read: &Read, model: &str) -> Result<Sequences, Error> {
    let prompt = prompt(read);
    let copy = HeadCopy::of(repo, &read.signal.head)?;
    let answer = claude_answer(&prompt, &copy.0, model)?;
    sequences_from(&answer).map_err(|problem| {
        Error::Answer(format!("the answer is not the sequences JSON: {problem}"))
    })
}
