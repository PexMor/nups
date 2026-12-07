import { actionError, info, live, postTest, refreshTests, setToken, token } from "../state/store";
import { LineChart } from "./line-chart";
import { num } from "../format";

const QUICK = "test.battery.start.quick";
const DEEP = "test.battery.start.deep";

function disabledReason(cmd: "quick" | "deep"): string | null {
  const i = info.value;
  const l = live.value;
  if (!i) return "loading…";
  if (!i.capabilities.writable) return "test control is disabled on the server";
  if (!token.value) return "enter the access token first";
  if (!l?.snapshot || l.stale) return "no live data from the UPS";
  if (l.test) return "a test is already running";
  if (!l.snapshot.flags.includes("OL") || l.snapshot.flags.includes("OB")) return "UPS is not online";
  const need = cmd === "deep" ? i.capabilities.deep_min_charge : i.capabilities.min_charge;
  const c = l.snapshot.battery_charge;
  if (c === null || c < need) return `battery must be at least ${need}% (now ${num(c)}%)`;
  return null;
}

export function TestPanel() {
  const i = info.value;
  const l = live.value;
  const test = l?.test ?? null;
  const caps = i?.capabilities;

  async function start(command: string, label: string) {
    if (command === DEEP && !confirm("A deep test drains the battery down toward its low-battery threshold. Continue?")) return;
    if (await postTest("api/test", { command })) void refreshTests();
    else if (!actionError.value) actionError.value = `could not start ${label}`;
  }

  const quickWhy = disabledReason("quick");
  const deepWhy = disabledReason("deep");
  const running = test?.phase === "running";

  return (
    <section class="card">
      <h2>Battery self-test</h2>
      {caps && !caps.writable && (
        <p class="muted">Read-only: the server has no access token or NUT credentials configured.</p>
      )}
      {caps?.writable && (
        <form class="token-form" onSubmit={(e) => e.preventDefault()}>
        <label class="token">
          Access token
          <input
            type="password"
            autocomplete="off"
            value={token.value}
            onInput={(e) => setToken((e.currentTarget as HTMLInputElement).value)}
            placeholder="required to run tests"
          />
        </label>
        </form>
      )}
      <div class="actions">
        {caps?.quick && (
          <button disabled={quickWhy !== null} title={quickWhy ?? ""} onClick={() => void start(QUICK, "quick test")}>
            Quick test
          </button>
        )}
        {caps?.deep && (
          <button disabled={deepWhy !== null} title={deepWhy ?? ""} onClick={() => void start(DEEP, "deep test")}>
            Deep test
          </button>
        )}
        {caps?.stop && (
          <button class="secondary" disabled={!running || !caps.writable || !token.value} onClick={() => void postTest("api/test/abort")}>
            Abort
          </button>
        )}
      </div>
      {caps?.quick && quickWhy && <p class="hint">Quick test unavailable: {quickWhy}.</p>}
      {actionError.value && <p class="error">{actionError.value}</p>}

      {test && (
        <div class="progress">
          <p>
            <strong>{test.command.endsWith("deep") ? "Deep" : "Quick"} test {test.phase}</strong> · {num(test.elapsed_s)} s ·
            start {num(test.baseline.voltage, 2)} V → min {num(test.min_voltage, 2)} V
          </p>
          <LineChart
            title="Battery voltage under test"
            leftUnit="V"
            series={[
              {
                label: "Battery voltage (V)",
                color: "var(--c-volt)",
                points: test.samples.flatMap((s) => (s.v === null ? [] : [{ t: s.t, y: s.v }])),
              },
            ]}
          />
        </div>
      )}
    </section>
  );
}
