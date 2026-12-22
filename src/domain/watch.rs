use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};

use uml::{ChangedFile, Halt, LanguageServer};

use super::build::Built;
use super::ports::{Checkout, WatchRecord};

#[derive(Default)]
pub struct Reading {
    pub folder: Option<PathBuf>,
    pub languages: Vec<Box<dyn LanguageServer>>,
    pub halt: Halt,
    pub serial: u64,
}

pub type SharedLanguages = Arc<Mutex<Reading>>;

#[derive(Default)]
pub struct State {
    pub branch: String,
    pub compared: Option<String>,
    pub requested: u64,
    pub listed: u64,
    pub built: u64,
    pub answered: u64,
    pub files: Option<Result<Arc<Vec<ChangedFile>>, String>>,
    pub outcome: Option<Result<Arc<Built>, String>>,
    pub snapshot: Option<Arc<dyn Checkout>>,
    pub ended: Option<String>,
}

#[derive(Default)]
pub struct Shared {
    pub state: Mutex<State>,
    pub settled: Condvar,
}

pub enum Signal {
    Changed,
    Stop,
}

pub struct Watch {
    pub record: WatchRecord,
    pub shared: Arc<Shared>,
    pub signal: Sender<Signal>,
    pub languages: SharedLanguages,
    pub halt: Halt,
    pub serial: u64,
    pub _watcher: Box<dyn Send>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.signal.send(Signal::Stop);
        self.halt.halt();
    }
}
