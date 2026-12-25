//! Drift-free practice timer state machine, warning tiers, milestone triggers,
//! stage break countdown, and exact active practice time tracking.

use std::time::{Duration, Instant};

use crate::model::INFINITE_DURATION_SECS;

const MILESTONE_HALF: u8 = 1 << 0;
const MILESTONE_QUARTER: u8 = 1 << 1;
const MILESTONE_TENTH: u8 = 1 << 2;
const COUNTDOWN_BEEP_MAX_SECS: u32 = 4;

/// High-level lifecycle phase of a practice session timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionPhase {
    Setup,
    Playing,
    Paused,
    StageBreak,
    Finished,
}

/// Visual warning tier derived from remaining time ratio and absolute seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerUrgency {
    Normal,
    Warning,
    Urgent,
    Critical,
}

/// One-shot pop animation thresholds crossed during a playing image countdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Milestone {
    Half,
    Quarter,
    Tenth,
}

/// Result produced by advancing [`SessionTimer::tick`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TickResult {
    pub remaining_secs: u32,
    pub countdown_beep: Option<u32>,
    pub milestone: Option<Milestone>,
    pub expired: bool,
}

/// Monotonic, drift-free session timer that tracks countdown state separately
/// from flushed `daily_log` active practice seconds.
#[derive(Debug, Clone)]
pub struct SessionTimer {
    phase: SessionPhase,
    total_duration_secs: u32,
    remaining_duration: Duration,
    deadline: Option<Instant>,
    session_accumulated: Duration,
    active_run_start: Option<Instant>,
    last_flushed_total_secs: u64,
    total_active_secs_snapshot: u64,
    emitted_beeps: u8,
    emitted_milestones: u8,
}

