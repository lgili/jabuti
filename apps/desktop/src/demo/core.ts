// The web demo's stand-in for Tauri's `invoke`: answers come from `data.json`, dumped from the
// real Rust code over the demo data (see `dump_web_demo`). Nothing is saved.
import type { TransactionPage } from "@/lib/api";
import { t } from "@/lib/i18n";

import data from "./data.json";

type Args = Record<string, unknown> | undefined;
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const d = data as Record<string, Record<string, any>>;

// The answers are as of the day they were dumped, so the demo lives on that day: "today",
// "in 3 days" and the month in view match them whenever the page is opened.
const dumped: string | undefined = d.clock?.today;
if (dumped) {
  const Real = Date;
  const off = new Real(new Real().toDateString()).getTime() - new Real(`${dumped}T00:00:00`).getTime();
  window.Date = class extends Real {
    constructor(...a: unknown[]) {
      // @ts-expect-error Date's overloads, passed through as given.
      super(...(a.length ? a : [Real.now() - off]));
    }
    static now() {
      return Real.now() - off;
    }
  } as DateConstructor;
}

const fold = (s: string) =>
  s
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase();

/** The demo's transactions, filtered here: the dump holds the first page of each view. */
function transactions(filter: Record<string, string | boolean | undefined> = {}): TransactionPage {
  // shortcut: filters the dumped first page only, enough for the demo's few hundred rows.
  const owner = String(filter.owner ?? "");
  const query = String(filter.query ?? "").trim().toLowerCase();
  // A tag alone: its page was saved with the totals Rust added up.
  const tagged = !filter.account_id && !filter.category && !filter.review && !filter.month && d.search_transactions[`${owner}|${query}`];
  if (tagged) return tagged;
  // A card's open bill was saved whole, with the totals Rust added up.
  const bill = filter.open_bill && d.search_transactions[`${owner}|bill|${filter.account_id}`];
  if (bill && !filter.category && !query && !filter.review) return bill;
  const page: TransactionPage = bill || (d.search_transactions[owner] ?? d.search_transactions[""]);
  const words = fold(String(filter.query ?? ""))
    .split(/\s+/)
    .filter(Boolean);
  const rows = page.rows.filter(
    (r) =>
      words.every((w) => fold(`${r.description} ${r.note ?? ""}`).includes(w)) &&
      (!filter.account_id || r.account_id === filter.account_id) &&
      (!filter.category || (filter.category === "none" ? r.category_id === null : r.category_id === filter.category)) &&
      (!filter.review || r.needs_review) &&
      (!filter.month || r.date.startsWith(String(filter.month))),
  );
  // No totals for other filters: money is only ever added up in Rust.
  return { ...page, rows, total: rows.length, sums: [] };
}

const notSaved = () => t("This is the web demo: nothing is saved. Download Jabuti to use your own data.");

export async function invoke<T>(cmd: string, args?: Args): Promise<T> {
  const owner = String(args?.owner ?? "");
  const answer = (() => {
    switch (cmd) {
      case "dashboard":
        return d.dashboard[owner] ?? d.dashboard[""];
      case "search_transactions":
        return transactions(args?.filter as Record<string, string>);
      case "category_detail":
        // A month with nothing in the category was not dumped: keep the year's chart.
        return (
          d.category_detail[`${owner}|${args?.category}|${args?.month}`] ?? {
            months: Object.entries(d.category_detail).find(([k]) => k.startsWith(`${owner}|${args?.category}|`))?.[1].months ?? [],
            payees: [],
          }
        );
      case "unfiled":
        return d.unfiled?.[owner] ?? d.unfiled?.[""] ?? [];
      case "investment_report":
        return d.investment_report[args?.year ? `${owner}|${args.year}` : owner] ?? d.investment_report[""];
      case "tax_sheet":
        return d.tax_sheet[`${owner}|${args?.year}`] ?? { year: args?.year, assets: [], income: [] };
      case "contribution_plan":
        if (String(args?.amount ?? "").trim()) throw notSaved();
        return d.contribution_plan[owner] ?? d.contribution_plan[""];
      case "screener":
        if (!d.screener) throw notSaved();
        return d.screener;
      case "ai_access":
      case "ai_chat":
        return d[cmd];
      case "backup_info":
        return { last: null, kept: 0 };
      case "sync_devices":
      case "screener_alerts":
        return [];
      case "has_pluggy_credentials":
        return false;
      case "refresh_quotes":
      case "preview_rule":
      case "pluggy_item_status":
        return null;
      default:
        throw notSaved();
    }
  })();
  return answer as T;
}
