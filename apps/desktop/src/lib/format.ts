import { locale } from "@/lib/i18n";

const PRIVACY_KEY = "jabuti.privacy";
let hideAmounts = localStorage.getItem(PRIVACY_KEY) === "1";

/** Privacy mode: every amount shows as "R$ •••••" (safe for screenshots and screen sharing). */
export const privacy = {
  get: () => hideAmounts,
  set(on: boolean) {
    hideAmounts = on;
    localStorage.setItem(PRIVACY_KEY, on ? "1" : "0");
  },
};

function masked(currency: string): string {
  const symbol = new Intl.NumberFormat(locale, { style: "currency", currency })
    .formatToParts(0)
    .find((p) => p.type === "currency")?.value;
  return `${symbol ?? currency} •••••`;
}

// Intl formats a numeric string exactly, so a balance never round-trips through a float.
export function formatMoney(amount: string, currency: string): string {
  if (hideAmounts) return masked(currency);
  return new Intl.NumberFormat(locale, { style: "currency", currency }).format(
    amount as `${number}`,
  );
}

/** Short axis labels ("R$ 90 mil"); masked in privacy mode. */
export function formatCompactMoney(value: number, currency: string): string {
  if (hideAmounts) return "•••";
  return new Intl.NumberFormat(locale, { style: "currency", currency, notation: "compact" }).format(value);
}

export const isNegative = (amount: string) => amount.trimStart().startsWith("-");

// Dates arrive as "YYYY-MM-DD". Format in UTC so they don't shift a day in GMT-3.
export function formatDate(isoDate: string): string {
  // pt-BR says "10 de dez."; the short column wants "10 dez.".
  return new Intl.DateTimeFormat(locale, { day: "2-digit", month: "short", timeZone: "UTC" })
    .format(new Date(isoDate))
    .replace(" de ", " ");
}

export function timeAgo(ms: number): string {
  const rtf = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  const minutes = Math.round((ms - Date.now()) / 60_000);
  if (Math.abs(minutes) < 60) return rtf.format(minutes, "minute");
  const hours = Math.round(minutes / 60);
  if (Math.abs(hours) < 48) return rtf.format(hours, "hour");
  return rtf.format(Math.round(hours / 24), "day");
}

export const daysUntil = (iso: string) => Math.floor((new Date(iso).getTime() - Date.now()) / 86_400_000);

/** "2027-01" or "2027-01-14" -> "Jan" (with the year when it isn't the current one). */
export function formatMonth(iso: string): string {
  const date = new Date(`${iso.slice(0, 7)}-01`);
  const sameYear = date.getUTCFullYear() === new Date().getFullYear();
  return new Intl.DateTimeFormat(locale, {
    month: "short",
    year: sameYear ? undefined : "2-digit",
    timeZone: "UTC",
  }).format(date);
}

/** "24,0%" in Portuguese, "24.0%" in English; `signed` adds "+" to gains. Display ratios only. */
export function formatPercent(value: number, signed = false): string {
  return new Intl.NumberFormat(locale, {
    style: "percent",
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
    signDisplay: signed ? "exceptZero" : "auto",
  }).format(value / 100);
}

/** "15 mai. 2035": a date with its year. */
export function formatFullDate(isoDate: string): string {
  return new Intl.DateTimeFormat(locale, { day: "2-digit", month: "short", year: "numeric", timeZone: "UTC" }).format(
    new Date(isoDate),
  );
}

/** "2026-11" -> "novembro". */
export const monthName = (yearMonth: string) =>
  new Intl.DateTimeFormat(locale, { month: "long", timeZone: "UTC" }).format(new Date(`${yearMonth}-01`));
