import { i18n, LANGUAGES } from "../i18n/index.svelte";

const locale = () => LANGUAGES[i18n.lang].locale;

export function formatDate(seconds: number): string {
  return new Intl.DateTimeFormat(locale(), { day: "numeric", month: "short", year: "numeric" }).format(seconds * 1000);
}

export function formatDateTime(seconds: number): string {
  return new Intl.DateTimeFormat(locale(), { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" }).format(
    seconds * 1000,
  );
}

export function formatTime(seconds: number): string {
  return new Intl.DateTimeFormat(locale(), { hour: "2-digit", minute: "2-digit" }).format(seconds * 1000);
}

export function formatNumber(value: number): string {
  return new Intl.NumberFormat(locale()).format(value);
}

export type Period = "today" | "week" | "older";

/** Calendar days of the browser, not slices of 24 hours. */
export function periodOf(seconds: number, now = Date.now()): Period {
  const midnight = new Date(now).setHours(0, 0, 0, 0);
  if (seconds * 1000 >= midnight) return "today";
  return seconds * 1000 >= midnight - 6 * 86_400_000 ? "week" : "older";
}
