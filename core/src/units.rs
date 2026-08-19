//! Timing newtypes: the click [`Interval`] and the run [`Duration`].
//!
//! Both wrap [`std::time::Duration`], clamp to a 1 ms minimum, and convert
//! between the units the UI exposes. They are deliberately distinct types:
//! an interval is the gap between clicks, a duration is how long a run
//! lasts. They must never be unified or converted into one another.

use std::time::Duration as StdDuration;

/// The smallest timing value peck accepts: 1 ms.
const MIN_STD: StdDuration = StdDuration::from_millis(1);

/// A time unit as offered by the UI's unit dropdowns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unit {
    Millis,
    Secs,
    Mins,
}

impl Unit {
    /// Nanoseconds in one of this unit.
    const fn nanos(self) -> u64 {
        match self {
            Unit::Millis => 1_000_000,
            Unit::Secs => 1_000_000_000,
            Unit::Mins => 60_000_000_000,
        }
    }

    /// The dropdown label for this unit.
    pub const fn label(self) -> &'static str {
        match self {
            Unit::Millis => "ms",
            Unit::Secs => "s",
            Unit::Mins => "min",
        }
    }
}

fn clamp_std(d: StdDuration) -> StdDuration {
    d.max(MIN_STD)
}

/// Converts seconds to a clamped [`StdDuration`] without any panicking path:
/// NaN, zero, and negative values clamp to the 1 ms minimum, positive
/// overflow saturates.
fn std_from_secs_f64(secs: f64) -> StdDuration {
    match StdDuration::try_from_secs_f64(secs) {
        Ok(d) => clamp_std(d),
        Err(_) if secs > 0.0 => StdDuration::MAX,
        Err(_) => MIN_STD,
    }
}

fn std_from_value(value: f64, unit: Unit) -> StdDuration {
    // Route through seconds so rounding to whole nanoseconds happens once.
    std_from_secs_f64(value * unit.nanos() as f64 / 1e9)
}

fn std_value_in(d: StdDuration, unit: Unit) -> f64 {
    d.as_nanos() as f64 / unit.nanos() as f64
}

/// The gap between synthetic clicks in Repeat mode.
///
/// Never below [`Interval::MIN`] (1 ms); every constructor clamps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Interval(StdDuration);

impl Interval {
    /// The smallest allowed interval: 1 ms.
    pub const MIN: Interval = Interval(MIN_STD);

    /// Wraps `d`, clamping to [`Interval::MIN`].
    pub fn new(d: StdDuration) -> Self {
        Self(clamp_std(d))
    }

    pub fn from_millis(ms: u64) -> Self {
        Self::new(StdDuration::from_millis(ms))
    }

    /// NaN, zero, and negative values clamp to [`Interval::MIN`].
    pub fn from_secs_f64(secs: f64) -> Self {
        Self(std_from_secs_f64(secs))
    }

    /// A spin-button value in `unit`.
    pub fn from_value(value: f64, unit: Unit) -> Self {
        Self(std_from_value(value, unit))
    }

    /// The interval that yields `cps` clicks per second.
    pub fn from_clicks_per_sec(cps: f64) -> Self {
        Self::from_secs_f64(1.0 / cps)
    }

    pub fn as_std(self) -> StdDuration {
        self.0
    }

    pub fn as_millis(self) -> u128 {
        self.0.as_millis()
    }

    pub fn as_secs_f64(self) -> f64 {
        self.0.as_secs_f64()
    }

    /// The spin-button value for this interval in `unit`.
    pub fn value_in(self, unit: Unit) -> f64 {
        std_value_in(self.0, unit)
    }

    /// Clicks per second at this interval — the `= 10 clicks / sec` readout.
    pub fn clicks_per_sec(self) -> f64 {
        1.0 / self.0.as_secs_f64()
    }
}

/// How long a run lasts when a run limit is set (`For a duration`).
///
/// Distinct from [`Interval`] on purpose: the interval is the gap between
/// clicks, this is the total runtime. Never below [`Duration::MIN`] (1 ms);
/// every constructor clamps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Duration(StdDuration);

impl Duration {
    /// The smallest allowed run duration: 1 ms.
    pub const MIN: Duration = Duration(MIN_STD);

    /// Wraps `d`, clamping to [`Duration::MIN`].
    pub fn new(d: StdDuration) -> Self {
        Self(clamp_std(d))
    }

    pub fn from_millis(ms: u64) -> Self {
        Self::new(StdDuration::from_millis(ms))
    }

    /// NaN, zero, and negative values clamp to [`Duration::MIN`].
    pub fn from_secs_f64(secs: f64) -> Self {
        Self(std_from_secs_f64(secs))
    }

    /// A spin-button value in `unit`.
    pub fn from_value(value: f64, unit: Unit) -> Self {
        Self(std_from_value(value, unit))
    }

    pub fn as_std(self) -> StdDuration {
        self.0
    }

    pub fn as_millis(self) -> u128 {
        self.0.as_millis()
    }

