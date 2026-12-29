//! Binding-local order. A batch receives one position, regardless of its field count.
#[derive(Default)]
pub struct Clock(u64);
impl Clock {
    pub fn advance(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
    pub fn position(&self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Observed<T> {
    pub value: Option<T>,
    pub seen_seq: u64,
    pub changed_seq: u64,
    pub time: u64,
}
impl<T> Default for Observed<T> {
    fn default() -> Self {
        Self {
            value: None,
            seen_seq: 0,
            changed_seq: 0,
            time: 0,
        }
    }
}
impl<T: PartialEq> Observed<T> {
    pub fn record(&mut self, seq: u64, value: Option<T>, time: u64) {
        debug_assert!(seq > self.seen_seq);
        if self.value != value {
            self.changed_seq = seq;
        }
        self.value = value;
        self.seen_seq = seq;
        self.time = time;
    }
    pub fn conflicts(&self, since: u64, expected: T) -> bool {
        self.seen_seq > since && self.value != Some(expected)
    }
}

use std::time::{SystemTime, UNIX_EPOCH};
pub fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_clock_keeps_independent_drafts_and_common_dependencies() {
        let mut clock = Clock::default();
        let mut zones = [Observed::default(); 2];
        let first = clock.advance();
        for zone in &mut zones {
            zone.record(first, Some((0, 50)), 10);
        }
        zones[0].record(clock.advance(), Some((0, 80)), 11);
        zones[1].record(clock.advance(), Some((0, 50)), 12);
        assert_eq!(
            (
                zones[0].changed_seq,
                zones[1].changed_seq,
                zones[1].seen_seq
            ),
            (2, 1, 3)
        );
        let switch = clock.advance();
        for zone in &mut zones {
            zone.record(switch, Some((1, 50)), 13);
            assert_eq!(zone.changed_seq, switch);
        }
        zones[0].record(clock.advance(), None, 14);
        assert_eq!(zones[0].changed_seq, 5);
    }
}
