use std::io::Write;
use std::net::TcpStream;
use std::sync::Mutex;

use crate::common::lock::locked;

const CHANGED: &[u8] = b"data: changed\n\n";

#[derive(Default)]
pub struct Events {
    listeners: Mutex<Vec<TcpStream>>,
}

impl Events {
    pub fn add(&self, stream: TcpStream) {
        locked(&self.listeners).push(stream);
    }

    pub fn changed(&self) {
        locked(&self.listeners).retain_mut(|stream| {
            stream
                .write_all(CHANGED)
                .and_then(|()| stream.flush())
                .is_ok()
        });
    }
}
