import { banner, info, live, type Banner } from "../state/store";
import { hhmm } from "../format";

const LABEL: Record<Banner, string> = {
  online: "ONLINE",
  "on-battery": "ON BATTERY",
  testing: "TESTING",
  "low-battery": "LOW BATTERY",
  stale: "NO DATA FROM NUT",
  offline: "DISCONNECTED",
};

export function StatusBanner() {
  const b = banner.value;
  const l = live.value;
  const s = l?.snapshot;
  return (
    <div class={`banner banner-${b}`} role="status">
      <div class="banner-main">
        <span class="banner-label">{LABEL[b]}</span>
        <span class="banner-flags">
          {s?.flags.map((f) => (
            <span class="flag" key={f}>{f}</span>
          ))}
        </span>
      </div>
      <div class="banner-meta">
        <span>{s?.model ?? "UPS"}{info.value ? ` · ${info.value.ups}` : ""}</span>
        {s?.battery_runtime != null && <span>runtime {hhmm(s.battery_runtime)}</span>}
        {l?.mock && <span class="chip chip-warn">simulated data</span>}
        {l?.stale && l.error && <span class="banner-error">{l.error}</span>}
      </div>
    </div>
  );
}
