import { computed, signal } from "@preact/signals";
import type { Live, Point, Report, Snapshot, UpsInfo } from "../types/api";

// All URLs are relative so the app works under any path prefix.
export const live = signal<Live | null>(null);
export const connected = signal(false);
export const info = signal<UpsInfo | null>(null);
export const history = signal<Point[]>([]);
export const tests = signal<Report[]>([]);
export const actionError = signal<string | null>(null);

const TOKEN_KEY = "nups-token";
function readToken(): string {
  try {
    return sessionStorage.getItem(TOKEN_KEY) ?? "";
  } catch {
    return "";
  }
}
export const token = signal<string>(readToken());
export function setToken(t: string): void {
  token.value = t;
  try {
    sessionStorage.setItem(TOKEN_KEY, t);
  } catch {
    /* storage unavailable: keep in memory only */
  }
}

export type Banner = "online" | "on-battery" | "testing" | "low-battery" | "stale" | "offline";

export const banner = computed<Banner>(() => {
  const l = live.value;
  if (!connected.value || !l) return "offline";
  if (l.stale || !l.snapshot) return "stale";
  if (l.test) return "testing";
  const f = l.snapshot.flags;
  if (f.includes("LB")) return "low-battery";
  if (f.includes("OB")) return "on-battery";
  return "online";
});

function toPoint(s: Snapshot): Point {
  return {
    t: s.ts,
    v: s.battery_voltage,
    load: s.load,
    charge: s.battery_charge,
    runtime: s.battery_runtime,
    input_v: s.input_voltage,
  };
}

async function getJson<T>(url: string): Promise<T> {
  const r = await fetch(url, { cache: "no-store" });
  if (!r.ok) throw new Error(`${url}: HTTP ${r.status}`);
  return (await r.json()) as T;
}

export async function refreshTests(): Promise<void> {
  try {
    tests.value = await getJson<Report[]>("api/tests?limit=50");
  } catch {
    /* keep old list */
  }
}

export async function refreshInfo(): Promise<void> {
  try {
    info.value = await getJson<UpsInfo>("api/ups");
  } catch {
    /* retried on next reconnect */
  }
}

export async function postTest(path: string, body?: unknown): Promise<boolean> {
  actionError.value = null;
  try {
    const r = await fetch(path, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        authorization: `Bearer ${token.value}`,
      },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    if (!r.ok) {
      const j = (await r.json().catch(() => ({}))) as { error?: string };
      actionError.value = j.error ?? `HTTP ${r.status}`;
      return false;
    }
    return true;
  } catch (e) {
    actionError.value = String(e);
    return false;
  }
}

let started = false;
export function startStore(): void {
  if (started) return;
  started = true;
  void refreshInfo();
  void refreshTests();
  getJson<Point[]>("api/history")
    .then((h) => {
      history.value = h;
    })
    .catch(() => undefined);

  let lastSeen = 0;
  let hadTest = false;
  const es = new EventSource("api/stream");
  es.onopen = () => {
    connected.value = true;
    void refreshInfo();
  };
  es.onerror = () => {
    connected.value = false; // EventSource reconnects by itself
  };
  es.onmessage = (ev: MessageEvent<string>) => {
    const l = JSON.parse(ev.data) as Live;
    lastSeen = Date.now();
    connected.value = true;
    live.value = l;
    const s = l.snapshot;
    if (s && !l.stale) {
      const h = history.value;
      const last = h[h.length - 1];
      if (!last || s.ts - last.t >= 900) {
        const next = h.length >= 3600 ? h.slice(1) : h.slice();
        next.push(toPoint(s));
        history.value = next;
      }
    }
    if (hadTest && !l.test) void refreshTests();
    hadTest = l.test !== null;
  };
  // a half-open connection never fires onerror: treat silence as offline
  setInterval(() => {
    if (lastSeen && Date.now() - lastSeen > 8000) connected.value = false;
  }, 2000);
}
