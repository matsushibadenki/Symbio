//! A trace traverses the original uniform x grid, including undefined samples.
use std::time::{Duration, Instant};

pub(super) const SAMPLE_COUNT: usize = 1024;
pub(super) const DURATION: Duration = Duration::from_secs(8);
pub(super) struct Clock {
    elapsed: Duration,
    started: Option<Instant>,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            elapsed: DURATION,
            started: None,
        }
    }
}

impl Clock {
    pub fn playing(&self) -> bool {
        self.started.is_some()
    }
    pub fn sample(&mut self, now: Instant) -> Duration {
        let elapsed = self.elapsed + self.started.map_or(Duration::ZERO, |start| now - start);
        if elapsed >= DURATION {
            self.started = None;
            self.elapsed = DURATION;
        }
        elapsed.min(DURATION)
    }
    pub fn play(&mut self, now: Instant) {
        if self.sample(now) == DURATION {
            self.elapsed = Duration::ZERO;
        }
        self.started.get_or_insert(now);
    }
    pub fn pause(&mut self, now: Instant) {
        self.elapsed = self.sample(now);
        self.started = None;
    }
    pub fn seek(&mut self, index: usize) {
        self.elapsed =
            DURATION.mul_f64(index.min(SAMPLE_COUNT - 1) as f64 / (SAMPLE_COUNT - 1) as f64);
        self.started = None;
    }
}
pub(super) fn index_at(elapsed: Duration) -> usize {
    (elapsed.as_secs_f64() / DURATION.as_secs_f64() * (SAMPLE_COUNT - 1) as f64).round() as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_pause_seek_resume_and_finish() {
        let mut clock = Clock::default();
        let now = Instant::now();
        assert_eq!(index_at(clock.sample(now)), SAMPLE_COUNT - 1);
        clock.play(now);
        clock.pause(now + DURATION / 4);
        assert_eq!(index_at(clock.sample(now + DURATION)), 256);
        for index in 0..SAMPLE_COUNT {
            clock.seek(index);
            assert_eq!(index_at(clock.sample(now)), index);
        }
        clock.seek(341);
        clock.play(now);
        assert_eq!(index_at(clock.sample(now + DURATION / 3)), 682);
        assert_eq!(clock.sample(now + DURATION), DURATION);
        assert!(!clock.playing());
    }
}