impl Default for SessionTimer {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionTimer {
    /// Creates a new timer in [`SessionPhase::Setup`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            phase: SessionPhase::Setup,
            total_duration_secs: 0,
            remaining_duration: Duration::ZERO,
            deadline: None,
            session_accumulated: Duration::ZERO,
            active_run_start: None,
            last_flushed_total_secs: 0,
            total_active_secs_snapshot: 0,
            emitted_beeps: 0,
            emitted_milestones: 0,
        }
    }

    #[must_use]
    pub fn phase(&self) -> SessionPhase {
        self.phase
    }

    #[must_use]
    pub fn is_infinite(&self) -> bool {
        self.total_duration_secs >= INFINITE_DURATION_SECS
    }

    #[must_use]
    pub fn total_duration_secs(&self) -> u32 {
        self.total_duration_secs
    }

    /// Starts (or restarts) playing an image with the given duration.
    ///
    /// Transitions any phase into [`SessionPhase::Playing`], resets per-image
    /// beep/milestone masks, and guarantees the active practice clock is running
    /// (fixing the legacy bug where `ArrowLeft` from `Paused` left the active
    /// timer stopped).
    pub fn start_image(&mut self, duration_secs: u32, now: Instant) {
        if matches!(self.phase, SessionPhase::Setup | SessionPhase::Finished) {
            self.session_accumulated = Duration::ZERO;
            self.last_flushed_total_secs = 0;
            self.total_active_secs_snapshot = 0;
            self.active_run_start = None;
        }

        self.phase = SessionPhase::Playing;
        self.total_duration_secs = duration_secs;
        self.emitted_beeps = 0;
        self.emitted_milestones = 0;

        if duration_secs >= INFINITE_DURATION_SECS {
            self.remaining_duration = Duration::from_secs(u64::from(INFINITE_DURATION_SECS));
            self.deadline = None;
        } else {
            let duration = Duration::from_secs(u64::from(duration_secs));
            self.remaining_duration = duration;
            self.deadline = now.checked_add(duration);
        }

        if self.active_run_start.is_none() {
            self.active_run_start = Some(now);
        }
    }

    /// Enters [`SessionPhase::StageBreak`], pausing active practice time so
    /// break duration is excluded from `daily_log`.
    pub fn start_break(&mut self, break_duration_secs: u32, auto_continue: bool, now: Instant) {
        self.commit_active_span(now);
        self.phase = SessionPhase::StageBreak;
        self.total_duration_secs = break_duration_secs;
        let duration = Duration::from_secs(u64::from(break_duration_secs));
        self.remaining_duration = duration;
        self.deadline = if auto_continue && break_duration_secs < INFINITE_DURATION_SECS {
            now.checked_add(duration)
        } else {
            None
        };
        self.emitted_beeps = 0;
        self.emitted_milestones = 0;
    }

    /// Pauses an active [`SessionPhase::Playing`] countdown and commits active
    /// practice time elapsed so far.
    pub fn pause(&mut self, now: Instant) {
        if self.phase != SessionPhase::Playing {
            return;
        }
        self.remaining_duration = self.current_remaining(now);
        self.deadline = None;
        self.commit_active_span(now);
        self.phase = SessionPhase::Paused;
    }

    /// Resumes a [`SessionPhase::Paused`] countdown and restarts the active
    /// practice clock.
    pub fn resume(&mut self, now: Instant) {
        if self.phase != SessionPhase::Paused {
            return;
        }
        self.phase = SessionPhase::Playing;
        self.deadline = if self.is_infinite() {
            None
        } else {
            now.checked_add(self.remaining_duration)
        };
        if self.active_run_start.is_none() {
            self.active_run_start = Some(now);
        }
    }

    /// Toggles between [`SessionPhase::Playing`] and [`SessionPhase::Paused`].
    pub fn toggle_pause(&mut self, now: Instant) {
        match self.phase {
            SessionPhase::Playing => self.pause(now),
            SessionPhase::Paused => self.resume(now),
            SessionPhase::Setup | SessionPhase::StageBreak | SessionPhase::Finished => {}
        }
    }

    /// Adjusts remaining time by `delta_secs` while playing or paused in a
    /// finite-duration image. Subtractions clamp at a minimum of `1s`, and
    /// positive adjustments re-arm crossed countdown beep slots.
    pub fn adjust_seconds(&mut self, delta_secs: i32, now: Instant) {
        if self.is_infinite() || !matches!(self.phase, SessionPhase::Playing | SessionPhase::Paused)
        {
            return;
        }

        let current = self.current_remaining(now);
        let delta = Duration::from_secs(u64::from(delta_secs.unsigned_abs()));
        let new_remaining = if delta_secs >= 0 {
            current.saturating_add(delta)
        } else {
            current.saturating_sub(delta).max(Duration::from_secs(1))
        };

        self.remaining_duration = new_remaining;
        if self.phase == SessionPhase::Playing {
            self.deadline = now.checked_add(new_remaining);
        }

        if delta_secs > 0 {
            let new_remaining_secs = ceil_secs(new_remaining);
            for sec in 1..=COUNTDOWN_BEEP_MAX_SECS {
                if new_remaining_secs >= sec {
                    self.emitted_beeps &= !(1_u8 << (sec - 1));
                }
            }
        }
    }

    /// Advances the timer against `now` without cumulative frame drift.
    pub fn tick(&mut self, now: Instant) -> TickResult {
        match self.phase {
            SessionPhase::Setup | SessionPhase::Paused | SessionPhase::Finished => TickResult {
                remaining_secs: self.remaining_secs(now),
                countdown_beep: None,
                milestone: None,
                expired: false,
            },
            SessionPhase::Playing => {
                if self.is_infinite() {
                    return TickResult {
                        remaining_secs: INFINITE_DURATION_SECS,
                        countdown_beep: None,
                        milestone: None,
                        expired: false,
                    };
                }

                let Some(deadline) = self.deadline else {
                    return TickResult {
                        remaining_secs: 0,
                        countdown_beep: None,
                        milestone: None,
                        expired: false,
                    };
                };

                let rem = deadline.saturating_duration_since(now);
                if rem.is_zero() {
                    self.remaining_duration = Duration::ZERO;
                    self.deadline = None;
                    return TickResult {
                        remaining_secs: 0,
                        countdown_beep: None,
                        milestone: None,
                        expired: true,
                    };
                }

                let remaining_secs = ceil_secs(rem);
                let countdown_beep = self.check_and_mark_beep(remaining_secs);
                let milestone = self.check_and_mark_milestone(rem);

                TickResult {
                    remaining_secs,
                    countdown_beep,
                    milestone,
                    expired: false,
                }
            }
            SessionPhase::StageBreak => {
                let Some(deadline) = self.deadline else {
                    return TickResult {
                        remaining_secs: self.remaining_secs(now),
                        countdown_beep: None,
                        milestone: None,
                        expired: false,
                    };
                };

                let rem = deadline.saturating_duration_since(now);
                if rem.is_zero() {
                    self.remaining_duration = Duration::ZERO;
                    self.deadline = None;
                    TickResult {
                        remaining_secs: 0,
                        countdown_beep: None,
                        milestone: None,
                        expired: true,
                    }
                } else {
                    TickResult {
                        remaining_secs: ceil_secs(rem),
                        countdown_beep: None,
                        milestone: None,
                        expired: false,
                    }
                }
            }
        }
    }

    /// Returns ceiling remaining whole seconds, or [`INFINITE_DURATION_SECS`]
    /// in infinite mode.
    #[must_use]
    pub fn remaining_secs(&self, now: Instant) -> u32 {
        if self.is_infinite() {
            return INFINITE_DURATION_SECS;
        }
        ceil_secs(self.current_remaining(now))
    }

    /// Returns remaining fraction clamped to `0.0..=1.0` (`1.0` in infinite mode).
    #[must_use]
    pub fn progress_ratio(&self, now: Instant) -> f32 {
        if self.is_infinite() {
            return 1.0;
        }
        if self.total_duration_secs == 0 {
            return 0.0;
        }
        let rem = self.current_remaining(now).as_secs_f64();
        let total = f64::from(self.total_duration_secs);
        (rem / total).clamp(0.0, 1.0) as f32
    }

    /// Returns the color warning tier for the current remaining time.
    #[must_use]
    pub fn urgency(&self, now: Instant) -> TimerUrgency {
        if self.is_infinite() || self.phase == SessionPhase::Setup {
            return TimerUrgency::Normal;
        }
        if self.is_within_fraction(now, 10) || self.remaining_secs(now) <= 5 {
            TimerUrgency::Critical
        } else if self.is_within_fraction(now, 4) {
            TimerUrgency::Urgent
        } else if self.is_within_fraction(now, 2) {
            TimerUrgency::Warning
        } else {
            TimerUrgency::Normal
        }
    }

    /// Returns `true` when actively playing a finite image at or below `10%`
    /// remaining duration.
    #[must_use]
    pub fn should_pulse(&self, now: Instant) -> bool {
        !self.is_infinite()
            && self.phase == SessionPhase::Playing
            && self.is_within_fraction(now, 10)
    }

    /// Returns only the whole active seconds accumulated since the last flush
    /// for writing to `daily_log`, without resetting [`Self::actual_elapsed_seconds`].
    pub fn take_unflushed_active_seconds(&mut self, now: Instant) -> u64 {
        let total = self.total_active_secs_at(now);
        let delta = total.saturating_sub(self.last_flushed_total_secs);
        self.last_flushed_total_secs = self.last_flushed_total_secs.saturating_add(delta);
        delta
    }

    /// Freezes the session in [`SessionPhase::Finished`], snapshots the final
    /// active duration, and returns only the unflushed delta seconds to write
    /// to `daily_log`. Subsequent calls return `0` (fixing the legacy Bug #6
    /// double-counting issue).
    pub fn finish(&mut self, now: Instant) -> u64 {
        if self.phase == SessionPhase::Finished {
            return 0;
        }
        self.remaining_duration = self.current_remaining(now);
        self.deadline = None;
        self.commit_active_span(now);
        self.phase = SessionPhase::Finished;
        let total = self.session_accumulated.as_secs();
        self.total_active_secs_snapshot = total;
        let delta = total.saturating_sub(self.last_flushed_total_secs);
        self.last_flushed_total_secs = total;
        delta
    }

    /// Returns any unflushed active practice seconds and resets the timer back
    /// to [`SessionPhase::Setup`].
    pub fn stop_to_setup(&mut self, now: Instant) -> u64 {
        let delta = if self.phase == SessionPhase::Finished {
            let total = self.total_active_secs_snapshot;
            let unflushed = total.saturating_sub(self.last_flushed_total_secs);
            self.last_flushed_total_secs = total;
            unflushed
        } else {
            self.take_unflushed_active_seconds(now)
        };
        *self = Self::new();
        delta
    }

    /// Returns the true total active practice seconds for this session, never
    /// zeroed by [`Self::take_unflushed_active_seconds`].
    #[must_use]
    pub fn actual_elapsed_seconds(&self, now: Instant) -> u64 {
        self.total_active_secs_at(now)
    }

    fn current_remaining(&self, now: Instant) -> Duration {
        if self.is_infinite() {
            return Duration::from_secs(u64::from(INFINITE_DURATION_SECS));
        }
        match self.phase {
            SessionPhase::Playing | SessionPhase::StageBreak => {
                self.deadline.map_or(self.remaining_duration, |deadline| {
                    deadline.saturating_duration_since(now)
                })
            }
            SessionPhase::Setup | SessionPhase::Paused | SessionPhase::Finished => {
                self.remaining_duration
            }
        }
    }

    fn commit_active_span(&mut self, now: Instant) {
        if let Some(start) = self.active_run_start.take() {
            let elapsed = now.saturating_duration_since(start);
            self.session_accumulated = self.session_accumulated.saturating_add(elapsed);
        }
    }

    fn total_active_secs_at(&self, now: Instant) -> u64 {
        if self.phase == SessionPhase::Finished {
            return self.total_active_secs_snapshot;
        }
        let running = self
            .active_run_start
            .map_or(Duration::ZERO, |start| now.saturating_duration_since(start));
        self.session_accumulated.saturating_add(running).as_secs()
    }

    fn is_within_fraction(&self, now: Instant, denom: u128) -> bool {
        if self.is_infinite() || self.total_duration_secs == 0 {
            return false;
        }
        let total_nanos = Duration::from_secs(u64::from(self.total_duration_secs)).as_nanos();
        let rem_nanos = self.current_remaining(now).as_nanos();
        rem_nanos.saturating_mul(denom) <= total_nanos
    }

    fn check_and_mark_beep(&mut self, remaining_secs: u32) -> Option<u32> {
        if !(1..=COUNTDOWN_BEEP_MAX_SECS).contains(&remaining_secs) {
            return None;
        }
        let bit = 1_u8 << (remaining_secs - 1);
        let emit = (self.emitted_beeps & bit) == 0;
        for sec in remaining_secs..=COUNTDOWN_BEEP_MAX_SECS {
            self.emitted_beeps |= 1_u8 << (sec - 1);
        }
        emit.then_some(remaining_secs)
    }

    fn check_and_mark_milestone(&mut self, rem: Duration) -> Option<Milestone> {
        if self.total_duration_secs == 0 {
            return None;
        }
        let total_nanos = Duration::from_secs(u64::from(self.total_duration_secs)).as_nanos();
        let rem_nanos = rem.as_nanos();

        if rem_nanos.saturating_mul(10) <= total_nanos {
            let emit = (self.emitted_milestones & MILESTONE_TENTH) == 0;
            self.emitted_milestones |= MILESTONE_HALF | MILESTONE_QUARTER | MILESTONE_TENTH;
            emit.then_some(Milestone::Tenth)
        } else if rem_nanos.saturating_mul(4) <= total_nanos {
            let emit = (self.emitted_milestones & MILESTONE_QUARTER) == 0;
            self.emitted_milestones |= MILESTONE_HALF | MILESTONE_QUARTER;
            emit.then_some(Milestone::Quarter)
        } else if rem_nanos.saturating_mul(2) <= total_nanos {
            let emit = (self.emitted_milestones & MILESTONE_HALF) == 0;
            self.emitted_milestones |= MILESTONE_HALF;
            emit.then_some(Milestone::Half)
        } else {
            None
        }
    }
}

