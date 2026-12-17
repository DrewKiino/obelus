use std::io::Write;
use std::net::TcpStream;
use std::sync::{Mutex, PoisonError};

const CHANGED: &[u8] = b"data: changed\n\n";

#[derive(Default)]
pub struct Events {
    listeners: Mutex<Vec<TcpStream>>,
}

impl Events {
    pub fn add(&self, stream: TcpStream) {
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(stream);
    }

    pub fn changed(&self) {
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain_mut(|stream| {
                stream
                    .write_all(CHANGED)
                    .and_then(|()| stream.flush())
                    .is_ok()
            });
    }
}
