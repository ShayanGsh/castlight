//! Pure lighting effects.
//!
//! Every effect is a function of a single time value and its parameters: no
//! state, no randomness from the environment. The same `t` always produces the
//! same levels, so a UI preview can run the exact same maths as the mic.
//!
//! Levels are 0-100 brightness. Nothing here allocates or does I/O.

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Cycle length at speed 1: slow and calm.
const SLOW_PERIOD: f64 = 8.0;
/// Cycle length at speed 100.
const FAST_PERIOD: f64 = 0.6;

/// Blink stays below three on/off changes per second: a 0.72 s cycle means
/// on for 0.36 s and off for 0.36 s, i.e. 2.8 switches per second.
const MIN_BLINK_PERIOD: f64 = 0.72;
/// Lightning gets the same photosensitivity limit. With at most two flashes
/// per cycle (four brightness changes), 1.4 s keeps it at 2.9 changes/s.
const MIN_LIGHTNING_PERIOD: f64 = 1.4;

/// How a single zone is animated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// Steady level at `max`; `min` is ignored.
    #[default]
    Solid,
    /// Ease up, hold at the top, ease down, then rest at the low point.
    ///
    /// Old files may still call this `wave`; it loads as breathing.
    #[serde(alias = "wave")]
    Breathing,
    /// Quick rise, slower exponential-looking fall.
    Pulse,
    /// Square wave with 50% duty cycle.
    Blink,
    /// Two beats (lub-dub) then a rest.
    Heartbeat,
    /// Candle-like wobble, mostly bright with occasional dips.
    Flicker,
    /// Mostly dark with one or two quick bright flashes.
    Lightning,
}

/// Parameters of one zone's effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ZoneEffect {
    pub effect: Effect,
    /// 1 = slowest, 100 = fastest; clamped on use.
    pub speed: u8,
    /// Lowest brightness, 0-100; clamped on use.
    pub min: u8,
    /// Highest brightness, 0-100; clamped on use.
    pub max: u8,
}

impl Default for ZoneEffect {
    fn default() -> Self {
        ZoneEffect {
            effect: Effect::Solid,
            speed: 50,
            min: 0,
            max: 100,
        }
    }
}

impl ZoneEffect {
    pub fn new(effect: Effect, speed: u8, min: u8, max: u8) -> Self {
        ZoneEffect {
            effect,
            speed,
            min,
            max,
        }
    }

    /// A steady level at `brightness`.
    pub fn solid(brightness: u8) -> Self {
        ZoneEffect::new(Effect::Solid, 50, 0, brightness)
    }

    /// The same effect with every value brought into the accepted range.
    pub fn clamped(self) -> Self {
        ZoneEffect {
            effect: self.effect,
            speed: self.speed.clamp(1, 100),
            min: self.min.min(100),
            max: self.max.min(100),
        }
    }

    /// Brightness of this zone at `t`, 0-100.
    pub fn level(self, t: Duration) -> u8 {
        self.level_at(t.as_secs_f64(), self.period_secs())
    }

    /// Brightness of this zone at `t`, 0.0-100.0, without rounding.
    ///
    /// Animated effects carry the fraction so a slow fade can use the full byte
    /// resolution of the wire format instead of stepping whole percent.
    pub fn level_fine(self, t: Duration) -> f64 {
        self.level_fine_at(t.as_secs_f64(), self.period_secs())
    }

    /// [`ZoneEffect::level`] with the cycle length already computed, so a
    /// scene that evaluates two zones of one effect only derives it once.
    fn level_at(self, t: f64, period: f64) -> u8 {
        round_level(self.level_fine_at(t, period))
    }

