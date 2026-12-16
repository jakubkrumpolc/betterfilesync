//! The live progress line on stderr and the connection messages.

use crate::output::device_name;
use filesync_engine::{Compared, Event, EventSink, PerSide, Side};
use std::io::Write;
use std::sync::Mutex;

#[derive(Default)]
struct State {
    total: usize,
    done: usize,
    file: String,
    /// Width of the line drawn last, so a shorter one can wipe it.
    drawn: usize,
}

impl State {
    fn draw(&mut self) {
        let line = format!("{} of {}  {}", self.done, self.total, self.file);
        let width = line.chars().count();
        let pad = self.drawn.saturating_sub(width);
        eprint!("\r{line}{}", " ".repeat(pad));
        let _ = std::io::stderr().flush();
        self.drawn = width;
    }

    fn clear(&mut self) {
        if self.drawn > 0 {
            eprint!("\r{}\r", " ".repeat(self.drawn));
            self.drawn = 0;
        }
    }
}

/// Receives the executor's events from its worker threads.
pub struct ProgressSink {
    devices: PerSide<String>,
    state: Mutex<State>,
}

impl ProgressSink {
    pub fn new(c: &Compared) -> ProgressSink {
        ProgressSink {
            devices: PerSide::new(
                device_name(c, Side::Left).to_string(),
                device_name(c, Side::Right).to_string(),
            ),
            state: Mutex::new(State::default()),
        }
    }

    /// Wipes the progress line, so the closing text starts on a clean line.
    pub fn finish(&self) {
        self.state.lock().unwrap().clear();
    }
}

impl EventSink for ProgressSink {
    fn emit(&self, e: Event) {
        let mut st = self.state.lock().unwrap();
        match e {
            Event::Started { ops, .. } => {
                st.total = ops;
                st.draw();
            }
            Event::OpStarted { path, .. } => {
                st.file = path.as_str().to_string();
                st.draw();
            }
            Event::OpFinished { .. } => {
                st.done += 1;
                st.draw();
            }
            Event::ConnectionLost { side } => {
                st.clear();
                eprintln!(
                    "Lost connection to {}. Waiting for it to come back…",
                    self.devices.get(side)
                );
            }
            Event::ConnectionBack { side } => {
                st.clear();
                eprintln!("Connection to {} is back.", self.devices.get(side));
            }
            _ => {}
        }
    }
}
