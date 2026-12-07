import { useEffect } from "preact/hooks";
import { Gauges } from "./components/gauges";
import { LiveCharts } from "./components/live-charts";
import { StatusBanner } from "./components/status-banner";
import { TestHistory } from "./components/test-history";
import { TestPanel } from "./components/test-panel";
import { startStore } from "./state/store";

export function App() {
  useEffect(() => startStore(), []);
  return (
    <main>
      <StatusBanner />
      <Gauges />
      <LiveCharts />
      <TestPanel />
      <TestHistory />
    </main>
  );
}