    /// [`ZoneEffect::level_fine`] with the cycle length already computed.
    fn level_fine_at(self, t: f64, period: f64) -> f64 {
        let (min, max) = self.range();
        if self.effect == Effect::Solid {
            return f64::from(max);
        }

        let shape = self.shape_at(t, period).clamp(0.0, 1.0);
        // Solid and Blink are square on purpose; every other effect loses the
        // dim tail that the LED cannot show smoothly.
        let shape = match self.effect {
            Effect::Solid | Effect::Blink => shape,
            _ => floor_cut(shape),
        };
        let value = f64::from(min) + (f64::from(max) - f64::from(min)) * shape;
        value.clamp(0.0, 100.0)
    }

    /// Effective cycle length in seconds, including the photosensitivity caps.
    pub fn period_secs(self) -> f64 {
        let speed = f64::from(self.speed.clamp(1, 100));
        let period = SLOW_PERIOD * (FAST_PERIOD / SLOW_PERIOD).powf((speed - 1.0) / 99.0);
        match self.effect {
            Effect::Blink => period.max(MIN_BLINK_PERIOD),
            Effect::Lightning => period.max(MIN_LIGHTNING_PERIOD),
            _ => period,
        }
    }

    /// Highest level this zone reaches.
    fn peak(self) -> u8 {
        self.range().1
    }

    /// `(min, max)` with both values clamped and in ascending order.
    fn range(self) -> (u8, u8) {
        let min = self.min.min(100);
        let max = self.max.min(100);
        if min <= max {
            (min, max)
        } else {
            (max, min)
        }
    }

    fn shape_at(self, t: f64, period: f64) -> f64 {
        let tau = (t / period).fract();

        match self.effect {
            Effect::Solid => 1.0,
            Effect::Breathing => {
                // Roughly 40% in, 10% held at the top, 35% out, 15% resting
                // at the low point. The holds make it read as a breath rather
                // than a plain sine.
                const RISE: f64 = 0.40;
                const HOLD: f64 = 0.10;
                const FALL: f64 = 0.35;

                if tau < RISE {
                    smooth(tau / RISE)
                } else if tau < RISE + HOLD {
                    1.0
                } else if tau < RISE + HOLD + FALL {
                    1.0 - smooth((tau - RISE - HOLD) / FALL)
                } else {
                    0.0
                }
            }
            Effect::Pulse => {
                const RISE: f64 = 0.15;
                if tau < RISE {
                    smooth(tau / RISE)
                } else {
                    let fall = (tau - RISE) / (1.0 - RISE);
                    let end = (-4.0f64).exp();
                    ((-4.0 * fall).exp() - end) / (1.0 - end)
                }
            }
            Effect::Blink => {
                if tau < 0.5 {
                    1.0
                } else {
                    0.0
                }
            }
            Effect::Heartbeat => beat(tau, 0.0).max(beat(tau, 0.3)),
            Effect::Flicker => {
                // One noise bucket every tenth of a cycle; at least 50 ms so a
                // fast speed still looks like flicker rather than static.
                let bucket = (period / 10.0).max(0.05);
                value_noise(t / bucket, 0x5F35_6495).powf(0.35)
            }
            Effect::Lightning => {
                // Two flash slots on a fixed grid; the second one is skipped on
                // some cycles so the rhythm is not perfectly regular. Both are
                // far enough apart that the flashes never run into each other.
                let mut value = flash(tau);
                let cycle = (t / period).floor();
                if hash_unit(cycle, 0x68EB_C8DD) < 0.55 {
                    value = value.max(flash(tau - 0.62));
                }
                value
            }
        }
    }
}

/// How the two zones of a [`Scene::Linked`] effect relate to each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Both zones show the same moment.
    #[default]
    Sync,
    /// The top zone trails the bottom by half a cycle.
    Alternate,
    /// The top zone trails the bottom by a quarter cycle.
    Travel,
}

impl Phase {
    fn offset(self, period: f64) -> Duration {
        let seconds = match self {
            Phase::Sync => 0.0,
            Phase::Alternate => period / 2.0,
            Phase::Travel => period / 4.0,
        };
        Duration::from_secs_f64(seconds)
    }
}

