export interface Series {
  label: string;
  color: string; // CSS variable reference, e.g. var(--c-volt)
  points: { t: number; y: number }[];
  axis?: "left" | "right";
}

export interface LineChartProps {
  title: string;
  series: Series[];
  leftUnit?: string;
  rightUnit?: string;
  /** fixed right-axis domain, defaults to 0..100 */
  rightDomain?: [number, number];
  /** time ranges to shade (e.g. test runs) */
  shade?: { from: number; to: number }[];
  windowMs?: number;
}

const W = 640;
const H = 180;
const PAD = { l: 44, r: 40, t: 8, b: 20 };

function domain(vals: number[], fallback: [number, number]): [number, number] {
  if (!vals.length) return fallback;
  let lo = Math.min(...vals);
  let hi = Math.max(...vals);
  if (hi - lo < 0.2) {
    lo -= 0.1;
    hi += 0.1;
  }
  const pad = (hi - lo) * 0.1;
  return [lo - pad, hi + pad];
}

export function LineChart(props: LineChartProps) {
  const all = props.series.flatMap((s) => s.points);
  if (all.length < 2) {
    return (
      <section class="card">
        <h2>{props.title}</h2>
        <p class="muted">Collecting data…</p>
      </section>
    );
  }
  const tMax = Math.max(...all.map((p) => p.t));
  const tFirst = Math.min(...all.map((p) => p.t));
  const tMin = props.windowMs ? Math.max(tFirst, tMax - props.windowMs) : tFirst;
  const left = domain(props.series.filter((s) => s.axis !== "right").flatMap((s) => s.points.map((p) => p.y)), [0, 1]);
  const right = props.rightDomain ?? [0, 100];
  const x = (t: number) => PAD.l + ((t - tMin) / Math.max(1, tMax - tMin)) * (W - PAD.l - PAD.r);
  const y = (v: number, a: "left" | "right") => {
    const [lo, hi] = a === "right" ? right : left;
    return PAD.t + (1 - (v - lo) / (hi - lo)) * (H - PAD.t - PAD.b);
  };
  const ticks = (lo: number, hi: number) => [0, 1, 2, 3].map((i) => lo + ((hi - lo) * i) / 3);
  const hasRight = props.series.some((s) => s.axis === "right");
  const span = tMax - tMin;
  const spanLabel = span >= 120000 ? `${Math.round(span / 60000)} min` : `${Math.round(span / 1000)} s`;

  return (
    <section class="card">
      <h2>
        {props.title} <small class="muted">last {spanLabel}</small>
      </h2>
      <svg viewBox={`0 0 ${W} ${H}`} class="chart" role="img" aria-label={props.title}>
        {props.shade?.map((r) => {
          const a = Math.max(x(r.from), PAD.l);
          const b = Math.min(x(r.to), W - PAD.r);
          return b > a ? <rect key={r.from} x={a} y={PAD.t} width={b - a} height={H - PAD.t - PAD.b} class="shade" /> : null;
        })}
        {ticks(left[0], left[1]).map((v) => (
          <g key={v}>
            <line x1={PAD.l} x2={W - PAD.r} y1={y(v, "left")} y2={y(v, "left")} class="grid-line" />
            <text x={PAD.l - 6} y={y(v, "left") + 4} text-anchor="end" class="tick">{v.toFixed(left[1] - left[0] < 1 ? 2 : 1)}</text>
          </g>
        ))}
        {hasRight &&
          ticks(right[0], right[1]).map((v) => (
            <text key={v} x={W - PAD.r + 6} y={y(v, "right") + 4} class="tick">{v.toFixed(0)}</text>
          ))}
        {props.leftUnit && <text x={PAD.l - 6} y={H - 4} text-anchor="end" class="tick">{props.leftUnit}</text>}
        {hasRight && props.rightUnit && <text x={W - PAD.r + 6} y={H - 4} class="tick">{props.rightUnit}</text>}
        {props.series.map((s) => {
          const pts = s.points.filter((p) => p.t >= tMin);
          if (pts.length < 2) return null;
          const d = pts.map((p, i) => `${i ? "L" : "M"}${x(p.t).toFixed(1)},${y(p.y, s.axis ?? "left").toFixed(1)}`).join("");
          return <path key={s.label} d={d} fill="none" stroke={s.color} stroke-width="2" stroke-linejoin="round" />;
        })}
      </svg>
      <div class="legend">
        {props.series.map((s) => (
          <span key={s.label}>
            <i style={{ background: s.color }} /> {s.label}
          </span>
        ))}
      </div>
    </section>
  );
}
