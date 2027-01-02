import {
  cancelAll,
  isPermissionGranted,
  requestPermission,
  Schedule,
  sendNotification,
} from "@tauri-apps/plugin-notification";

import type { Alert, Dashboard } from "@/lib/api";
import { formatDate, formatMoney, monthName } from "@/lib/format";
import { t } from "@/lib/i18n";
import { isPhone } from "@/lib/platform";

const ON_KEY = "jabuti.alerts";
const SENT_KEY = "jabuti.alerts.sent";
// Keys of alerts already shown on this device; old ones fall off.
const SENT_KEPT = 300;
// Alerts left scheduled with the system, by key, with the time each is told.
const AHEAD_KEY = "jabuti.alerts.ahead";
// The hour of its day a scheduled alert is told.
const AHEAD_HOUR = 9;

export const alertsOn = () => localStorage.getItem(ON_KEY) === "1";

/** Turns notifications on (asking the system first) or off. Returns whether they are on. */
export async function setAlertsOn(on: boolean): Promise<boolean> {
  const granted = on && ((await isPermissionGranted()) || (await requestPermission()) === "granted");
  localStorage.setItem(ON_KEY, granted ? "1" : "0");
  if (!granted && isPhone) {
    await cancelAll().catch(() => {});
    localStorage.removeItem(AHEAD_KEY);
  }
  return granted;
}

function text(a: Alert, data: Dashboard): { title: string; body: string } {
  switch (a.kind) {
    case "bill": {
      const card = data.accounts.find((x) => x.id === a.account_id);
      return {
        title: t("Card bill due {date}", { date: formatDate(a.due_date) }),
        body: `${card?.name ?? t("Card")}: ${formatMoney(a.total, card?.currency ?? "BRL")}`,
      };
    }
    case "bill_closes": {
      const card = data.accounts.find((x) => x.id === a.account_id);
      return {
        title: t("Card bill closes {date}", { date: formatDate(a.closes) }),
        body: `${card?.institution ?? t("Card")}: ${t("{amount} so far", { amount: formatMoney(a.total, card?.currency ?? "BRL") })}`,
      };
    }
    case "budget": {
      const name = data.categories.find((c) => c.id === a.category_id)?.name;
      const category = a.tag ? `#${a.tag}` : name ? t(name) : t("Uncategorized");
      const amounts = { spent: formatMoney(a.spent, a.currency), limit: formatMoney(a.limit, a.currency) };
      const body = a.whole ? t("{spent} of {limit} in total", amounts) : t("{spent} of {limit} this month", amounts);
      return a.level >= 100
        ? { title: t("{category}: budget used up", { category }), body }
        : { title: t("{category}: 80% of the budget spent", { category }), body };
    }
    case "price_rise":
      return {
        title: t("{name} got more expensive", { name: a.name }),
        body: t("From {from} to {to}", { from: formatMoney(a.from, a.currency), to: formatMoney(a.to, a.currency) }),
      };
    case "darf":
      return {
        title: t("DARF due {date}", { date: formatDate(a.due_date) }),
        body: t("Tax on {month}'s sales: {amount}, code 6015", {
          month: monthName(`${a.year}-${String(a.month).padStart(2, "0")}`),
          amount: formatMoney(a.amount, "BRL"),
        }),
      };
    case "shortfall":
      return {
        title: t("Money runs out on {date}", { date: formatDate(a.date) }),
        body: t("{amount} short of what's due by then", { amount: formatMoney(a.balance.replace("-", ""), a.currency) }),
      };
    case "unusual":
      return {
        title: t("A bigger charge than usual"),
        body: t("{what}: {amount}, usually about {typical}", {
          what: a.description,
          amount: formatMoney(a.amount, a.currency),
          typical: formatMoney(a.typical, a.currency),
        }),
      };
  }
}

/** Shows each alert once per device, when notifications are on. */
export async function notifyOnce<A extends { key: string }>(
  alerts: A[],
  text: (a: A) => { title: string; body: string },
): Promise<void> {
  if (!alertsOn() || alerts.length === 0) return;
  const sent: string[] = JSON.parse(localStorage.getItem(SENT_KEY) ?? "[]");
  const fresh = alerts.filter((a) => !sent.includes(a.key));
  if (fresh.length === 0 || !(await isPermissionGranted())) return;
  for (const a of fresh) sendNotification(text(a));
  localStorage.setItem(SENT_KEY, JSON.stringify([...sent, ...fresh.map((a) => a.key)].slice(-SENT_KEPT)));
}

/** What this phone has left scheduled with the system: how many alerts, and the next one's day. */
export function scheduled(): { count: number; next: string | null } {
  const times: Record<string, number> = JSON.parse(localStorage.getItem(AHEAD_KEY) ?? "{}");
  const coming = Object.values(times)
    .filter((at) => at > Date.now())
    .sort((a, b) => a - b);
  const day = (at: number) => {
    const d = new Date(at);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  };
  return { count: coming.length, next: coming.length ? day(coming[0]) : null };
}

/** A notification id the system takes (31 bits), the same for the same alert. */
const idOf = (key: string) => [...key].reduce((h, c) => (Math.imul(h, 31) + c.charCodeAt(0)) & 0x7fffffff, 0);

/**
 * Leaves the coming days' alerts scheduled with the system, so they are told with the app
 * closed. Phones only: a computer shows a scheduled notification at once.
 */
async function scheduleAhead(data: Dashboard): Promise<void> {
  await cancelAll();
  localStorage.removeItem(AHEAD_KEY);
  if (!alertsOn() || !(await isPermissionGranted())) return;
  const sent: string[] = JSON.parse(localStorage.getItem(SENT_KEY) ?? "[]");
  const times: Record<string, number> = {};
  for (const { on, alert } of data.ahead) {
    const at = new Date(`${on}T${String(AHEAD_HOUR).padStart(2, "0")}:00:00`);
    if (sent.includes(alert.key) || at.getTime() <= Date.now()) continue;
    sendNotification({ id: idOf(alert.key), ...text(alert, data), schedule: Schedule.at(at) });
    times[alert.key] = at.getTime();
  }
  localStorage.setItem(AHEAD_KEY, JSON.stringify(times));
}

/** Tells today's alerts and, on a phone, schedules the coming days' ones. */
export async function notifyNew(data: Dashboard): Promise<void> {
  if (isPhone) {
    // What the system told while the app was closed is not told again.
    const times: Record<string, number> = JSON.parse(localStorage.getItem(AHEAD_KEY) ?? "{}");
    const sent: string[] = JSON.parse(localStorage.getItem(SENT_KEY) ?? "[]");
    const told = Object.keys(times).filter((k) => times[k] <= Date.now() && !sent.includes(k));
    localStorage.setItem(SENT_KEY, JSON.stringify([...sent, ...told].slice(-SENT_KEPT)));
  }
  await notifyOnce(data.alerts, (a) => text(a, data));
  if (isPhone) await scheduleAhead(data);
}