/// What the driver should show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Scene {
    /// Each zone runs its own effect.
    Zones {
        #[serde(default)]
        top: ZoneEffect,
        #[serde(default)]
        bottom: ZoneEffect,
    },
    /// One effect for both zones, offset by `phase`.
    Linked {
        #[serde(default)]
        effect: ZoneEffect,
        #[serde(default)]
        phase: Phase,
    },
    /// Send no frames and let the mic's built-in wave take over.
    MicWave,
}

impl Scene {
    /// Two solid zones at the given brightness.
    pub fn solid(top: u8, bottom: u8) -> Self {
        Scene::Zones {
            top: ZoneEffect::solid(top),
            bottom: ZoneEffect::solid(bottom),
        }
    }

    /// Levels for the next frame as `[bottom, top]`, or `None` for
    /// [`Scene::MicWave`] (where no frame should be sent at all).
    ///
    /// Whole percent, rounded. The mic itself is driven with
    /// [`Scene::levels_fine`]; these are the values the UI and listener see.
    ///
    /// The order matches the wire format's slots, so the driver can pass the
    /// two values straight to `send_frame` in reverse.
    pub fn levels(&self, t: Duration) -> Option<[u8; 2]> {
        self.levels_fine(t).map(round_levels)
    }

    /// Like [`Scene::levels`], but with the fractional 0.0-100.0 level each
    /// zone actually has at `t`.
    pub fn levels_fine(&self, t: Duration) -> Option<[f64; 2]> {
        match *self {
            Scene::Zones { top, bottom } => Some([bottom.level_fine(t), top.level_fine(t)]),
            Scene::Linked { effect, phase } => {
                let period = effect.period_secs();
                let later = t + phase.offset(period);
                Some([
                    effect.level_fine_at(t.as_secs_f64(), period),
                    effect.level_fine_at(later.as_secs_f64(), period),
                ])
            }
            Scene::MicWave => None,
        }
    }

    /// Highest level each zone reaches, as `[bottom, top]`.
    ///
    /// Used for the old two-slider UI, which only understands plain levels.
    /// [`Scene::MicWave`] reports `[0, 0]` because it has no fixed brightness.
    pub fn peak_levels(&self) -> [u8; 2] {
        match *self {
            Scene::Zones { top, bottom } => [bottom.peak(), top.peak()],
            Scene::Linked { effect, .. } => [effect.peak(), effect.peak()],
            Scene::MicWave => [0, 0],
        }
    }

    /// Bring every value into the accepted range.
    pub fn clamped(self) -> Self {
        match self {
            Scene::Zones { top, bottom } => Scene::Zones {
                top: top.clamped(),
                bottom: bottom.clamped(),
            },
            Scene::Linked { effect, phase } => Scene::Linked {
                effect: effect.clamped(),
                phase,
            },
            Scene::MicWave => Scene::MicWave,
        }
    }
}

/// A fractional level rounded to whole percent, clamped to the accepted range.
fn round_level(level: f64) -> u8 {
    level.round().clamp(0.0, 100.0) as u8
}

/// `[bottom, top]` rounded to the whole percent the UI and listener expect.
pub(crate) fn round_levels([bottom, top]: [f64; 2]) -> [u8; 2] {
    [round_level(bottom), round_level(top)]
}

/// How much of a shape's low end the LED cannot show smoothly.
///
/// The LED only accepts brightness bytes 0..=242, and the dim bytes are huge
/// perceptual jumps: 1 to 0 turns the light off, while 2 to 1 halves it. A
/// curve that lingers in the last few percent therefore fades in a handful of
/// visible steps, which reads as a low frame rate. Skipping the lowest 5% of
/// every animated shape keeps the top exactly where it was, but makes the
/// approach to the low point about three times steeper, so the tail finishes
/// in a frame or two instead of crawling through 4, 3, 2, 1.
const CUT: f64 = 0.05;

