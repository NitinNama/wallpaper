//! Things that depend on the time: day and night wallpapers and the Pomodoro timer.

use crate::settings::{DayNight, Values};
use crate::win::Now;
use serde_json::Value;
use std::f64::consts::PI;
use std::time::{Duration, Instant};

/// Is it the turn of the wallpaper for the day?
pub fn is_day(s: &DayNight, now: Now, utc_offset: f64, place: Option<(f64, f64)>) -> bool {
    if let (true, Some((lat, lon))) = (s.by_sun, place) {
        // Near the poles the sun may set after midnight or not at all
        let (rise, set) = sun_times(now.day_of_year, utc_offset, lat, lon);
        return (now.hours - rise).rem_euclid(24.0) < set - rise;
    }
    let (start, end) = (parse_time(&s.day_start).unwrap_or(7.0), parse_time(&s.night_start).unwrap_or(19.0));
    // Also across midnight, e.g. day at 22:00 and night at 06:00
    start == end || (now.hours - start).rem_euclid(24.0) < (end - start).rem_euclid(24.0)
}

/// `7:30` as hours
fn parse_time(t: &str) -> Option<f64> {
    let (h, m) = t.split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h as f64 + m as f64 / 60.0)
}

/// Sunrise and sunset in local hours, right within a few minutes (the same formula as in livescape.js)
fn sun_times(day: u32, utc_offset: f64, lat: f64, lon: f64) -> (f64, f64) {
    let decl = (23.44 * (2.0 * PI * (284.0 + day as f64) / 365.0).sin()).to_radians();
    let phi = lat.to_radians();
    // -0.833 degrees: refraction and the radius of the sun
    let cos_h = ((-0.833f64).to_radians().sin() - phi.sin() * decl.sin()) / (phi.cos() * decl.cos());
    let half = cos_h.clamp(-1.0, 1.0).acos() * 12.0 / PI;
    let b = 2.0 * PI * (day as f64 - 81.0) / 364.0;
    let equation_of_time = (9.87 * (2.0 * b).sin() - 7.53 * b.cos() - 1.5 * b.sin()) / 60.0;
    let noon = 12.0 + utc_offset - lon / 15.0 - equation_of_time;
    (noon - half, noon + half)
}

/// Stopwatch behind the Pomodoro tile. The phases follow from the time that ran and the settings of the tile, as in tiles.js.
#[derive(Default)]
pub struct Pomodoro {
    since: Option<Instant>,
    before: Duration,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    Focus,
    Short,
    Long,
}
#[derive(Clone, Copy)]
pub struct Plan {
    work: f64,
    short: f64,
    long: f64,
    rounds: i64,
}

impl Pomodoro {
    pub fn running(&self) -> bool {
        self.since.is_some()
    }
    fn elapsed(&self) -> Duration {
        self.before + self.since.map_or(Duration::ZERO, |s| s.elapsed())
    }
    pub fn started(&self) -> bool {
        !self.elapsed().is_zero()
    }
    pub fn toggle(&mut self) {
        self.before = self.elapsed();
        self.since = if self.since.is_some() { None } else { Some(Instant::now()) };
    }
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn json(&self) -> String {
        format!("{{\"type\":\"pomodoro\",\"running\":{},\"elapsed\":{}}}", self.running(), self.elapsed().as_millis())
    }
    pub fn phase(&self, p: Plan) -> (i64, Phase) {
        phase(self.elapsed().as_secs_f64(), p)
    }
}

/// Number of the phase since the start, and its kind
fn phase(elapsed: f64, p: Plan) -> (i64, Phase) {
    let total = (p.rounds as f64 * p.work + (p.rounds - 1) as f64 * p.short + p.long) * 60.0;
    let (mut rest, mut i) = (elapsed % total, (elapsed / total) as i64 * p.rounds * 2);
    for k in 1..=p.rounds {
        let (pause, kind) = if k == p.rounds { (p.long, Phase::Long) } else { (p.short, Phase::Short) };
        for (length, kind) in [(p.work, Phase::Focus), (pause, kind)] {
            if rest < length * 60.0 {
                return (i, kind);
            }
            rest -= length * 60.0;
            i += 1;
        }
    }
    (i, Phase::Focus)
}

/// Times of the first Pomodoro tile in a layout
pub fn plan(values: &Values) -> Plan {
    let layout: Value = values.get("layout").and_then(Value::as_str).and_then(|l| serde_json::from_str(l).ok()).unwrap_or_default();
    let none = Value::Null;
    let tile = layout["tiles"].as_array().and_then(|t| t.iter().find(|t| t["type"] == "pomodoro")).unwrap_or(&none);
    let n = |k: &str, d: f64| tile[k].as_f64().map_or(d, |v| v.round().clamp(1.0, 180.0));
    Plan { work: n("work", 25.0), short: n("short", 5.0), long: n("long", 15.0), rounds: n("rounds", 4.0) as i64 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_and_night() {
        let now = |hours| Now { year: 2026, month: 6, day: 21, hours, day_of_year: 172, milli: 0 };
        let mut s = DayNight::default();
        assert!(is_day(&s, now(12.0), 0.0, None) && !is_day(&s, now(6.9), 0.0, None) && !is_day(&s, now(19.0), 0.0, None));
        (s.day_start, s.night_start) = ("22:00".into(), "06:00".into());
        assert!(is_day(&s, now(23.0), 0.0, None) && is_day(&s, now(3.0), 0.0, None) && !is_day(&s, now(12.0), 0.0, None));
        // Berlin on the longest day: 4:43 to 21:33
        let (rise, set) = sun_times(172, 2.0, 52.5, 13.4);
        assert!((rise - 4.72).abs() < 0.1 && (set - 21.55).abs() < 0.1, "{rise} {set}");
        // No sunset in the far north
        s.by_sun = true;
        assert!((0..24).all(|h| is_day(&s, now(h as f64), 2.0, Some((78.0, 15.0)))));
        assert!(!is_day(&s, now(1.0), 2.0, Some((52.5, 13.4))) && is_day(&s, now(21.0), 2.0, Some((52.5, 13.4))));
    }

    #[test]
    fn pomodoro_phases() {
        let p = plan(&Values::new());
        let at = |m: f64| phase(m * 60.0, p);
        assert_eq!((at(0.0), at(26.0), at(31.0)), ((0, Phase::Focus), (1, Phase::Short), (2, Phase::Focus)));
        assert_eq!((at(116.0), at(131.0)), ((7, Phase::Long), (8, Phase::Focus)));
    }
}
