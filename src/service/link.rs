use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use language_servers::locked;
use serde_json::Value;

use crate::api::dto::frame::{Frame, PROTOCOL};
use crate::api::dto::protocol::{decode, encode};
use crate::api::dto::shown::Shown;
use crate::domain::link::{Wire, machine_name};

const BEAT_PAUSE: Duration = Duration::from_secs(5);
const LONGEST_SILENCE: Duration = Duration::from_secs(20);

type Answer = Result<String, String>;

struct Line {
    heard: Mutex<Instant>,
    closed: AtomicBool,
    close: Box<dyn Fn() + Send + Sync>,
}

impl Line {
    fn close(&self) {
        if !self.closed.swap(true, Ordering::SeqCst) {
            (self.close)();
        }
    }

    fn close_when_silent(self: Arc<Line>) {
        std::thread::spawn(move || {
            while !self.closed.load(Ordering::SeqCst) {
                std::thread::sleep(BEAT_PAUSE);
                if locked(&self.heard).elapsed() > LONGEST_SILENCE {
                    self.close();
                }
            }
        });
    }
}

pub struct Link {
    pub machine: String,
    pub serial: u64,
    pub dialed: bool,
    line: Arc<Line>,
    outgoing: Sender<Frame>,
    waiting: Mutex<Option<HashMap<u64, Sender<Answer>>>>,
    calls: AtomicU64,
    streamed: Mutex<IndexMap<String, Option<Shown>>>,
}

pub struct Opened {
    pub link: Arc<Link>,
    pub frames: Frames,
}

pub struct Frames {
    reader: Box<dyn BufRead + Send>,
    line: Arc<Line>,
}

impl Frames {
    fn next(&mut self) -> Option<Frame> {
        let mut text = String::new();
        loop {
            text.clear();
            if self.reader.read_line(&mut text).unwrap_or(0) == 0 {
                return None;
            }
            *locked(&self.line.heard) = Instant::now();
            if let Ok(frame) = decode::<Frame>(&text) {
                return Some(frame);
            }
        }
    }
}

impl Iterator for Frames {
    type Item = Frame;

    fn next(&mut self) -> Option<Frame> {
        Frames::next(self)
    }
}

fn write_frame(writer: &mut dyn Write, frame: &Frame) -> Result<(), String> {
    writer
        .write_all(encode(frame)?.as_bytes())
        .and_then(|()| writer.flush())
        .map_err(|error| error.to_string())
}

fn write_all(mut writer: Box<dyn Write + Send>, frames: Receiver<Frame>, line: Arc<Line>) {
    std::thread::spawn(move || {
        loop {
            let frame = match frames.recv_timeout(BEAT_PAUSE) {
                Ok(frame) => frame,
                Err(RecvTimeoutError::Timeout) => Frame::Beat,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            if line.closed.load(Ordering::SeqCst) || write_frame(writer.as_mut(), &frame).is_err() {
                break;
            }
        }
        line.close();
    });
}

impl Link {
    pub fn opened(
        wire: Wire,
        own_name: &str,
        dialed: Option<&str>,
        serial: u64,
    ) -> Result<Opened, String> {
        let Wire {
            reader,
            mut writer,
            close,
            problem,
        } = wire;
        let line = Arc::new(Line {
            heard: Mutex::new(Instant::now()),
            closed: AtomicBool::new(false),
            close,
        });
        line.clone().close_when_silent();
        let greeting = write_frame(
            writer.as_mut(),
            &Frame::Hello {
                protocol: PROTOCOL,
                machine: own_name.to_string(),
            },
        );
        let mut frames = Frames {
            reader,
            line: line.clone(),
        };
        let refused = |reason: String| {
            line.close();
            reason
        };
        let answered = greeting.ok().and_then(|()| {
            frames.find_map(|frame| match frame {
                Frame::Hello { protocol, machine } => Some((protocol, machine)),
                _ => None,
            })
        });
        let Some((protocol, greeted_as)) = answered else {
            line.close();
            return Err(problem().unwrap_or_else(|| "the connection closed".to_string()));
        };
        if protocol != PROTOCOL {
            return Err(refused(
                "the two machines have different versions of Obelus: update both".to_string(),
            ));
        }
        let machine = match dialed {
            Some(name) => name.to_string(),
            None => machine_name(&greeted_as).map_err(refused)?,
        };
        let (outgoing, queued) = channel();
        write_all(writer, queued, line.clone());
        Ok(Opened {
            link: Arc::new(Link {
                machine,
                serial,
                dialed: dialed.is_some(),
                line,
                outgoing,
                waiting: Mutex::new(Some(HashMap::new())),
                calls: AtomicU64::new(0),
                streamed: Mutex::new(IndexMap::new()),
            }),
            frames,
        })
    }

    fn send(&self, frame: Frame) {
        let _ = self.outgoing.send(frame);
    }

    pub fn is_open(&self) -> bool {
        !self.line.closed.load(Ordering::SeqCst)
    }

    pub fn close(&self) {
        self.line.close();
        locked(&self.waiting).take();
    }

    pub fn call(&self, command: &str, arguments: Value) -> Answer {
        let lost = || format!("the connection to {} closed", self.machine);
        let id = self.calls.fetch_add(1, Ordering::Relaxed);
        let (answer, answered) = channel();
        locked(&self.waiting)
            .as_mut()
            .ok_or_else(lost)?
            .insert(id, answer);
        self.send(Frame::Call {
            id,
            command: command.to_string(),
            arguments,
        });
        answered.recv().map_err(|_| lost())?
    }

    pub fn answered(&self, id: u64, answer: Answer) {
        let waiting = locked(&self.waiting)
            .as_mut()
            .and_then(|waiting| waiting.remove(&id));
        if let Some(waiting) = waiting {
            let _ = waiting.send(answer);
        }
    }

    pub fn reply(&self, id: u64, answer: Answer) {
        let ok = answer.is_ok();
        let text = answer.unwrap_or_else(|reason| reason);
        self.send(Frame::Reply { id, ok, text });
    }

    pub fn start_streaming(&self, id: &str) {
        locked(&self.streamed).insert(id.to_string(), None);
    }

    pub fn stop_streaming(&self, id: &str) {
        locked(&self.streamed).shift_remove(id);
    }

    pub fn streams(&self, id: &str) -> bool {
        self.is_open() && locked(&self.streamed).contains_key(id)
    }

    pub fn streamed_ids(&self) -> Vec<String> {
        locked(&self.streamed).keys().cloned().collect()
    }

    pub fn push(&self, id: &str, tab: Option<Shown>) {
        let mut streamed = locked(&self.streamed);
        let Some(last) = streamed.get_mut(id) else {
            return;
        };
        match tab {
            Some(tab) if last.as_ref() != Some(&tab) => {
                *last = Some(tab.clone());
                self.send(Frame::Tab { tab: Box::new(tab) });
            }
            Some(_) => {}
            None => {
                streamed.shift_remove(id);
                self.send(Frame::Ended { id: id.to_string() });
            }
        }
    }
}