/// Rescale a shape so its lowest [`CUT`] of the range sits at zero.
fn floor_cut(shape: f64) -> f64 {
    ((shape - CUT) / (1.0 - CUT)).max(0.0)
}

/// One heartbeat's envelope: quick rise, quick fall, silence.
fn beat(tau: f64, at: f64) -> f64 {
    const RISE: f64 = 0.03;
    const SPAN: f64 = 0.22;
    let end = (-5.0f64).exp();

    let x = tau - at;
    if !(0.0..SPAN).contains(&x) {
        0.0
    } else if x < RISE {
        smooth(x / RISE)
    } else {
        // Normalized like Pulse's fall, so the beat reaches zero exactly at the
        // end of its span instead of dropping from a few percent.
        let fall = (x - RISE) / (SPAN - RISE);
        ((-5.0 * fall).exp() - end) / (1.0 - end)
    }
}

/// A lightning flash: instant full brightness, then a quick decay that reaches
/// zero exactly at the end of its span.
fn flash(x: f64) -> f64 {
    const SPAN: f64 = 0.55;
    let end = (-5.0 * SPAN).exp();

    if !(0.0..SPAN).contains(&x) {
        0.0
    } else {
        ((-5.0 * x).exp() - end) / (1.0 - end)
    }
}

/// Smootherstep-ish easing used by the smooth shapes.
fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Smooth, deterministic value noise in `0..=1`, sampled once per unit of
/// `pos` and interpolated in between.
fn value_noise(pos: f64, seed: u32) -> f64 {
    let base = pos.floor();
    let frac = pos - base;
    let a = hash_unit(base, seed);
    let b = hash_unit(base + 1.0, seed);
    a + (b - a) * smooth(frac)
}

/// Deterministic 0..1 value for a bucket index.
fn hash_unit(bucket: f64, seed: u32) -> f64 {
    let n = bucket as i64 as u64;
    let h = hash_u32((n as u32) ^ ((n >> 32) as u32) ^ seed);
    f64::from(h >> 8) / f64::from(1u32 << 24)
}

