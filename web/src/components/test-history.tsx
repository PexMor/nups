import { tests } from "../state/store";
import { clock, num } from "../format";

export function TestHistory() {
  const rows = tests.value;
  return (
    <section class="card">
      <h2>Test history</h2>
      {rows.length === 0 ? (
        <p class="muted">No tests recorded yet.</p>
      ) : (
        <div class="table-wrap">
          <table>
            <thead>
              <tr>
                <th>When</th>
                <th>Type</th>
                <th class="n">Load</th>
                <th class="n">Start → min</th>
                <th class="n">Sag</th>
                <th>UPS verdict</th>
                <th class="n">Health</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => (
                <tr key={r.id} title={r.note ?? ""}>
                  <td>{clock(r.started_ms)}</td>
                  <td>{r.command.endsWith("deep") ? "deep" : r.command.endsWith("quick") ? "quick" : "test"}</td>
                  <td class="n">{num(r.avg_load)} %</td>
                  <td class="n">{num(r.baseline.voltage, 2)} → {num(r.min_voltage, 2)} V</td>
                  <td class="n">{num(r.sag_v, 2)} V</td>
                  <td>
                    <span class={`chip outcome-${r.outcome}`}>{r.outcome.replace("_", " ")}</span> {r.verdict ?? ""}
                  </td>
                  <td class="n">{r.health === null ? "–" : r.health}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}
