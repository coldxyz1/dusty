//! What counts as big, and what counts as forgotten.

use crate::model::{GB, Item, MB, MIN_SIZE};

pub const SIZES: [u64; 10] = [MIN_SIZE, 250 * MB, 500 * MB, GB, 2 * GB, 5 * GB, 10 * GB, 20 * GB, 50 * GB, 100 * GB];
pub const SPANS: [u32; 7] = [0, 30, 90, 180, 365, 730, 1095];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Limits {
    pub size: u64,
    pub days: u32,
}

impl Limits {
    pub fn admits(&self, item: &Item, now: i64) -> bool {
        item.size >= self.size && item.idle_days(now) >= self.days as f32
    }
}

/// 0 for something used today, 1 after five years. Recent months count for more than distant ones.
pub fn age(days: f32) -> f32 {
    const OLDEST: f32 = 1825.0;
    ((1.0 + days.clamp(0.0, OLDEST) / 45.0).ln() / (1.0 + OLDEST / 45.0).ln()).clamp(0.0, 1.0)
}

/// Position of a value among the choices.
pub fn position<T: PartialEq>(choices: &[T], value: &T) -> usize {
    choices.iter().position(|c| c == value).unwrap_or(0)
}

pub fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max.saturating_sub(1)).collect::<String>().trim_end().to_string() + "…"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn age_grows() {
        let xs: Vec<f32> = [0.0, 1.0, 30.0, 400.0, 1800.0].into_iter().map(age).collect();
        assert!(xs.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(age(99_999.0), 1.0);
    }

    #[test]
    fn shortening() {
        assert_eq!(shorten("abcdef", 4), "abc…");
        assert_eq!(shorten("abc", 4), "abc");
    }
}
