//! Self-test state machine and evaluation.
use crate::model::{Snapshot, now_ms};
use crate::source::{DEEP, QUICK};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

const GRACE: Duration = Duration::from_secs(20);
const RECOVERY_MAX: Duration = Duration::from_secs(120);
const MAX_SAMPLES: usize = 1500;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sample {
    pub t: i64,
    pub v: Option<f64>,
    pub load: Option<f64>,
    pub charge: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Baseline {
    pub status: String,
    pub charge: Option<f64>,
    pub voltage: Option<f64>,
    pub load: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    pub id: String,
    pub command: String,
    pub started_ms: i64,
    pub finished_ms: i64,
    /// passed | failed | aborted | timed_out | unknown
    pub outcome: String,
    pub verdict: Option<String>,
    pub baseline: Baseline,
    pub min_voltage: Option<f64>,
    pub avg_load: Option<f64>,
    pub sag_v: Option<f64>,
    /// sag as % of resting voltage, extrapolated to full load
    pub sag_pct_full_load: Option<f64>,
    pub duration_s: f64,
    pub recovery_s: Option<f64>,
    pub recovered: bool,
    pub health: Option<u8>,
    pub note: Option<String>,
    pub samples: Vec<Sample>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TestView {
    pub id: String,
    pub command: String,
    pub phase: &'static str,
    pub started_ms: i64,
    pub elapsed_s: f64,
    pub baseline: Baseline,
    pub min_voltage: Option<f64>,
    pub samples: Vec<Sample>,
}

#[derive(PartialEq, Clone, Copy)]
enum Phase {
    Starting,
    Running,
    Recovering,
}

struct Run {
    id: String,
    cmd: String,
    started_ms: i64,
    started: Instant,
    baseline: Baseline,
    phase: Phase,
    active_seen: bool,
    abort_at: Option<Instant>,
    min_v: Option<f64>,
    load_sum: f64,
    load_n: u32,
    samples: Vec<Sample>,
    verdict: Option<String>,
    outcome: Option<&'static str>,
    note: Option<String>,
    test_end: Option<Instant>,
    test_end_ms: i64,
}

pub struct Runner {
    run: Option<Run>,
    pub min_charge: f64,
}

pub fn timeout_for(cmd: &str) -> Duration {
    if cmd == DEEP { Duration::from_secs(900) } else { Duration::from_secs(60) }
}

pub fn outcome_from_verdict(v: &str) -> &'static str {
    let l = v.to_lowercase();
    if l.contains("pass") {
        "passed"
    } else if l.contains("fail") || l.contains("bad") || l.contains("replace") {
        "failed"
    } else if l.contains("abort") || l.contains("cancel") {
        "aborted"
    } else {
        "unknown"
    }
}

/// Heuristic 0..100 score; the firmware verdict always stays visible next to it.
pub fn health_score(outcome: &str, sag_pct_full: Option<f64>, recovered: bool) -> Option<u8> {
    let mut s: f64 = match outcome {
        "passed" => 100.0,
        "unknown" => 70.0,
        "timed_out" => 30.0,
        "failed" => 15.0,
        _ => return None,
    };
    if let Some(p) = sag_pct_full {
        s -= ((p - 10.0).max(0.0) * 1.5).min(40.0);
    }
    if !recovered {
        s -= 10.0;
    }
    if outcome == "failed" {
        s = s.min(20.0);
    }
    Some(s.clamp(0.0, 100.0).round() as u8)
}

impl Runner {
    pub fn new(min_charge: f64) -> Self {
        Runner { run: None, min_charge }
    }

    #[cfg(test)]
    pub fn active(&self) -> bool {
        self.run.is_some()
    }

    /// Check preconditions and reserve the single test slot.
    pub fn reserve(&mut self, cmd: &str, snap: Option<&Snapshot>, stale: bool) -> Result<(), String> {
        if self.run.is_some() {
            return Err("a test is already running".into());
        }
        let Some(s) = snap else { return Err("no UPS data yet".into()) };
        if stale {
            return Err("UPS data is stale; NUT is not responding".into());
        }
        if !s.online() || s.has_flag("OB") {
            return Err(format!("UPS must be online (status is '{}')", s.status));
        }
        let need = if cmd == DEEP { self.min_charge.max(95.0) } else { self.min_charge };
        match s.battery_charge {
            Some(c) if c >= need => {}
            Some(c) => return Err(format!("battery charge {c:.0}% is below the required {need:.0}%")),
            None => return Err("battery charge unknown".into()),
        }
        self.run = Some(Run {
            id: uuid::Uuid::new_v4().to_string(),
            cmd: cmd.to_string(),
            started_ms: now_ms(),
            started: Instant::now(),
            baseline: Baseline {
                status: s.status.clone(),
                charge: s.battery_charge,
                voltage: s.battery_voltage,
                load: s.load,
            },
            phase: Phase::Starting,
            active_seen: false,
            abort_at: None,
            min_v: s.battery_voltage,
            load_sum: 0.0,
            load_n: 0,
            samples: vec![],
            verdict: None,
            outcome: None,
            note: None,
            test_end: None,
            test_end_ms: 0,
        });
        Ok(())
    }

    /// The command was accepted by upsd.
    pub fn confirm(&mut self) {
        if let Some(r) = self.run.as_mut() {
            r.phase = Phase::Running;
            r.started = Instant::now();
            r.started_ms = now_ms();
        }
    }

    /// The command failed; release the slot.
    pub fn cancel(&mut self) {
        if matches!(&self.run, Some(r) if r.phase == Phase::Starting) {
            self.run = None;
        }
    }

    pub fn mark_abort(&mut self) {
        if let Some(r) = self.run.as_mut() {
            if r.phase == Phase::Running && r.abort_at.is_none() {
                r.abort_at = Some(Instant::now());
            }
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(&self.run, Some(r) if r.phase == Phase::Running)
    }

    pub fn view(&self) -> Option<TestView> {
        let r = self.run.as_ref()?;
        Some(TestView {
            id: r.id.clone(),
            command: r.cmd.clone(),
            phase: match r.phase {
                Phase::Starting => "starting",
                Phase::Running => "running",
                Phase::Recovering => "recovering",
            },
            started_ms: r.started_ms,
            elapsed_s: r.started.elapsed().as_secs_f64(),
            baseline: r.baseline.clone(),
            min_voltage: r.min_v,
            samples: r.samples.clone(),
        })
    }

    /// Feed a fresh snapshot. Returns a finished report when the run ends.
    pub fn on_sample(&mut self, s: &Snapshot, now: Instant) -> Option<Report> {
        let r = self.run.as_mut()?;
        if r.phase == Phase::Starting {
            return None;
        }
        if r.samples.len() < MAX_SAMPLES {
            r.samples.push(Sample {
                t: s.ts,
                v: s.battery_voltage,
                load: s.load,
                charge: s.battery_charge,
            });
        }
        let elapsed = now.duration_since(r.started);
        if r.phase == Phase::Running {
            if let Some(v) = s.battery_voltage {
                r.min_v = Some(r.min_v.map_or(v, |m| m.min(v)));
            }
            if let Some(l) = s.load {
                r.load_sum += l;
                r.load_n += 1;
            }
            let active = s.has_flag("OB")
                || s.has_flag("CAL")
                || s.test_result.as_deref().is_some_and(|t| t.to_lowercase().contains("progress"));
            r.active_seen |= active;

            let mut end: Option<(&'static str, Option<String>)> = None;
            if let Some(a) = r.abort_at {
                if !active || now.duration_since(a) > Duration::from_secs(8) {
                    end = Some(("aborted", Some("aborted by user".into())));
                }
            } else if r.active_seen && !active && s.online() {
                let v = s.test_result.clone().unwrap_or_default();
                end = Some((outcome_from_verdict(&v), None));
            } else if !r.active_seen && elapsed > GRACE && s.online() {
                let v = s.test_result.clone().unwrap_or_default();
                end = Some((
                    outcome_from_verdict(&v),
                    Some("no discharge observed; result taken from UPS firmware".into()),
                ));
            }
            if let Some((o, note)) = end {
                r.verdict = s.test_result.clone();
                r.outcome = Some(o);
                r.note = note;
                r.test_end = Some(now);
                r.test_end_ms = s.ts;
                r.phase = Phase::Recovering;
            }
        }
        if r.phase == Phase::Recovering {
            let te = r.test_end.unwrap_or(now);
            let target = r.baseline.charge.map(|c| c - 0.5);
            let recovered = match (s.battery_charge, target) {
                (Some(c), Some(t)) => c >= t,
                _ => true,
            };
            if recovered || now.duration_since(te) > RECOVERY_MAX {
                return self.finish(recovered, now.duration_since(te));
            }
        }
        self.check_timeout(now)
    }

    /// Enforce the safety timeout even when no data arrives.
    pub fn check_timeout(&mut self, now: Instant) -> Option<Report> {
        let r = self.run.as_mut()?;
        if r.phase == Phase::Running && now.duration_since(r.started) > timeout_for(&r.cmd) {
            r.outcome = Some("timed_out");
            r.note = Some("test did not finish within the safety timeout".into());
            r.test_end = Some(now);
            r.test_end_ms = now_ms();
            return self.finish(false, Duration::ZERO);
        }
        None
    }

    fn finish(&mut self, recovered: bool, rec: Duration) -> Option<Report> {
        let r = self.run.take()?;
        let outcome = r.outcome.unwrap_or("unknown");
        let avg_load = (r.load_n > 0).then(|| r.load_sum / r.load_n as f64);
        let sag_v = r.baseline.voltage.zip(r.min_v).map(|(a, b)| (a - b).max(0.0));
        let sag_pct = sag_v.zip(r.baseline.voltage).map(|(s, v)| {
            let frac = (avg_load.or(r.baseline.load).unwrap_or(10.0) / 100.0).max(0.2);
            100.0 * s / v / frac
        });
        let test_end_ms = if r.test_end_ms > 0 { r.test_end_ms } else { now_ms() };
        Some(Report {
            id: r.id,
            command: r.cmd,
            started_ms: r.started_ms,
            finished_ms: now_ms(),
            outcome: outcome.to_string(),
            verdict: r.verdict,
            baseline: r.baseline,
            min_voltage: r.min_v,
            avg_load,
            sag_v,
            sag_pct_full_load: sag_pct,
            duration_s: (test_end_ms - r.started_ms).max(0) as f64 / 1000.0,
            recovery_s: (outcome != "timed_out").then(|| rec.as_secs_f64()),
            recovered,
            health: health_score(outcome, sag_pct, recovered),
            note: r.note,
            samples: r.samples,
        })
    }
}

pub fn is_start_command(c: &str) -> bool {
    c == QUICK || c == DEEP || c == crate::source::GENERIC
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(status: &str, v: f64, charge: f64, result: &str) -> Snapshot {
        Snapshot {
            ts: now_ms(),
            status: status.into(),
            flags: status.split_whitespace().map(String::from).collect(),
            battery_voltage: Some(v),
            battery_charge: Some(charge),
            load: Some(20.0),
            test_result: Some(result.into()),
            ..Default::default()
        }
    }

    #[test]
    fn preconditions() {
        let mut r = Runner::new(80.0);
        assert!(r.reserve(QUICK, Some(&snap("OB", 25.0, 100.0, "x")), false).is_err());
        assert!(r.reserve(QUICK, Some(&snap("OL", 27.0, 50.0, "x")), false).is_err());
        assert!(r.reserve(QUICK, Some(&snap("OL", 27.0, 100.0, "x")), true).is_err());
        assert!(r.reserve(DEEP, Some(&snap("OL", 27.0, 90.0, "x")), false).is_err());
        assert!(r.reserve(QUICK, Some(&snap("OL", 27.0, 100.0, "x")), false).is_ok());
        assert!(r.reserve(QUICK, Some(&snap("OL", 27.0, 100.0, "x")), false).is_err());
        r.cancel();
        assert!(!r.active());
    }

    #[test]
    fn full_run_passes_and_recovers() {
        let mut r = Runner::new(80.0);
        r.reserve(QUICK, Some(&snap("OL", 27.2, 100.0, "Done and passed")), false).unwrap();
        r.confirm();
        let t = Instant::now();
        assert!(r.on_sample(&snap("OB DISCHRG", 26.0, 99.0, "In progress"), t).is_none());
        assert!(r.on_sample(&snap("OB DISCHRG", 25.6, 98.0, "In progress"), t).is_none());
        assert!(r.on_sample(&snap("OL CHRG", 26.5, 98.0, "Done and passed"), t).is_none());
        let rep = r.on_sample(&snap("OL", 27.2, 100.0, "Done and passed"), t).unwrap();
        assert_eq!(rep.outcome, "passed");
        assert!(rep.recovered);
        assert!((rep.sag_v.unwrap() - 1.6).abs() < 1e-9);
        assert!(rep.health.unwrap() < 100 && rep.health.unwrap() > 40);
        assert!(!r.active());
    }

    #[test]
    fn times_out() {
        let mut r = Runner::new(80.0);
        r.reserve(QUICK, Some(&snap("OL", 27.2, 100.0, "x")), false).unwrap();
        r.confirm();
        let rep = r.check_timeout(Instant::now() + Duration::from_secs(61)).unwrap();
        assert_eq!(rep.outcome, "timed_out");
    }

    #[test]
    fn abort_is_reported() {
        let mut r = Runner::new(80.0);
        r.reserve(QUICK, Some(&snap("OL", 27.2, 100.0, "x")), false).unwrap();
        r.confirm();
        r.mark_abort();
        let rep = r.on_sample(&snap("OL", 27.2, 100.0, "Aborted"), Instant::now()).unwrap();
        assert_eq!(rep.outcome, "aborted");
        assert_eq!(rep.health, None);
    }

    #[test]
    fn score_rules() {
        assert_eq!(health_score("passed", Some(5.0), true), Some(100));
        assert_eq!(health_score("failed", None, true), Some(15));
        assert_eq!(health_score("passed", Some(100.0), false), Some(50));
        assert_eq!(health_score("aborted", None, true), None);
        assert_eq!(outcome_from_verdict("Bad battery pack"), "failed");
    }
}
