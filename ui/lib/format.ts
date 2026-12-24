const UNITS = ["B", "KB", "MB", "GB", "TB"];

/** Decimal units. One decimal below 100, whole numbers from 100, no ".0". */
export function fmtBytes(n: number): string {
  if (!Number.isFinite(n) || n < 0) n = 0;
  let unit = 0;
  let value = n;
  while (unit < UNITS.length - 1 && value >= 1000) {
    value /= 1000;
    unit++;
  }
  let shown = value < 100 ? Math.round(value * 10) / 10 : Math.round(value);
  // The unit is picked after rounding: 999.6 KB is "1 MB".
  if (shown >= 1000 && unit < UNITS.length - 1) {
    unit++;
    shown = Math.round(shown / 100) / 10;
  }
  return `${shown} ${UNITS[unit]}`;
}

export function fmtCount(n: number): string {
  return n.toLocaleString("en-US");
}

export function plural(n: number, one: string, many: string): string {
  return `${fmtCount(n)} ${n === 1 ? one : many}`;
}

const MONTH_DAY = new Intl.DateTimeFormat("en-US", { month: "short", day: "numeric" });
const MONTH_DAY_YEAR = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  year: "numeric",
});

function startOfDay(ms: number): number {
  const d = new Date(ms);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
}

export function relativeTime(thenMs: number, nowMs: number): string {
  const diff = nowMs - thenMs;
  if (diff < 60_000) return "Just now";
  if (diff < 3_600_000) return `${Math.floor(diff / 60_000)} min ago`;
  const days = Math.round((startOfDay(nowMs) - startOfDay(thenMs)) / 86_400_000);
  if (days <= 0) return "Today";
  if (days === 1) return "Yesterday";
  if (days < 7) return `${days} days ago`;
  if (days < 14) return "Last week";
  const then = new Date(thenMs);
  return new Date(nowMs).getFullYear() === then.getFullYear()
    ? MONTH_DAY.format(then)
    : MONTH_DAY_YEAR.format(then);
}

const LONG_DAY = new Intl.DateTimeFormat("en-US", { dateStyle: "long", timeZone: "UTC" });

/** `December 24, 2026`, from `2026-12-24`. */
export const fmtDay = (day: string): string => LONG_DAY.format(new Date(`${day}T00:00:00Z`));

/** `45 s`, `1 min 25 s`, `2 h 5 min`. */
export function fmtSpan(seconds: number): string {
  // Round first, then branch, so 59.6 s is "1 min".
  const s = seconds > 0 ? Math.round(seconds) : 0;
  if (s < 60) return `${s} s`;
  const two = (big: number, unit: string, small: number, smallUnit: string) =>
    small === 0 ? `${big} ${unit}` : `${big} ${unit} ${small} ${smallUnit}`;
  if (s < 3600) return two(Math.floor(s / 60), "min", s % 60, "s");
  const min = Math.round(s / 60);
  return two(Math.floor(min / 60), "h", min % 60, "min");
}

/** A guess, so the longer it is the rounder. Null while there is none. */
export function fmtTimeLeft(seconds: number): string | null {
  if (!Number.isFinite(seconds)) return null;
  const step = seconds < 59.5 ? 1 : seconds < 597.5 ? 5 : 60;
  return fmtSpan(Math.round(seconds / step) * step);
}

/** Shortens a path in the middle, keeping the start and the last segment. */
export function middleTruncate(path: string, max: number): string {
  if (path.length <= max) return path;
  const parts = path.split("\\");
  const tail = parts[parts.length - 1];
  const head: string[] = [];
  for (const part of parts.slice(0, -1)) {
    const candidate = [...head, part].join("\\") + "\\…\\" + tail;
    if (candidate.length > max) break;
    head.push(part);
  }
  if (head.length > 0) return head.join("\\") + "\\…\\" + tail;
  if (tail.length + 2 <= max && parts.length > 1) return "…\\" + tail;
  // One long segment: keep both ends.
  const keep = Math.max(max - 1, 2);
  const front = Math.ceil(keep / 2);
  return path.slice(0, front) + "…" + path.slice(path.length - (keep - front));
}

/** Making a formatter costs far more than using one, and lists use many. */
const timeFormats = new Map<string | undefined, Intl.DateTimeFormat>();

export function fmtTime(ms: number, locale?: string): string {
  let format = timeFormats.get(locale);
  if (!format) {
    format = new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeStyle: "short" });
    timeFormats.set(locale, format);
  }
  return format.format(ms);
}
