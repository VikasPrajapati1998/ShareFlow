//! Measures progress from bytes that were really processed, and limits how often it is shown.

use std::time::{Duration, Instant};

use crate::model::Progress;
use crate::transfer::session::SessionView;

const INTERVAL: Duration = Duration::from_millis(200);
/// Weight of the newest measurement in the smoothed speed.
const SMOOTHING: f64 = 0.25;

/// Counts bytes and files and publishes them to the session view.
pub struct Meter {
    view: SessionView,
    progress: Progress,
    speed: Option<f64>,
    last_sample: Instant,
    bytes_at_sample: u64,
}

impl Meter {
    /// Starts at zero and publishes that at once.
    pub fn new(view: SessionView, files_total: usize, bytes_total: u64) -> Self {
        let meter = Self {
            view,
            progress: Progress { files_total, bytes_total, ..Progress::default() },
            speed: None,
            last_sample: Instant::now(),
            bytes_at_sample: 0,
        };
        meter.publish();
        meter
    }

    /// Sets how much there is to do.
    pub fn set_totals(&mut self, files_total: usize, bytes_total: u64) {
        self.progress.files_total = files_total;
        self.progress.bytes_total = bytes_total;
    }

    /// Continues from a known position after reconnecting.
    pub fn restart_at(&mut self, files_done: usize, bytes_done: u64) {
        self.progress.files_done = files_done;
        self.progress.bytes_done = bytes_done;
        self.progress.bytes_per_second = 0;
        self.progress.seconds_remaining = None;
        self.speed = None;
        self.bytes_at_sample = bytes_done;
        self.last_sample = Instant::now();
        self.publish();
    }

    /// Names the file being processed.
    pub fn start_file(&mut self, name: &str) {
        self.progress.current_file = Some(name.to_owned());
    }

    /// Counts a completed file.
    pub fn finish_file(&mut self) {
        self.progress.files_done += 1;
        if self.progress.files_done == self.progress.files_total {
            self.publish();
        }
    }

    /// Counts processed bytes and publishes if the interval has passed.
    pub fn add(&mut self, bytes: u64) {
        self.progress.bytes_done += bytes;
        let elapsed = self.last_sample.elapsed();
        if elapsed < INTERVAL {
            return;
        }
        let current = (self.progress.bytes_done - self.bytes_at_sample) as f64 / elapsed.as_secs_f64();
        let speed = self.speed.map_or(current, |old| old + SMOOTHING * (current - old));
        self.speed = Some(speed);
        self.last_sample = Instant::now();
        self.bytes_at_sample = self.progress.bytes_done;
        self.progress.bytes_per_second = speed as u64;
        let remaining = self.progress.bytes_total.saturating_sub(self.progress.bytes_done);
        self.progress.seconds_remaining = (speed >= 1.0).then(|| (remaining as f64 / speed).ceil() as u64);
        self.publish();
    }

    fn publish(&self) {
        self.view.update(|s| s.progress = Some(self.progress.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Role, Session};

    #[test]
    fn updates_are_limited_and_correct() {
        let view = SessionView::new(Session::new("t".into(), Role::Send));
        let mut meter = Meter::new(view.clone(), 1, 1000);
        meter.add(100);
        assert_eq!(view.snapshot().progress.unwrap().bytes_done, 0, "published too early");
        std::thread::sleep(INTERVAL);
        meter.add(100);
        let progress = view.snapshot().progress.unwrap();
        assert_eq!(progress.bytes_done, 200);
        assert!(progress.bytes_per_second > 0 && progress.bytes_per_second <= 1000);
        assert!(progress.seconds_remaining.unwrap() >= 1);
    }
}
