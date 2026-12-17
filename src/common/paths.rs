use std::path::{Path, PathBuf};

const APP_FOLDER: &str = "Library/Application Support/Obelus";

#[derive(Clone)]
pub struct Paths {
    folder: PathBuf,
}

impl Paths {
    pub fn from_home() -> Result<Paths, String> {
        let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
        Ok(Paths {
            folder: Path::new(&home).join(APP_FOLDER),
        })
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn socket(&self) -> PathBuf {
        self.folder.join("serve.sock")
    }

    pub fn store(&self) -> PathBuf {
        self.folder.join("watches.db")
    }

    pub fn key(&self) -> PathBuf {
        self.folder.join("page.key")
    }

    pub fn url(&self) -> PathBuf {
        self.folder.join("serve.url")
    }

    pub fn pid(&self) -> PathBuf {
        self.folder.join("serve.pid")
    }

    pub fn log(&self) -> PathBuf {
        self.folder.join("serve.log")
    }

    pub fn ceilings(&self) -> PathBuf {
        self.folder.join("cache").join("ceilings")
    }

    pub fn swift_cache(&self) -> PathBuf {
        self.folder.join("cache").join("swift")
    }

    pub fn start_lock(&self) -> PathBuf {
        self.folder.join("serve.lock")
    }
}
