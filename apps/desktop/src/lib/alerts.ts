import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";

import type { Alert, Dashboard } from "@/lib/api";
import { formatDate, formatMoney, monthName } from "@/lib/format";
import { t } from "@/lib/i18n";

const ON_KEY = "jabuti.alerts";
const SENT_KEY = "jabuti.alerts.sent";
// Keys of alerts already shown on this device; old ones fall off.
const SENT_KEPT = 300;

export const alertsOn = () => localStorage.getItem(ON_KEY) === "1";

/** Turns notifications on (asking the system first) or off. Returns whether they are on. */
export async function setAlertsOn(on: boolean): Promise<boolean> {
  const granted = on && ((await isPermissionGranted()) || (await requestPermission()) === "granted");
  localStorage.setItem(ON_KEY, granted ? "1" : "0");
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

export const notifyNew = (data: Dashboard) => notifyOnce(data.alerts, (a) => text(a, data));
