export function num(v: number | null | undefined, digits = 0): string {
  return v === null || v === undefined ? "–" : v.toFixed(digits);
}

export function hhmm(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined) return "–";
  const m = Math.floor(seconds / 60);
  return `${Math.floor(m / 60)}:${String(m % 60).padStart(2, "0")}`;
}

export function clock(ms: number): string {
  return new Date(ms).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}
