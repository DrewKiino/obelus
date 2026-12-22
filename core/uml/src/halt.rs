use std::sync::{Arc, Mutex, PoisonError};

type Stop = Box<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Halting {
    halted: Mutex<bool>,
    stops: Mutex<Vec<Stop>>,
}

#[derive(Clone, Default)]
pub struct Halt(Arc<Halting>);

impl Halt {
    pub fn halted(&self) -> bool {
        *self.0.halted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn on_halt(&self, stop: Stop) {
        let halted = self.0.halted.lock().unwrap_or_else(PoisonError::into_inner);
        if *halted {
            stop();
            return;
        }
        self.0
            .stops
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(stop);
    }

    pub fn halt(&self) {
        *self.0.halted.lock().unwrap_or_else(PoisonError::into_inner) = true;
        let stops =
            std::mem::take(&mut *self.0.stops.lock().unwrap_or_else(PoisonError::into_inner));
        for stop in stops {
            stop();
        }
    }
}
