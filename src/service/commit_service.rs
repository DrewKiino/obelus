use crate::common::error::AppError;
use crate::infra::git::{git_succeeded, GitAccess};
use crate::state::AppState;

fn message(title: &str, description: &str) -> Result<String, AppError> {
    let title = title.trim();
    if title.is_empty() {
        return Err(AppError::Invalid("the commit needs a title".to_string()));
    }
    if title.contains('\n') {
        return Err(AppError::Invalid("the commit title is one line".to_string()));
    }
    let description = description.trim_end();
    Ok(if description.trim().is_empty() { format!("{title}\n") } else { format!("{title}\n\n{description}\n") })
}

pub fn commit(state: &AppState, title: &str, description: &str) -> Result<String, AppError> {
    let repo = state.open_repo()?;
    let message = message(title, description)?;
    git_succeeded(&repo.root, GitAccess::Write, &["commit", "-F", "-"], Some(message.as_bytes()))?;
    let id = git_succeeded(&repo.root, GitAccess::Read, &["rev-parse", "--verify", "HEAD"], None)?;
    Ok(String::from_utf8_lossy(&id).trim().to_string())
}
