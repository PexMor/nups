export interface Snapshot {
  ts: number;
  status: string;
  flags: string[];
  model: string | null;
  manufacturer: string | null;
  load: number | null;
  realpower: number | null;
  power: number | null;
  input_voltage: number | null;
  input_frequency: number | null;
  output_voltage: number | null;
  output_frequency: number | null;
  battery_charge: number | null;
  battery_runtime: number | null;
  battery_voltage: number | null;
  battery_voltage_nominal: number | null;
  battery_temperature: number | null;
  test_result: string | null;
}

export interface Sample {
  t: number;
  v: number | null;
  load: number | null;
  charge: number | null;
}

export interface Baseline {
  status: string;
  charge: number | null;
  voltage: number | null;
  load: number | null;
}

export interface TestView {
  id: string;
  command: string;
  phase: "starting" | "running" | "recovering";
  started_ms: number;
  elapsed_s: number;
  baseline: Baseline;
  min_voltage: number | null;
  samples: Sample[];
}

export interface Live {
  snapshot: Snapshot | null;
  stale: boolean;
  error: string | null;
  mock: boolean;
  test: TestView | null;
  updated_ms: number;
}

export interface Point {
  t: number;
  v: number | null;
  load: number | null;
  charge: number | null;
  runtime: number | null;
  input_v: number | null;
}

export interface Capabilities {
  quick: boolean;
  deep: boolean;
  generic: boolean;
  stop: boolean;
  writable: boolean;
  min_charge: number;
  deep_min_charge: number;
}

export interface UpsInfo {
  ups: string;
  mock: boolean;
  nut_addr: string;
  capabilities: Capabilities;
  commands: string[];
}

export interface Report {
  id: string;
  command: string;
  started_ms: number;
  finished_ms: number;
  outcome: "passed" | "failed" | "aborted" | "timed_out" | "unknown";
  verdict: string | null;
  baseline: Baseline;
  min_voltage: number | null;
  avg_load: number | null;
  sag_v: number | null;
  sag_pct_full_load: number | null;
  duration_s: number;
  recovery_s: number | null;
  recovered: boolean;
  health: number | null;
  note: string | null;
  samples: Sample[];
}