fn ceil_secs(duration: Duration) -> u32 {
    let secs = duration.as_secs();
    let rounded = if duration.subsec_nanos() > 0 {
        secs.saturating_add(1)
    } else {
        secs
    };
    u32::try_from(rounded).unwrap_or(u32::MAX)
}

/// Formats a duration in seconds as `"MM:SS"`, `"HH:MM:SS"` (for `>= 3600s`),
/// or `"∞"` for infinite durations (`>= INFINITE_DURATION_SECS`).
#[must_use]
pub fn format_mm_ss(secs: u32) -> String {
    if secs >= INFINITE_DURATION_SECS {
        return "∞".to_string();
    }
    if secs >= 3600 {
        let hours = secs / 3600;
        let mins = (secs % 3600) / 60;
        let rem_secs = secs % 60;
        format!("{hours:02}:{mins:02}:{rem_secs:02}")
    } else {
        let mins = secs / 60;
        let rem_secs = secs % 60;
        format!("{mins:02}:{rem_secs:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    fn millis(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn new_timer_starts_in_setup() {
        let t0 = Instant::now();
        let timer = SessionTimer::new();
        assert_eq!(timer.phase(), SessionPhase::Setup);
        assert!(!timer.is_infinite());
        assert_eq!(timer.total_duration_secs(), 0);
        assert_eq!(timer.remaining_secs(t0), 0);
        assert_eq!(timer.progress_ratio(t0), 0.0);
        assert_eq!(timer.urgency(t0), TimerUrgency::Normal);
        assert!(!timer.should_pulse(t0));
        assert_eq!(timer.actual_elapsed_seconds(t0), 0);
    }

    #[test]
    fn countdown_is_drift_free_and_expires_once() {
        let t0 = Instant::now();
        let mut timer = SessionTimer::new();
        timer.start_image(60, t0);

        // Simulate irregular frame intervals — remaining time follows deadline, not tick count.
        assert_eq!(timer.tick(t0 + millis(500)).remaining_secs, 60);
        assert_eq!(timer.tick(t0 + millis(1_001)).remaining_secs, 59);
        assert_eq!(timer.tick(t0 + secs(30)).remaining_secs, 30);

        // Overshoot deadline simulates sleep / stutter.
        let expired = timer.tick(t0 + secs(65));
        assert!(expired.expired);
        assert_eq!(expired.remaining_secs, 0);
        assert_eq!(expired.countdown_beep, None);
        assert_eq!(expired.milestone, None);

        // Repeated tick before caller transitions does not re-emit expiry.
        let after = timer.tick(t0 + secs(66));
        assert!(!after.expired);
        assert_eq!(after.remaining_secs, 0);
    }

    #[test]
    fn pause_and_resume_freeze_remaining_and_exclude_paused_time() {
        let t0 = Instant::now();
        let mut timer = SessionTimer::new();
        timer.start_image(30, t0);

        // Play for 10s.
        timer.pause(t0 + secs(10));
        assert_eq!(timer.phase(), SessionPhase::Paused);
        assert_eq!(timer.remaining_secs(t0 + secs(10)), 20);
        assert_eq!(timer.actual_elapsed_seconds(t0 + secs(10)), 10);

        // Wait 50s while paused — neither countdown nor active seconds move.
        let paused_tick = timer.tick(t0 + secs(60));
        assert!(!paused_tick.expired);
        assert_eq!(paused_tick.remaining_secs, 20);
        assert_eq!(timer.actual_elapsed_seconds(t0 + secs(60)), 10);
        assert!(!timer.should_pulse(t0 + secs(60)));

        // Calling pause again is a no-op.
        timer.pause(t0 + secs(70));
        assert_eq!(timer.actual_elapsed_seconds(t0 + secs(70)), 10);

        // Resume and play 12 more seconds.
        timer.toggle_pause(t0 + secs(70));
        assert_eq!(timer.phase(), SessionPhase::Playing);
        assert_eq!(timer.remaining_secs(t0 + secs(82)), 8);
        assert_eq!(timer.actual_elapsed_seconds(t0 + secs(82)), 22);

        // Calling resume while already playing is a no-op.
        timer.resume(t0 + secs(82));
        assert_eq!(timer.remaining_secs(t0 + secs(82)), 8);
        assert_eq!(timer.actual_elapsed_seconds(t0 + secs(82)), 22);
    }

    #[test]
    fn stage_break_excludes_break_time_and_respects_auto_continue() {
        let t0 = Instant::now();
        let mut timer = SessionTimer::new();
        timer.start_image(30, t0);

        // Play 15s, then enter auto-continue 10s break.
        timer.start_break(10, true, t0 + secs(15));
        assert_eq!(timer.phase(), SessionPhase::StageBreak);
        assert_eq!(timer.actual_elapsed_seconds(t0 + secs(20)), 15);
        let mid_break = timer.tick(t0 + secs(20));
        assert_eq!(mid_break.remaining_secs, 5);
        assert_eq!(mid_break.countdown_beep, None);
        assert_eq!(mid_break.milestone, None);
        assert!(!mid_break.expired);

        let end_break = timer.tick(t0 + secs(25));
        assert!(end_break.expired);
        assert_eq!(end_break.remaining_secs, 0);
        assert_eq!(timer.actual_elapsed_seconds(t0 + secs(25)), 15);

        // Manual break (auto_continue = false) never expires on tick.
        timer.start_break(10, false, t0 + secs(25));
        let manual = timer.tick(t0 + secs(100));
        assert!(!manual.expired);
        assert_eq!(manual.remaining_secs, 10);
        assert_eq!(timer.actual_elapsed_seconds(t0 + secs(100)), 15);

        // Starting the next stage resumes active tracking.
        timer.start_image(20, t0 + secs(100));
        assert_eq!(timer.phase(), SessionPhase::Playing);
        assert_eq!(timer.actual_elapsed_seconds(t0 + secs(105)), 20);
    }

    #[test]
    fn regression_bug5_start_image_from_paused_resumes_active_clock() {
        let t0 = Instant::now();
        let mut timer = SessionTimer::new();
        timer.start_image(60, t0);
        timer.pause(t0 + secs(12));
        assert_eq!(timer.phase(), SessionPhase::Paused);
        assert_eq!(timer.actual_elapsed_seconds(t0 + secs(30)), 12);

        // Simulate ArrowLeft calling start_image while Paused.
        timer.start_image(60, t0 + secs(30));
        assert_eq!(timer.phase(), SessionPhase::Playing);
        assert_eq!(timer.remaining_secs(t0 + secs(30)), 60);
        assert_eq!(timer.actual_elapsed_seconds(t0 + secs(40)), 22);
        assert_eq!(timer.remaining_secs(t0 + secs(40)), 50);
    }

    #[test]
    fn regression_bug6_mid_session_flush_and_finish_do_not_double_count() {
        let t0 = Instant::now();
        let mut timer = SessionTimer::new();
        timer.start_image(120, t0);

        // Mid-session flush with sub-second remainder preserved.
        let flush1 = timer.take_unflushed_active_seconds(t0 + millis(10_600));
        assert_eq!(flush1, 10);
        assert_eq!(timer.actual_elapsed_seconds(t0 + millis(10_600)), 10);

        // Flushing immediately again returns 0 while total stays 10.
        assert_eq!(timer.take_unflushed_active_seconds(t0 + millis(10_800)), 0);
        assert_eq!(timer.actual_elapsed_seconds(t0 + millis(10_800)), 10);

        // Crossing next integer second flushes only the 1 new second.
        let flush2 = timer.take_unflushed_active_seconds(t0 + millis(11_200));
        assert_eq!(flush2, 1);
        assert_eq!(timer.actual_elapsed_seconds(t0 + millis(11_200)), 11);

        // Finish at 35.0s flushes only the remaining 24s, while actual total is 35s.
        let flush_final = timer.finish(t0 + secs(35));
        assert_eq!(flush_final, 24);
        assert_eq!(flush1 + flush2 + flush_final, 35);
        assert_eq!(timer.phase(), SessionPhase::Finished);
        assert_eq!(timer.actual_elapsed_seconds(t0 + secs(35)), 35);

        // Calling finish / flush later returns 0 and keeps the frozen snapshot.
        assert_eq!(timer.finish(t0 + secs(90)), 0);
        assert_eq!(timer.take_unflushed_active_seconds(t0 + secs(90)), 0);
        assert_eq!(timer.actual_elapsed_seconds(t0 + secs(90)), 35);
        assert_eq!(timer.stop_to_setup(t0 + secs(90)), 0);
        assert_eq!(timer.phase(), SessionPhase::Setup);
    }

    #[test]
    fn stop_to_setup_returns_unflushed_delta_and_resets() {
        let t0 = Instant::now();
        let mut timer = SessionTimer::new();
        timer.start_image(60, t0);
        assert_eq!(timer.take_unflushed_active_seconds(t0 + secs(5)), 5);
        assert_eq!(timer.stop_to_setup(t0 + secs(17)), 12);
        assert_eq!(timer.phase(), SessionPhase::Setup);
        assert_eq!(timer.actual_elapsed_seconds(t0 + secs(17)), 0);
        assert_eq!(timer.remaining_secs(t0 + secs(17)), 0);
    }

    #[test]
    fn urgency_thresholds_and_pulse_flag() {
        let t0 = Instant::now();
        let mut timer = SessionTimer::new();

        // 100s image tests pure ratio thresholds.
        timer.start_image(100, t0);
        assert_eq!(timer.urgency(t0 + secs(49)), TimerUrgency::Normal);
        assert!(!timer.should_pulse(t0 + secs(49)));
        assert_eq!(timer.urgency(t0 + secs(50)), TimerUrgency::Warning);
        assert!(!timer.should_pulse(t0 + secs(50)));
        assert_eq!(timer.urgency(t0 + secs(74)), TimerUrgency::Warning);
        assert_eq!(timer.urgency(t0 + secs(75)), TimerUrgency::Urgent);
        assert!(!timer.should_pulse(t0 + secs(75)));
        assert_eq!(timer.urgency(t0 + secs(89)), TimerUrgency::Urgent);
        assert_eq!(timer.urgency(t0 + secs(90)), TimerUrgency::Critical);
        assert!(timer.should_pulse(t0 + secs(90)));

        // 30s image at 5s remaining: <=5s triggers Critical, ratio > 10% so no pulse yet.
        timer.start_image(30, t0);
        assert_eq!(timer.urgency(t0 + secs(24)), TimerUrgency::Urgent);
        assert_eq!(timer.urgency(t0 + secs(25)), TimerUrgency::Critical);
        assert!(!timer.should_pulse(t0 + secs(25)));
        assert_eq!(timer.urgency(t0 + secs(27)), TimerUrgency::Critical);
        assert!(timer.should_pulse(t0 + secs(27)));
    }

    #[test]
    fn milestones_and_countdown_beeps_fire_once_and_can_overlap() {
        let t0 = Instant::now();
        let mut timer = SessionTimer::new();
        timer.start_image(100, t0);

        assert_eq!(timer.tick(t0 + secs(49)).milestone, None);
        assert_eq!(timer.tick(t0 + secs(50)).milestone, Some(Milestone::Half));
        assert_eq!(timer.tick(t0 + secs(51)).milestone, None);
        assert_eq!(
            timer.tick(t0 + secs(75)).milestone,
            Some(Milestone::Quarter)
        );
        assert_eq!(timer.tick(t0 + secs(76)).milestone, None);
        assert_eq!(timer.tick(t0 + secs(90)).milestone, Some(Milestone::Tenth));
        assert_eq!(timer.tick(t0 + secs(91)).milestone, None);

        // Beeps fire once per integer second 4..=1.
        assert_eq!(timer.tick(t0 + secs(95)).countdown_beep, None);
        for (elapsed, expected_beep) in [(96, 4), (97, 3), (98, 2), (99, 1)] {
            let first = timer.tick(t0 + secs(elapsed));
            assert_eq!(first.countdown_beep, Some(expected_beep));
            let dup = timer.tick(t0 + secs(elapsed) + millis(200));
            assert_eq!(dup.countdown_beep, None);
        }

        // Short 4s image overlaps milestone + countdown beep in the same tick.
        timer.start_image(4, t0);
        let at_half = timer.tick(t0 + secs(2));
        assert_eq!(at_half.remaining_secs, 2);
        assert_eq!(at_half.milestone, Some(Milestone::Half));
        assert_eq!(at_half.countdown_beep, Some(2));
        let at_quarter = timer.tick(t0 + secs(3));
        assert_eq!(at_quarter.remaining_secs, 1);
        assert_eq!(at_quarter.milestone, Some(Milestone::Quarter));
        assert_eq!(at_quarter.countdown_beep, Some(1));

        // Large jump emits only the deepest crossed milestone without replaying earlier ones.
        timer.start_image(100, t0);
        assert_eq!(
            timer.tick(t0 + secs(80)).milestone,
            Some(Milestone::Quarter)
        );
        assert_eq!(timer.tick(t0 + secs(81)).milestone, None);
    }

    #[test]
    fn adjust_seconds_clamps_floor_and_rearms_beeps() {
        let t0 = Instant::now();
        let mut timer = SessionTimer::new();

        // No-op in Setup.
        timer.adjust_seconds(15, t0);
        assert_eq!(timer.remaining_secs(t0), 0);

        timer.start_image(20, t0);
        // Adding above total clamps progress ratio to 1.0.
        timer.adjust_seconds(15, t0);
        assert_eq!(timer.remaining_secs(t0), 35);
        assert_eq!(timer.progress_ratio(t0), 1.0);

        // Subtracting below 1s clamps at 1s.
        timer.start_image(10, t0);
        timer.adjust_seconds(-15, t0);
        assert_eq!(timer.remaining_secs(t0), 1);

        // Trigger beep 2, add +15s, confirm beeps 4..=1 re-arm.
        timer.start_image(10, t0);
        assert_eq!(timer.tick(t0 + secs(8)).countdown_beep, Some(2));
        timer.adjust_seconds(15, t0 + secs(8));
        assert_eq!(timer.remaining_secs(t0 + secs(8)), 17);
        assert_eq!(timer.tick(t0 + secs(21)).countdown_beep, Some(4));
        assert_eq!(timer.tick(t0 + secs(22)).countdown_beep, Some(3));
        assert_eq!(timer.tick(t0 + secs(23)).countdown_beep, Some(2));
        assert_eq!(timer.tick(t0 + secs(24)).countdown_beep, Some(1));

        // Works while paused too, and leaves timer paused.
        timer.start_image(10, t0);
        timer.pause(t0 + secs(2));
        timer.adjust_seconds(15, t0 + secs(2));
        assert_eq!(timer.phase(), SessionPhase::Paused);
        assert_eq!(timer.remaining_secs(t0 + secs(20)), 23);

        // No-op in StageBreak and Finished.
        timer.start_break(10, true, t0 + secs(20));
        timer.adjust_seconds(15, t0 + secs(20));
        assert_eq!(timer.remaining_secs(t0 + secs(20)), 10);
        timer.finish(t0 + secs(20));
        timer.adjust_seconds(15, t0 + secs(20));
        assert_eq!(timer.remaining_secs(t0 + secs(20)), 10);
    }

    #[test]
    fn infinite_mode_never_expires_never_beeps_and_ignores_adjust() {
        let t0 = Instant::now();
        let mut timer = SessionTimer::new();
        timer.start_image(INFINITE_DURATION_SECS, t0);

        assert!(timer.is_infinite());
        assert_eq!(
            timer.remaining_secs(t0 + secs(10_000)),
            INFINITE_DURATION_SECS
        );
        assert_eq!(timer.progress_ratio(t0 + secs(10_000)), 1.0);
        assert_eq!(timer.urgency(t0 + secs(10_000)), TimerUrgency::Normal);
        assert!(!timer.should_pulse(t0 + secs(10_000)));

        let tick = timer.tick(t0 + secs(999_999));
        assert!(!tick.expired);
        assert_eq!(tick.countdown_beep, None);
        assert_eq!(tick.milestone, None);
        assert_eq!(tick.remaining_secs, INFINITE_DURATION_SECS);

        timer.adjust_seconds(-15, t0 + secs(100));
        assert_eq!(timer.remaining_secs(t0 + secs(100)), INFINITE_DURATION_SECS);
        assert_eq!(timer.actual_elapsed_seconds(t0 + secs(100)), 100);
    }

    #[test]
    fn start_image_from_finished_resets_session_accounting() {
        let t0 = Instant::now();
        let mut timer = SessionTimer::new();
        timer.start_image(60, t0);
        assert_eq!(timer.finish(t0 + secs(20)), 20);
        assert_eq!(timer.actual_elapsed_seconds(t0 + secs(25)), 20);

        timer.start_image(60, t0 + secs(30));
        assert_eq!(timer.phase(), SessionPhase::Playing);
        assert_eq!(timer.actual_elapsed_seconds(t0 + secs(35)), 5);
        assert_eq!(timer.finish(t0 + secs(42)), 12);
    }

    #[test]
    fn format_mm_ss_handles_seconds_minutes_hours_and_infinite() {
        assert_eq!(format_mm_ss(0), "00:00");
        assert_eq!(format_mm_ss(7), "00:07");
        assert_eq!(format_mm_ss(59), "00:59");
        assert_eq!(format_mm_ss(60), "01:00");
        assert_eq!(format_mm_ss(125), "02:05");
        assert_eq!(format_mm_ss(3_599), "59:59");
        assert_eq!(format_mm_ss(3_600), "01:00:00");
        assert_eq!(format_mm_ss(3_661), "01:01:01");
        assert_eq!(format_mm_ss(INFINITE_DURATION_SECS), "∞");
        assert_eq!(format_mm_ss(INFINITE_DURATION_SECS + 100), "∞");
    }
}
