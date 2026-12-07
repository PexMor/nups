import { history, live } from "../state/store";
import { LineChart, type Series } from "./line-chart";

const WINDOW_MS = 10 * 60 * 1000;

function pick(key: "v" | "load" | "charge"): { t: number; y: number }[] {
  return history.value.flatMap((p) => (p[key] === null ? [] : [{ t: p.t, y: p[key] as number }]));
}

export function LiveCharts() {
  const volt: Series = { label: "Battery voltage (V)", color: "var(--c-volt)", points: pick("v") };
  const load: Series = { label: "Load (%)", color: "var(--c-load)", points: pick("load"), axis: "right" };
  const charge: Series = { label: "Charge (%)", color: "var(--c-charge)", points: pick("charge"), axis: "right" };
  const t = live.value?.test;
  const shade = t ? [{ from: t.started_ms, to: Date.now() }] : [];
  return (
    <LineChart
      title="Battery and load"
      series={[volt, load, charge]}
      leftUnit="V"
      rightUnit="%"
      windowMs={WINDOW_MS}
      shade={shade}
    />
  );
}
