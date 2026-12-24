//! How many bytes were copied in each stretch of the run, for the graph.

use crate::views::SpeedView;
use std::time::Duration;

/// The most stretches kept. When they are full, each two become one.
const MOST: usize = 120;

pub(super) struct Speed {
    bucket_seconds: u32,
    bytes: Vec<u64>,
}

impl Default for Speed {
    fn default() -> Speed {
        Speed {
            bucket_seconds: 1,
            bytes: Vec::new(),
        }
    }
}

impl Speed {
    /// Adds `n` bytes copied `at` this far into the run, pauses left out.
    pub fn add(&mut self, at: Duration, n: u64) {
        while at.as_secs() / u64::from(self.bucket_seconds) >= MOST as u64 {
            self.widen();
        }
        let i = (at.as_secs() / u64::from(self.bucket_seconds)) as usize;
        if self.bytes.len() <= i {
            self.bytes.resize(i + 1, 0);
        }
        self.bytes[i] += n;
    }

    fn widen(&mut self) {
        self.bytes = self.bytes.chunks(2).map(|two| two.iter().sum()).collect();
        self.bucket_seconds *= 2;
    }

    /// The stretches that are over at `now`, those without a byte included.
    pub fn view(&self, now: Duration) -> SpeedView {
        let mut s = Speed {
            bucket_seconds: self.bucket_seconds,
            bytes: self.bytes.clone(),
        };
        if !s.bytes.is_empty() {
            s.add(now, 0);
            s.bytes
                .truncate((now.as_secs() / u64::from(s.bucket_seconds)) as usize);
        }
        SpeedView {
            bucket_seconds: s.bucket_seconds,
            bytes: s.bytes,
        }
    }
}
