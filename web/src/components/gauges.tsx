import type { ComponentChildren } from "preact";
import { live } from "../state/store";
import { hhmm, num } from "../format";

function Card(props: { title: string; children: ComponentChildren }) {
  return (
    <section class="card">
      <h2>{props.title}</h2>
      {props.children}
    </section>
  );
}

function Bar(props: { pct: number | null; tone?: "good" | "warn" | "bad" }) {
  const p = Math.max(0, Math.min(100, props.pct ?? 0));
  return (
    <div class="bar" aria-hidden="true">
      <div class={`bar-fill tone-${props.tone ?? "good"}`} style={{ width: `${p}%` }} />
    </div>
  );
}

function Row(props: { label: string; value: string; unit?: string }) {
  return (
    <div class="row">
      <span class="row-label">{props.label}</span>
      <span class="row-value">
        {props.value}
        {props.unit && <small> {props.unit}</small>}
      </span>
    </div>
  );
}

export function Gauges() {
  const s = live.value?.snapshot;
  if (!s) return <div class="card muted">Waiting for data…</div>;
  const charge = s.battery_charge;
  const chargeTone = charge === null ? "good" : charge < 20 ? "bad" : charge < 50 ? "warn" : "good";
  const loadTone = s.load === null ? "good" : s.load > 85 ? "bad" : s.load > 65 ? "warn" : "good";
  return (
    <div class="grid">
      <Card title="Input mains">
        <div class="big">{num(s.input_voltage, 0)}<small> V</small></div>
        {s.input_frequency != null && <Row label="Frequency" value={num(s.input_frequency, 1)} unit="Hz" />}
        {s.output_voltage != null && <Row label="Output" value={num(s.output_voltage, 0)} unit="V" />}
      </Card>
      <Card title="Load">
        <div class="big">{num(s.load)}<small> %</small></div>
        <Bar pct={s.load} tone={loadTone} />
        {s.realpower != null && <Row label="Power" value={num(s.realpower)} unit="W" />}
        {s.power != null && <Row label="Apparent" value={num(s.power)} unit="VA" />}
      </Card>
      <Card title="Battery">
        <div class="big">{num(charge)}<small> %</small></div>
        <Bar pct={charge} tone={chargeTone} />
        <Row label="Runtime" value={hhmm(s.battery_runtime)} unit="h:mm" />
        <Row label="DC voltage" value={num(s.battery_voltage, 1)} unit={s.battery_voltage_nominal != null ? `V / ${num(s.battery_voltage_nominal)} V nom.` : "V"} />
        {s.battery_temperature != null && <Row label="Temperature" value={num(s.battery_temperature, 1)} unit="°C" />}
      </Card>
    </div>
  );
}