/// Small integer avalanche hash (the "lowbias32" mix).
fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    x
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const ALL_EFFECTS: [Effect; 7] = [
        Effect::Solid,
        Effect::Breathing,
        Effect::Pulse,
        Effect::Blink,
        Effect::Heartbeat,
        Effect::Flicker,
        Effect::Lightning,
    ];

    fn duration(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    fn scene_with(effect: Effect, speed: u8, min: u8, max: u8) -> Scene {
        Scene::Linked {
            effect: ZoneEffect::new(effect, speed, min, max),
            phase: Phase::Sync,
        }
    }

    #[test]
    fn every_effect_stays_inside_its_range() {
        for effect in ALL_EFFECTS {
            for speed in [1, 25, 50, 75, 100] {
                let scene = scene_with(effect, speed, 10, 90);
                for ms in (0..10_000).step_by(10) {
                    let [bottom, top] = scene.levels(duration(ms)).unwrap();
                    assert!(
                        (10..=90).contains(&bottom) && (10..=90).contains(&top),
                        "{effect:?} at speed {speed} produced {bottom}/{top} at {ms} ms"
                    );
                }
            }
        }
    }

    #[test]
    fn every_effect_stays_between_min_and_max_for_narrow_ranges() {
        let ranges: [(u8, u8); 5] = [(0, 100), (10, 90), (0, 5), (97, 100), (40, 40)];

        for effect in ALL_EFFECTS {
            for (min, max) in ranges {
                for speed in [1, 50, 100] {
                    let zone = ZoneEffect::new(effect, speed, min, max);
                    for ms in (0..3_000).step_by(7) {
                        let fine = zone.level_fine(duration(ms));
                        assert!(
                            (f64::from(min)..=f64::from(max)).contains(&fine),
                            "{effect:?} {min}..={max} at speed {speed} produced {fine} at {ms} ms"
                        );
                        let coarse = zone.level(duration(ms));
                        assert!(
                            (min..=max).contains(&coarse),
                            "{effect:?} {min}..={max} at speed {speed} produced {coarse} at {ms} ms"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn fades_reach_min_during_their_cycle() {
        for effect in [Effect::Pulse, Effect::Breathing, Effect::Lightning] {
            let zone = ZoneEffect::new(effect, 50, 7, 93);
            let cycle = zone.period_secs();
            for cycle_index in 0..3 {
                let start = cycle_index as f64 * cycle;
                let mut reached = false;
                for ms in 0..(cycle * 1_000.0).round() as u64 {
                    let t = start + f64::from(ms as u32) / 1_000.0;
                    if zone.level(Duration::from_secs_f64(t)) == 7 {
                        reached = true;
                        break;
                    }
                }
                assert!(
                    reached,
                    "{effect:?} never reached min in cycle {cycle_index}"
                );
            }
        }
    }

    #[test]
    fn lightning_fade_has_no_sudden_downward_step() {
        // The old flash ended at exp(-2.75) ~= 6% and dropped straight to zero.
        let zone = ZoneEffect::new(Effect::Lightning, 50, 0, 100);
        let mut previous = zone.level_fine(Duration::ZERO);
        for ms in (10..=10_000).step_by(10) {
            let level = zone.level_fine(duration(ms));
            let drop = previous - level;
            assert!(
                drop <= 3.0,
                "lightning dropped {drop:.1} points between {} and {ms} ms",
                ms - 10
            );
            previous = level;
        }
    }

    #[test]
    fn beat_and_flash_finish_their_fades_at_zero() {
        // Both used to stop a few percent above zero and then jump to nothing.
        assert!(beat(0.22 - 1e-9, 0.0) < 1e-6);
        assert!(flash(0.55 - 1e-9) < 1e-6);
        // The onset is unchanged: a flash is instantly full, a beat peaks at
        // the end of its short rise.
        assert!((flash(0.0) - 1.0).abs() < 1e-9);
        assert!((beat(0.03, 0.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn solid_uses_max_and_ignores_min() {
        let effect = ZoneEffect::new(Effect::Solid, 1, 0, 37);
        assert_eq!(effect.level(Duration::ZERO), 37);
        assert_eq!(effect.level(duration(1234)), 37);

        assert_eq!(Scene::solid(15, 0).levels(duration(999)).unwrap(), [0, 15]);
    }

    #[test]
    fn fine_levels_round_to_the_reported_levels() {
        for effect in ALL_EFFECTS {
            for speed in [1, 50, 100] {
                let zone = ZoneEffect::new(effect, speed, 10, 90);
                for ms in (0..5_000).step_by(7) {
                    let fine = zone.level_fine(duration(ms));
                    assert!(
                        (10.0..=90.0).contains(&fine),
                        "{effect:?} at speed {speed} produced {fine} at {ms} ms"
                    );
                    assert_eq!(zone.level(duration(ms)), fine.round() as u8);
                }
            }
        }
    }

    #[test]
    fn scene_fine_levels_round_to_scene_levels() {
        for effect in ALL_EFFECTS {
            for phase in [Phase::Sync, Phase::Alternate, Phase::Travel] {
                let scene = Scene::Linked {
                    effect: ZoneEffect::new(effect, 40, 5, 95),
                    phase,
                };
                for ms in (0..5_000).step_by(11) {
                    assert_eq!(
                        scene.levels_fine(duration(ms)).map(round_levels),
                        scene.levels(duration(ms)),
                        "{effect:?} {phase:?} at {ms} ms"
                    );
                }
            }
        }
        assert_eq!(Scene::MicWave.levels_fine(duration(0)), None);
    }

    #[test]
    fn a_slow_narrow_fade_uses_more_byte_steps_than_whole_percent() {
        // 0-5% would step visibly when rounded to whole percent; carrying the
        // fraction fills the bytes in between.
        let zone = ZoneEffect::new(Effect::Breathing, 1, 0, 5);
        let mut fine = std::collections::BTreeSet::new();
        let mut coarse = std::collections::BTreeSet::new();
        for ms in (0..10_000).step_by(5) {
            let level = zone.level_fine(duration(ms));
            fine.insert(crate::protocol::data_packet_fine(level, 0.0)[5]);
            coarse.insert(zone.level(duration(ms)));
        }
        assert!(
            fine.len() > coarse.len(),
            "fine used {} byte steps, whole percent used {}",
            fine.len(),
            coarse.len()
        );
    }

    #[test]
    fn same_time_gives_the_same_output() {
        for effect in ALL_EFFECTS {
            let scene = Scene::Linked {
                effect: ZoneEffect::new(effect, 73, 5, 95),
                phase: Phase::Travel,
            };
            for ms in [0, 10, 555, 2_000, 7_777] {
                assert_eq!(
                    scene.levels(duration(ms)),
                    scene.levels(duration(ms)),
                    "{effect:?} is not pure"
                );
            }
        }
    }

    /// Number of times the light crosses the halfway mark in `seconds`.
    fn switches(scene: &Scene, seconds: u64) -> usize {
        let mut last: Option<bool> = None;
        let mut count = 0;
        for ms in (0..=seconds * 1000).step_by(10) {
            let [bottom, top] = scene.levels(duration(ms)).unwrap();
            let on = bottom >= 50 && top >= 50;
            if let Some(previous) = last {
                if previous != on {
                    count += 1;
                }
            }
            last = Some(on);
        }
        count
    }

    #[test]
    fn blink_never_switches_faster_than_three_times_a_second() {
        let scene = scene_with(Effect::Blink, 100, 0, 100);
        let count = switches(&scene, 10);
        assert!(
            count <= 30,
            "blink switched {count} times in 10 s at speed 100"
        );
    }

    #[test]
    fn lightning_never_switches_faster_than_three_times_a_second() {
        let scene = scene_with(Effect::Lightning, 100, 0, 100);
        let count = switches(&scene, 10);
        assert!(
            count <= 30,
            "lightning switched {count} times in 10 s at speed 100"
        );
    }

    #[test]
    fn alternate_offsets_breathing_by_half_a_cycle() {
        let effect = ZoneEffect::new(Effect::Breathing, 50, 0, 100);
        let alternate = Scene::Linked {
            effect,
            phase: Phase::Alternate,
        };
        let sync = Scene::Linked {
            effect,
            phase: Phase::Sync,
        };
        let half = Duration::from_secs_f64(effect.period_secs() / 2.0);

        for ms in (0..2_000).step_by(10) {
            let t = duration(ms);
            let [_, top] = alternate.levels(t).unwrap();
            let [bottom, _] = sync.levels(t + half).unwrap();
            assert!(
                top.abs_diff(bottom) <= 1,
                "at {ms} ms alternate top {top} != sync bottom {bottom}"
            );
        }
    }

    #[test]
    fn mic_wave_sends_nothing() {
        assert_eq!(Scene::MicWave.levels(duration(0)), None);
        assert_eq!(Scene::MicWave.levels(duration(60_000)), None);
        assert_eq!(Scene::MicWave.peak_levels(), [0, 0]);
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let scene = Scene::Zones {
            top: ZoneEffect::new(Effect::Breathing, 0, 250, 255),
            bottom: ZoneEffect::new(Effect::Solid, 250, 200, 255),
        }
        .clamped();

        for ms in (0..1_000).step_by(10) {
            let [bottom, top] = scene.levels(duration(ms)).unwrap();
            assert!(bottom <= 100 && top <= 100);
        }
        assert_eq!(scene.peak_levels(), [100, 100]);

        // Even without `clamped`, using the values never panics.
        let raw = ZoneEffect::new(Effect::Pulse, 200, 250, 255);
        assert!((0..=100).contains(&raw.level(duration(17))));
    }

    #[test]
    fn scene_variants_round_trip_through_json() {
        let scenes = [
            Scene::solid(15, 0),
            Scene::Zones {
                top: ZoneEffect::new(Effect::Lightning, 80, 5, 100),
                bottom: ZoneEffect::new(Effect::Flicker, 30, 0, 60),
            },
            Scene::Linked {
                effect: ZoneEffect::new(Effect::Blink, 50, 0, 100),
                phase: Phase::Sync,
            },
            Scene::Linked {
                effect: ZoneEffect::new(Effect::Breathing, 20, 10, 90),
                phase: Phase::Alternate,
            },
            Scene::Linked {
                effect: ZoneEffect::new(Effect::Pulse, 70, 0, 100),
                phase: Phase::Travel,
            },
            Scene::MicWave,
        ];

        for scene in scenes {
            let json = serde_json::to_string(&scene).unwrap();
            let back: Scene = serde_json::from_str(&json).unwrap();
            assert_eq!(back, scene, "round trip failed for {json}");
        }
    }

    #[test]
    fn json_shape_is_readable() {
        let zones = serde_json::to_value(Scene::solid(15, 0)).unwrap();
        assert_eq!(zones["mode"], "zones");
        assert_eq!(zones["top"]["effect"], "solid");
        assert_eq!(zones["top"]["max"], 15);
        assert_eq!(zones["bottom"]["max"], 0);

        let linked = serde_json::to_value(Scene::Linked {
            effect: ZoneEffect::new(Effect::Blink, 40, 0, 100),
            phase: Phase::Travel,
        })
        .unwrap();
        assert_eq!(linked["mode"], "linked");
        assert_eq!(linked["effect"]["effect"], "blink");
        assert_eq!(linked["phase"], "travel");

        assert_eq!(
            serde_json::to_value(Scene::MicWave).unwrap(),
            serde_json::json!({ "mode": "mic_wave" })
        );
    }

    #[test]
    fn missing_zone_fields_use_defaults() {
        let scene: Scene = serde_json::from_str(r#"{ "mode": "zones", "top": {} }"#).unwrap();
        assert_eq!(
            scene,
            Scene::Zones {
                top: ZoneEffect::default(),
                bottom: ZoneEffect::default(),
            }
        );
    }

    #[test]
    fn old_wave_effect_name_loads_as_breathing() {
        let effect: ZoneEffect =
            serde_json::from_str(r#"{ "effect": "wave", "speed": 40, "min": 5, "max": 60 }"#)
                .unwrap();
        assert_eq!(effect.effect, Effect::Breathing);

        let scene: Scene = serde_json::from_str(
            r#"{ "mode": "linked", "effect": { "effect": "wave" }, "phase": "sync" }"#,
        )
        .unwrap();
        let Scene::Linked { effect, .. } = scene else {
            panic!("expected a linked scene");
        };
        assert_eq!(effect.effect, Effect::Breathing);
    }

    #[test]
    fn breathing_holds_at_the_top_and_rests_at_the_bottom() {
        let effect = ZoneEffect::new(Effect::Breathing, 1, 0, 100);
        let at = |ms| effect.level(duration(ms));

        assert_eq!(at(0), 0);
        assert!(at(2_000) > 0 && at(2_000) < 100);
        assert_eq!(at(3_200), 100);
        assert_eq!(at(3_900), 100);
        assert!(at(5_000) > 0 && at(5_000) < 100);
        assert_eq!(at(6_800), 0);
        assert_eq!(at(7_800), 0);
    }

    #[test]
    fn speed_maps_slow_to_fast() {
        let slow = ZoneEffect::new(Effect::Breathing, 1, 0, 100).period_secs();
        let fast = ZoneEffect::new(Effect::Breathing, 100, 0, 100).period_secs();
        assert!((slow - 8.0).abs() < 1e-9);
        assert!((fast - 0.6).abs() < 1e-9);
        assert!(slow > fast);
    }
}
