//! Data sources: a real NUT server or a built-in simulated UPS.
use crate::model::{Snapshot, now_ms};
use crate::nut::NutClient;
use anyhow::{Result, bail};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const QUICK: &str = "test.battery.start.quick";
pub const DEEP: &str = "test.battery.start.deep";
pub const GENERIC: &str = "test.battery.start";
pub const STOP: &str = "test.battery.stop";

pub enum Source {
    Nut { client: NutClient, creds: Option<(String, String)> },
    Mock(Mock),
}

impl Source {
    pub fn is_mock(&self) -> bool {
        matches!(self, Source::Mock(_))
    }
    pub fn ups_name(&self) -> String {
        match self {
            Source::Nut { client, .. } => client.ups().to_string(),
            Source::Mock(_) => "mock-ups".into(),
        }
    }
    pub fn can_write(&self) -> bool {
        match self {
            Source::Nut { creds, .. } => creds.is_some(),
            Source::Mock(_) => true,
        }
    }
    pub async fn snapshot(&self) -> Result<Snapshot> {
        match self {
            Source::Nut { client, .. } => Ok(Snapshot::from_vars(&client.vars().await?, now_ms())),
            Source::Mock(m) => Ok(m.snapshot()),
        }
    }
    pub async fn commands(&self) -> Result<Vec<String>> {
        match self {
            Source::Nut { client, .. } => client.commands().await,
            Source::Mock(_) => Ok([QUICK, DEEP, STOP].map(String::from).to_vec()),
        }
    }
    pub async fn instcmd(&self, cmd: &str) -> Result<()> {
        match self {
            Source::Nut { client, creds } => {
                let Some((u, p)) = creds else { bail!("NUT credentials not configured") };
                client.instcmd(cmd, u, p).await
            }
            Source::Mock(m) => m.instcmd(cmd),
        }
    }
}

enum Phase {
    Idle,
    Test { start: Instant, dur: Duration },
    Recover { start: Instant },
}

struct MockState {
    phase: Phase,
    result: &'static str,
}

pub struct Mock {
    t0: Instant,
    st: Mutex<MockState>,
}

const RECOVER: Duration = Duration::from_secs(30);

impl Mock {
    pub fn new() -> Self {
        Mock {
            t0: Instant::now(),
            st: Mutex::new(MockState { phase: Phase::Idle, result: "Done and passed" }),
        }
    }

    pub fn instcmd(&self, cmd: &str) -> Result<()> {
        let mut st = self.st.lock().unwrap();
        match cmd {
            QUICK | DEEP => {
                let dur = Duration::from_secs(if cmd == QUICK { 10 } else { 40 });
                st.phase = Phase::Test { start: Instant::now(), dur };
                st.result = "In progress";
                Ok(())
            }
            STOP => {
                if matches!(st.phase, Phase::Test { .. }) {
                    st.phase = Phase::Recover { start: Instant::now() };
                    st.result = "Aborted";
                }
                Ok(())
            }
            _ => bail!("CMD-NOT-SUPPORTED"),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let mut st = self.st.lock().unwrap();
        let t = self.t0.elapsed().as_secs_f64();
        let load = 9.0 + 1.5 * (t / 11.0).sin();
        let float_v = 27.2 + 0.03 * (t / 7.0).sin();
        // advance phase
        if let Phase::Test { start, dur } = st.phase {
            if start.elapsed() >= dur {
                st.phase = Phase::Recover { start: Instant::now() };
                st.result = "Done and passed";
            }
        }
        if let Phase::Recover { start } = st.phase {
            if start.elapsed() >= RECOVER {
                st.phase = Phase::Idle;
            }
        }
        let (status, v, charge, runtime) = match st.phase {
            Phase::Idle => ("OL", float_v, 100.0, 6800.0),
            Phase::Test { start, .. } => {
                let e = start.elapsed().as_secs_f64();
                let v = 27.2 - 1.4 * (1.0 - (-e / 1.5).exp()) - 0.03 * e;
                ("OB DISCHRG", v, 100.0 - 0.2 * e, 6500.0 - 20.0 * e)
            }
            Phase::Recover { start } => {
                let f = (start.elapsed().as_secs_f64() / RECOVER.as_secs_f64()).min(1.0);
                ("OL CHRG", 26.4 + (float_v - 26.4) * f, 97.0 + 3.0 * f, 6300.0 + 500.0 * f)
            }
        };
        let input = !status.starts_with("OB");
        let _ = input;
        let mut vars = std::collections::HashMap::new();
        let mut put = |k: &str, v: String| {
            vars.insert(k.to_string(), v);
        };
        put("ups.status", status.into());
        put("device.model", "Simulated UPS (mock)".into());
        put("device.mfr", "nups".into());
        put("ups.load", format!("{load:.0}"));
        put("ups.realpower.nominal", "960".into());
        put("input.voltage", format!("{:.1}", 235.0 + 0.8 * (t / 5.0).sin()));
        put("input.frequency", "50.0".into());
        put("output.voltage", "235.0".into());
        put("battery.charge", format!("{charge:.0}"));
        put("battery.runtime", format!("{runtime:.0}"));
        put("battery.voltage", format!("{v:.2}"));
        put("battery.voltage.nominal", "24".into());
        put("ups.test.result", st.result.into());
        Snapshot::from_vars(&vars, now_ms())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_test_goes_on_battery_then_back() {
        let m = Mock::new();
        assert!(m.snapshot().online());
        m.instcmd(QUICK).unwrap();
        let s = m.snapshot();
        assert!(s.has_flag("OB"));
        assert_eq!(s.test_result.as_deref(), Some("In progress"));
        m.instcmd(STOP).unwrap();
        let s = m.snapshot();
        assert!(s.online());
        assert_eq!(s.test_result.as_deref(), Some("Aborted"));
        assert!(m.instcmd("load.off").is_err());
    }
}
