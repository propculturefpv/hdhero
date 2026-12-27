//! A card that fails or drops off the bus can leave every write failing while
//! the recorder still looks busy. A single error can pass; a run of them cannot.

const LIMIT_MS: u32 = 2000;

#[derive(Default)]
pub struct WriteHealth {
    failing_since: Option<u32>,
}

impl WriteHealth {
    /// Report one write. True once writes have failed for the whole limit.
    pub fn report(&mut self, ok: bool, now_ms: u32) -> bool {
        if ok {
            self.failing_since = None;
            return false;
        }
        now_ms.wrapping_sub(*self.failing_since.get_or_insert(now_ms)) >= LIMIT_MS
    }
}

#[test]
fn single_errors_pass_and_two_seconds_of_them_do_not() {
    let mut health = WriteHealth::default();
    let t = 0xffff_ff00u32; // The tick counter wraps after 49 days.
    assert!(!health.report(true, t));
    assert!(!health.report(false, t));
    assert!(!health.report(false, t.wrapping_add(1999)));
    assert!(!health.report(true, t.wrapping_add(2000))); // One good write clears it.
    assert!(!health.report(false, t.wrapping_add(2100)));
    assert!(!health.report(false, t.wrapping_add(4099)));
    assert!(health.report(false, t.wrapping_add(4100)));
}
