// Intl formats a numeric string exactly, so a balance never round-trips through a float.
export function formatMoney(amount: string, currency: string): string {
  return new Intl.NumberFormat(undefined, { style: "currency", currency }).format(
    amount as `${number}`,
  );
}

export const isNegative = (amount: string) => amount.trimStart().startsWith("-");

// Dates arrive as "YYYY-MM-DD". Format in UTC so they don't shift a day in GMT-3.
export function formatDate(isoDate: string): string {
  return new Intl.DateTimeFormat(undefined, { day: "2-digit", month: "short", timeZone: "UTC" }).format(
    new Date(isoDate),
  );
}

export function timeAgo(ms: number): string {
  const rtf = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });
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
  return new Intl.DateTimeFormat(undefined, {
    month: "short",
    year: sameYear ? undefined : "2-digit",
    timeZone: "UTC",
  }).format(date);
}
