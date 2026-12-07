use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Typed view of the NUT variables we care about. Missing variables stay `None`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Snapshot {
    pub ts: i64,
    pub status: String,
    pub flags: Vec<String>,
    pub model: Option<String>,
    pub manufacturer: Option<String>,
    pub load: Option<f64>,
    pub realpower: Option<f64>,
    pub power: Option<f64>,
    pub input_voltage: Option<f64>,
    pub input_frequency: Option<f64>,
    pub output_voltage: Option<f64>,
    pub output_frequency: Option<f64>,
    pub battery_charge: Option<f64>,
    pub battery_runtime: Option<f64>,
    pub battery_voltage: Option<f64>,
    pub battery_voltage_nominal: Option<f64>,
    pub battery_temperature: Option<f64>,
    pub test_result: Option<String>,
}

impl Snapshot {
    pub fn from_vars(vars: &HashMap<String, String>, ts: i64) -> Self {
        let num = |k: &str| vars.get(k).and_then(|v| v.trim().parse::<f64>().ok());
        let text = |k: &str| {
            vars.get(k)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let status = text("ups.status").unwrap_or_default();
        let flags = status.split_whitespace().map(str::to_string).collect();
        let load = num("ups.load");
        let nominal_power = num("ups.realpower.nominal");
        Snapshot {
            ts,
            flags,
            status,
            model: text("device.model").or_else(|| text("ups.model")),
            manufacturer: text("device.mfr").or_else(|| text("ups.mfr")),
            load,
            realpower: num("ups.realpower")
                .or_else(|| load.zip(nominal_power).map(|(l, p)| l / 100.0 * p)),
            power: num("ups.power"),
            input_voltage: num("input.voltage"),
            input_frequency: num("input.frequency"),
            output_voltage: num("output.voltage"),
            output_frequency: num("output.frequency"),
            battery_charge: num("battery.charge"),
            battery_runtime: num("battery.runtime"),
            battery_voltage: num("battery.voltage"),
            battery_voltage_nominal: num("battery.voltage.nominal"),
            battery_temperature: num("battery.temperature"),
            test_result: text("ups.test.result"),
        }
    }

    pub fn has_flag(&self, f: &str) -> bool {
        self.flags.iter().any(|x| x == f)
    }
    pub fn online(&self) -> bool {
        self.has_flag("OL")
    }
}

/// One point of the retained time series.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Point {
    pub t: i64,
    pub v: Option<f64>,
    pub load: Option<f64>,
    pub charge: Option<f64>,
    pub runtime: Option<f64>,
    pub input_v: Option<f64>,
}

impl From<&Snapshot> for Point {
    fn from(s: &Snapshot) -> Self {
        Point {
            t: s.ts,
            v: s.battery_voltage,
            load: s.load,
            charge: s.battery_charge,
            runtime: s.battery_runtime,
            input_v: s.input_voltage,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_flags_and_optional_fields() {
        let mut v = HashMap::new();
        v.insert("ups.status".into(), "OB DISCHRG".into());
        v.insert("battery.charge".into(), "93".into());
        v.insert("ups.load".into(), "9".into());
        v.insert("ups.realpower.nominal".into(), "960".into());
        let s = Snapshot::from_vars(&v, 1);
        assert_eq!(s.flags, vec!["OB", "DISCHRG"]);
        assert_eq!(s.battery_charge, Some(93.0));
        assert_eq!(s.battery_temperature, None);
        assert!((s.realpower.unwrap() - 86.4).abs() < 1e-9);
        assert!(!s.online());
    }
}