    pub fn as_secs_f64(self) -> f64 {
        self.0.as_secs_f64()
    }

    /// The spin-button value for this duration in `unit`.
    pub fn value_in(self, unit: Unit) -> f64 {
        std_value_in(self.0, unit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_clicks_per_sec_round_trip_is_exact() {
        for ms in [
            1u64, 2, 3, 4, 5, 7, 8, 10, 20, 25, 33, 40, 50, 100, 125, 200, 250, 333, 500, 1000,
            2500, 60_000,
        ] {
            let interval = Interval::from_millis(ms);
            let back = Interval::from_clicks_per_sec(interval.clicks_per_sec());
            assert_eq!(back, interval, "round trip failed for {ms} ms");
        }
    }

    #[test]
    fn interval_readout_matches_design_example() {
        // DESIGN.md: 100 ms shows `= 10 clicks / sec`.
        assert_eq!(Interval::from_millis(100).clicks_per_sec(), 10.0);
        assert_eq!(Interval::from_clicks_per_sec(10.0).as_millis(), 100);
    }

    #[test]
    fn interval_clamps_at_one_millisecond() {
        assert_eq!(Interval::from_millis(0), Interval::MIN);
        assert_eq!(Interval::new(StdDuration::ZERO), Interval::MIN);
        assert_eq!(Interval::from_secs_f64(0.0), Interval::MIN);
        assert_eq!(Interval::from_secs_f64(-3.0), Interval::MIN);
        assert_eq!(Interval::from_secs_f64(f64::NAN), Interval::MIN);
        assert_eq!(Interval::from_value(0.2, Unit::Millis), Interval::MIN);
        assert_eq!(Interval::from_clicks_per_sec(1e9), Interval::MIN);
        assert_eq!(Interval::from_clicks_per_sec(-5.0), Interval::MIN);
        assert_eq!(Interval::from_clicks_per_sec(f64::NAN), Interval::MIN);
    }

    #[test]
    fn interval_boundary_is_not_clamped() {
        // Exactly 1 ms (1000 clicks/sec) is legal, not clamped away.
        assert_eq!(Interval::from_clicks_per_sec(1000.0).as_millis(), 1);
        assert_eq!(Interval::from_millis(1), Interval::MIN);
    }

    #[test]
    fn interval_overflow_saturates_instead_of_panicking() {
        assert_eq!(
            Interval::from_secs_f64(f64::INFINITY).as_std(),
            StdDuration::MAX
        );
        // clicks_per_sec of 0 means "never click": saturates high, not low.
        assert_eq!(
            Interval::from_clicks_per_sec(0.0).as_std(),
            StdDuration::MAX
        );
    }

    #[test]
    fn interval_unit_conversion_edges() {
        assert_eq!(Interval::from_value(1.0, Unit::Millis).as_millis(), 1);
        assert_eq!(Interval::from_value(1.0, Unit::Secs).as_millis(), 1000);
        assert_eq!(Interval::from_value(1.0, Unit::Mins).as_millis(), 60_000);
        assert_eq!(Interval::from_value(2.5, Unit::Secs).as_millis(), 2500);

        assert_eq!(Interval::from_millis(1).value_in(Unit::Millis), 1.0);
        assert_eq!(Interval::from_millis(100).value_in(Unit::Millis), 100.0);
        assert_eq!(Interval::from_millis(1500).value_in(Unit::Secs), 1.5);
        assert_eq!(
            Interval::from_value(90.0, Unit::Secs).value_in(Unit::Mins),
            1.5
        );
        assert_eq!(
            Interval::from_value(2.5, Unit::Secs).value_in(Unit::Secs),
            2.5
        );
    }

    #[test]
    fn duration_clamps_and_converts_like_interval_but_stays_its_own_type() {
        assert_eq!(Duration::from_millis(0), Duration::MIN);
        assert_eq!(Duration::from_secs_f64(-1.0), Duration::MIN);
        assert_eq!(Duration::from_secs_f64(f64::NAN), Duration::MIN);
        assert_eq!(Duration::from_value(0.5, Unit::Millis), Duration::MIN);

        assert_eq!(Duration::from_value(1.0, Unit::Millis).as_millis(), 1);
        assert_eq!(Duration::from_value(1.0, Unit::Secs).as_millis(), 1000);
        assert_eq!(Duration::from_value(1.0, Unit::Mins).as_millis(), 60_000);
        // DESIGN.md example: 2 min 30 s.
        assert_eq!(Duration::from_value(2.5, Unit::Mins).as_millis(), 150_000);
        assert_eq!(Duration::from_millis(150_000).value_in(Unit::Mins), 2.5);
        assert_eq!(Duration::from_millis(1500).value_in(Unit::Secs), 1.5);
    }

    #[test]
    fn unit_labels_match_the_dropdowns() {
        assert_eq!(Unit::Millis.label(), "ms");
        assert_eq!(Unit::Secs.label(), "s");
        assert_eq!(Unit::Mins.label(), "min");
    }
}
