import {
  BadgeCheck,
  ChevronDown,
  Download,
  RefreshCw,
  Search,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";

import { PageHeader } from "@/components/shell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  api,
  type Holding,
  type Screen,
  type ScreenerFactor,
  type ScreenerRow,
  type ScreenerWatch,
} from "@/lib/api";
import { notifyOnce } from "@/lib/alerts";
import {
  formatCompactMoney,
  formatFullDate,
  formatPercent,
} from "@/lib/format";
import { locale, t } from "@/lib/i18n";
import { cn } from "@/lib/utils";

export const FACTOR: Record<ScreenerFactor, string> = {
  quality: t("Quality"),
  value: t("Value"),
  risk: t("Balance sheet"),
  momentum: t("Momentum"),
  growth: t("Growth"),
  low_risk: t("Low volatility"),
  valuation: t("Price"),
  income_quality: t("Income quality"),
  liquidity: t("Liquidity"),
  leverage_mgmt: t("Leverage and fees"),
};

type Kind = "stocks" | "funds";
const FACTORS: Record<Kind, ScreenerFactor[]> = {
  stocks: ["quality", "value", "risk", "momentum", "growth", "low_risk"],
  funds: ["valuation", "income_quality", "liquidity", "leverage_mgmt"],
};
// Literal classes, so Tailwind sees them.
const GRID: Record<Kind, string> = {
  stocks: "lg:grid-cols-[3rem_minmax(0,1fr)_4rem_repeat(6,4.5rem)_1.5rem]",
  funds: "lg:grid-cols-[3rem_minmax(0,1fr)_4rem_repeat(4,4.5rem)_1.5rem]",
};

/** A fund's peer group, as the core names it. */
const FUND_KIND: Record<string, string> = {
  brick: t("Brick (properties)"),
  paper: t("Paper (real-estate debt)"),
  fund_of_funds: t("Fund of funds"),
  hybrid: t("Hybrid"),
};
const group = (s: string) => FUND_KIND[s] ?? s;

const METRIC: Record<
  string,
  [string, "pct" | "x" | "score" | "num" | "money" | "count" | "z"]
> = {
  roic: [t("Return on invested capital"), "pct"],
  piotroski_f: [t("Piotroski F-Score"), "score"],
  accruals: [t("Profit not backed by cash (accruals)"), "pct"],
  gross_margin: [t("Gross margin"), "pct"],
  interest_coverage: [t("Interest coverage (EBIT / financial expenses)"), "x"],
  ev_ebit: ["EV / EBIT", "x"],
  fcf_yield: [t("Free cash flow yield"), "pct"],
  price_to_book: [t("Price / book"), "x"],
  shareholder_yield: [t("Shareholder yield (dividends + buybacks)"), "pct"],
  altman_z: ["Altman Z''", "num"],
  beneish_m: ["Beneish M-Score", "num"],
  net_debt_ebitda: [t("Net debt / EBITDA"), "x"],
  momentum_12_1: [t("12-month return, skipping the last month"), "pct"],
  dist_above_10m_avg: [t("Price vs its 10-month average"), "pct"],
  revenue_growth: [t("Revenue growth"), "pct"],
  earnings_growth: [t("Earnings growth"), "pct"],
  volatility: [t("Volatility (annualized)"), "pct"],
  price_to_nav: [t("Price / net asset value (P/VP)"), "num"],
  dy_vs_history: [
    t("Latest payout yield vs its own 12 months (deviations)"),
    "z",
  ],
  yield_spread: [t("Dividend yield, last 12 months"), "pct"],
  vacancy: [t("Vacancy (empty area of its rented buildings)"), "pct"],
  payout_stability: [
    t("Steadiness of monthly payouts (1 = always the same)"),
    "num",
  ],
  nav_change: [t("Change in net asset value per share, 12 months"), "pct"],
  traded: [t("Average traded per day"), "money"],
  holders: [t("Holders"), "count"],
  leverage: [t("Liabilities / assets"), "pct"],
  admin_fee: [t("Admin fee (annual)"), "pct"],
};

export const FLAG: Record<
  ScreenerRow["flags"][number]["key"],
  [string, string]
> = {
  distress: [
    t("Distress"),
    t(
      "Altman Z'' below 1.1, a sign of financial distress: sent to the bottom of the list.",
    ),
  ],
  manipulation: [
    t("Earnings quality"),
    t(
      "Beneish M-Score above −1.78: the accounts resemble those of companies that inflated earnings. One point off the score.",
    ),
  ],
  over_leverage: [
    t("High debt"),
    t("Net debt above 4× EBITDA: one point off the score."),
  ],
  high_leverage: [
    t("High leverage"),
    t("Liabilities above 40% of assets: one point off the score."),
  ],
  high_vacancy: [
    t("High vacancy"),
    t("Over 15% of its rented area is empty: one point off the score."),
  ],
  dy_trap: [
    t("Yield spike"),
    t(
      "The latest payout yield is far above the fund's own history: it may be a one-off or a falling price. The score is left alone.",
    ),
  ],
};

/** The notification for a change in a held stock or fund. */
function watchText(w: ScreenerWatch): { title: string; body: string } {
  if (w.kind === "flag")
    return {
      title: `${w.ticker}: ${FLAG[w.flag][0]}`,
      body: FLAG[w.flag][1],
    };
  const scores = { from: Math.round(w.from), to: Math.round(w.to) };
  return {
    title: t("{ticker}: screener score fell", { ticker: w.ticker }),
    body: w.factor
      ? t("From {from} to {to}; {factor} worsened the most.", {
          ...scores,
          factor: FACTOR[w.factor],
        })
      : t("From {from} to {to}.", scores),
  };
}

/** Notifies, once each, what changed for held stocks and funds since the last download. */
export const notifyScreener = () =>
  api.screenerAlerts().then((w) => notifyOnce(w, watchText));

/** Red for flags that cost points, amber for a warning that doesn't. */
export const flagTone = (f: ScreenerRow["flags"][number]) =>
  f.severity === "warning"
    ? "text-amber-600 dark:text-amber-400"
    : "text-red-600 dark:text-red-400";

const ALL = "__all";
const LIMIT = 50;

function metricValue(key: string, v: number | null): string {
  if (v === null) return "—";
  const kind = METRIC[key]?.[1] ?? "num";
  if (kind === "pct")
    return formatPercent(
      v * 100,
      key.includes("growth") ||
        key.startsWith("momentum") ||
        key.startsWith("dist") ||
        key === "nav_change",
    );
  if (kind === "money") return formatCompactMoney(v, "BRL");
  if (kind === "count") return v.toLocaleString(locale);
  if (kind === "x")
    return `${v.toLocaleString(locale, { maximumFractionDigits: 1 })}×`;
  if (kind === "score") return `${v}/9`;
  if (kind === "z")
    return `${v.toLocaleString(locale, { maximumFractionDigits: 1, signDisplay: "exceptZero" })} σ`;
  return v.toLocaleString(locale, { maximumFractionDigits: 2 });
}

function peers(z: number | null): [string, string] {
  if (z === null) return [t("no data"), "text-muted-foreground"];
  if (z >= 0.5)
    return [t("better than peers"), "text-emerald-700 dark:text-emerald-400"];
  if (z <= -0.5)
    return [t("worse than peers"), "text-red-600 dark:text-red-400"];
  return [t("in line with peers"), "text-muted-foreground"];
}

/** A z-score from -3 to 3 as a bar growing left or right of the middle. */
function ZBar({ z, label }: { z: number; label: string }) {
  const width = (Math.min(Math.abs(z), 3) / 3) * 50;
  const text = `${label}: ${z.toLocaleString(locale, { maximumFractionDigits: 1, signDisplay: "exceptZero" })}`;
  return (
    <div
      className="bg-muted relative h-2 w-full rounded-full"
      role="img"
      aria-label={text}
      title={text}
    >
      <div className="bg-border absolute inset-y-0 left-1/2 w-px" />
      <div
        className={cn(
          "absolute inset-y-0 rounded-full",
          z >= 0 ? "left-1/2 bg-emerald-500" : "right-1/2 bg-red-500",
        )}
        style={{ width: `${width}%` }}
      />
    </div>
  );
}

function Details({
  r,
  kind,
  realRate,
}: {
  r: ScreenerRow;
  kind: Kind;
  realRate: number | null;
}) {
  const when = {
    period: formatFullDate(r.period_end),
    received: formatFullDate(r.received),
    date: formatFullDate(r.price_date),
    traded: formatCompactMoney(r.traded_avg, "BRL"),
  };
  const sorted = [...r.factors].sort((a, b) => b.z - a.z);
  const strong = sorted.filter((f) => f.z >= 0.5).slice(0, 2);
  const weak = sorted
    .filter((f) => f.z <= -0.5)
    .reverse()
    .slice(0, 2);
  return (
    <div className="bg-muted/40 space-y-4 px-4 py-4 text-sm">
      <p>
        {strong.length > 0 &&
          t("Stands out in {list}.", {
            list: strong.map((f) => FACTOR[f.key]).join(", "),
          }) + " "}
        {weak.length > 0 &&
          t("Falls behind in {list}.", {
            list: weak.map((f) => FACTOR[f.key]).join(", "),
          })}
        {strong.length === 0 &&
          weak.length === 0 &&
          (kind === "funds"
            ? t("Close to the middle of funds of its kind in every factor.")
            : t("Close to the middle of its sector in every factor."))}
      </p>
      {r.conviction && (
        <p>
          {t(
            "High conviction: rescoring 500 resamples of the list, even the low end of its score stays above the median.",
          )}
        </p>
      )}
      {r.magic_rank !== null && (
        <p className="text-muted-foreground">
          {t("Magic Formula rank: {n}.", { n: r.magic_rank })}
        </p>
      )}
      {r.flags.map((f) => (
        <p key={f.key} className={flagTone(f)}>
          {FLAG[f.key][1]}
        </p>
      ))}
      <div className="grid gap-x-8 gap-y-4 md:grid-cols-2 xl:grid-cols-3">
        {r.factors.map((f) => (
          <div key={f.key} className="space-y-1.5">
            <p className="font-medium">
              {FACTOR[f.key]}{" "}
              <span className="text-muted-foreground font-normal">
                · {t("weight {n}", { n: formatPercent(f.weight * 100) })}
              </span>
            </p>
            {r.metrics
              .filter((m) => m.factor === f.key)
              .map((m) => {
                const [text, tone] = peers(m.z);
                // The spread is scored; the yield itself is what people know.
                const spread = m.key === "yield_spread" && realRate !== null;
                const label = spread
                  ? t("Dividend yield, last 12 months, vs NTN-B {rate}", {
                      rate: formatPercent(realRate * 100),
                    })
                  : (METRIC[m.key]?.[0] ?? m.key);
                const value =
                  spread && m.value !== null
                    ? `${formatPercent((m.value + realRate) * 100)} (${formatPercent(m.value * 100, true)})`
                    : metricValue(m.key, m.value);
                return (
                  <div key={m.key} className="flex justify-between gap-3">
                    <span className="text-muted-foreground">{label}</span>
                    <span className="text-right whitespace-nowrap">
                      <span className="tabular-nums">{value}</span>{" "}
                      <span className={cn("text-xs", tone)}>{text}</span>
                    </span>
                  </div>
                );
              })}
          </div>
        ))}
      </div>
      <p className="text-muted-foreground text-xs">
        {kind === "funds"
          ? t(
              "Monthly report of {period} (filed with the CVM on {received}); price of {date}; average traded per day {traded}.",
              when,
            )
          : t(
              "Balance sheet of {period} (filed with the CVM on {received}); price of {date}; average traded per day {traded}.",
              when,
            )}
      </p>
    </div>
  );
}

export function ScreenerPage({ holdings }: { holdings: Holding[] }) {
  const [screen, setScreen] = useState<Screen | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [sector, setSector] = useState(ALL);
  const [open, setOpen] = useState<string | null>(null);
  const [showAll, setShowAll] = useState(false);
  const [order, setOrder] = useState<"score" | "magic">("score");
  const [onlyConviction, setOnlyConviction] = useState(false);
  const [kind, setKind] = useState<Kind>("stocks");
  const pick = (k: Kind) => {
    setKind(k);
    setSector(ALL);
    setQuery("");
    setOpen(null);
    setShowAll(false);
    setOrder("score");
  };

  useEffect(() => {
    api
      .screener()
      .then(setScreen)
      .catch((e) => setError(t(String(e))));
  }, []);
  const download = () => {
    setBusy(true);
    setError(null);
    api
      .screener(true)
      .then((s) => {
        setScreen(s);
        notifyScreener().catch(() => {});
      })
      .catch((e) => setError(t(String(e))))
      .finally(() => setBusy(false));
  };

  const held = useMemo(
    () => new Set(holdings.map((h) => h.code).filter(Boolean)),
    [holdings],
  );
  const list = (kind === "funds" ? screen?.funds : screen?.rows) ?? [];
  const sectors = [...new Set(list.map((r) => r.sector))].sort((a, b) =>
    group(a).localeCompare(group(b), locale),
  );
  const q = query.trim().toLowerCase();
  const rows = list.filter(
    (r) =>
      (sector === ALL || r.sector === sector) &&
      (!onlyConviction || r.conviction) &&
      (!q ||
        r.name.toLowerCase().includes(q) ||
        r.tickers.some((c) => c.toLowerCase().includes(q))),
  );
  if (order === "magic") {
    // Companies the formula can't rank (banks, insurers) go last.
    rows.sort(
      (a, b) => (a.magic_rank ?? Infinity) - (b.magic_rank ?? Infinity),
    );
  }
  const shown = showAll ? rows : rows.slice(0, LIMIT);
  const ideas = (
    (kind === "funds" ? screen?.fund_ideas : screen?.ideas) ?? []
  ).flatMap((code) => list.find((r) => r.ticker === code) ?? []);
  const look = (r: ScreenerRow) => {
    setQuery(r.ticker);
    setSector(ALL);
    setOnlyConviction(false);
    setOpen(r.cnpj);
  };

  return (
    <div className="space-y-6">
      <PageHeader
        title={t("Screener")}
        description={t(
          "Brazilian stocks and real-estate funds (FIIs) scored against their peers, from filings at the CVM and prices at B3.",
        )}
        actions={
          screen?.fetched && (
            <Button
              variant="ghost"
              size="sm"
              onClick={download}
              disabled={busy}
            >
              <RefreshCw className={cn(busy && "animate-spin")} />
              {busy
                ? t("Downloading…")
                : t("Updated {date}", { date: formatFullDate(screen.fetched) })}
            </Button>
          )
        }
      />
      {error && (
        <p className="text-sm text-red-600 dark:text-red-400" role="alert">
          {error}
        </p>
      )}
      {screen && !screen.fetched && (
        <Card>
          <CardContent className="space-y-4">
            <p>
              {t(
                "The screener reads public data: every listed company's annual statements, the real-estate funds' monthly reports and a year of B3 prices.",
              )}
            </p>
            <p className="text-muted-foreground text-sm">
              {t(
                "The first download is about 55 MB and takes a minute. Nothing about you is sent.",
              )}
            </p>
            <Button onClick={download} disabled={busy}>
              {busy ? <RefreshCw className="animate-spin" /> : <Download />}
              {busy ? t("Downloading…") : t("Download data")}
            </Button>
          </CardContent>
        </Card>
      )}
      {screen?.fetched && (
        <>
          <div
            className="bg-muted flex w-fit gap-1 rounded-lg p-1"
            role="group"
            aria-label={t("Asset type")}
          >
            {(
              [
                ["stocks", t("Stocks")],
                ["funds", t("Real-estate funds (FIIs)")],
              ] as const
            ).map(([id, label]) => (
              <button
                key={id}
                type="button"
                aria-pressed={kind === id}
                onClick={() => pick(id)}
                className={cn(
                  "rounded-md px-3 py-1.5 text-sm",
                  kind === id
                    ? "bg-background font-medium shadow-sm"
                    : "text-muted-foreground",
                )}
              >
                {label}
              </button>
            ))}
          </div>
          <p className="text-muted-foreground text-xs">
            {kind === "funds"
              ? t(
                  "Numbers to study, not a recommendation. Each fund is compared with funds of its kind (brick, paper, fund of funds, hybrid), from the monthly reports at the CVM; scores don't predict returns. Only funds trading over R$ 500 thousand a day are listed.",
                )
              : t(
                  "Numbers to study, not a recommendation. Scores describe past filings and prices; they don't predict returns. Only stocks trading over R$ 1 million a day are listed.",
                )}
          </p>
          {kind === "funds" && list.length === 0 && (
            <Card>
              <CardContent className="space-y-3">
                <p className="text-sm">
                  {t(
                    "The saved data is from before the funds were added. Update it to score them.",
                  )}
                </p>
                <Button onClick={download} disabled={busy}>
                  {busy ? <RefreshCw className="animate-spin" /> : <Download />}
                  {busy ? t("Downloading…") : t("Update data")}
                </Button>
              </CardContent>
            </Card>
          )}
          {ideas.length > 0 && (
            <Card>
              <CardHeader>
                <CardTitle className="text-base">
                  {t("Ideas to diversify")}
                </CardTitle>
                <CardDescription>
                  {kind === "funds"
                    ? t(
                        "Funds you don't hold: high conviction first, from the kinds you hold least of, at most two per kind and none with a red flag. A place to start studying.",
                      )
                    : t(
                        "Stocks you don't hold: high conviction first, from the sectors you hold least of, at most two per sector and none with a red flag. A place to start studying.",
                      )}
                </CardDescription>
              </CardHeader>
              <CardContent className="grid gap-2 sm:grid-cols-2 xl:grid-cols-4">
                {ideas.map((r) => (
                  <button
                    key={r.ticker}
                    type="button"
                    onClick={() => look(r)}
                    className="hover:bg-muted min-w-0 rounded-lg border p-3 text-left"
                  >
                    <span className="flex items-center gap-1.5">
                      <span className="font-mono font-medium">{r.ticker}</span>
                      {r.conviction && (
                        <BadgeCheck
                          className="size-4 text-emerald-600 dark:text-emerald-400"
                          role="img"
                          aria-label={t("High conviction")}
                        />
                      )}
                      <span className="ml-auto font-semibold tabular-nums">
                        {Math.round(r.percentile)}
                      </span>
                    </span>
                    <span className="block truncate text-sm">{r.name}</span>
                    <span className="text-muted-foreground block truncate text-xs">
                      {group(r.sector)}
                    </span>
                  </button>
                ))}
              </CardContent>
            </Card>
          )}
          <div className="flex flex-wrap gap-2">
            <div className="relative min-w-56 flex-1">
              <Search
                className="text-muted-foreground absolute top-1/2 left-3 size-4 -translate-y-1/2"
                aria-hidden
              />
              <Input
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder={
                  kind === "funds"
                    ? t("Search ticker or fund")
                    : t("Search ticker or company")
                }
                aria-label={
                  kind === "funds"
                    ? t("Search ticker or fund")
                    : t("Search ticker or company")
                }
                className="pl-9"
              />
            </div>
            <Select value={sector} onValueChange={setSector}>
              <SelectTrigger
                className="w-64"
                aria-label={kind === "funds" ? t("Type") : t("Sector")}
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>
                  {kind === "funds" ? t("All types") : t("All sectors")}
                </SelectItem>
                {sectors.map((s) => (
                  <SelectItem key={s} value={s}>
                    {group(s)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          <div className="flex flex-wrap items-center gap-3">
            {kind === "stocks" && (
              <div
                className="bg-muted flex gap-1 rounded-lg p-1"
                role="group"
                aria-label={t("Order")}
              >
                {(
                  [
                    ["score", t("Multifactor score")],
                    ["magic", t("Magic Formula")],
                  ] as const
                ).map(([id, label]) => (
                  <button
                    key={id}
                    type="button"
                    aria-pressed={order === id}
                    onClick={() => setOrder(id)}
                    className={cn(
                      "rounded-md px-3 py-1.5 text-sm",
                      order === id
                        ? "bg-background font-medium shadow-sm"
                        : "text-muted-foreground",
                    )}
                  >
                    {label}
                  </button>
                ))}
              </div>
            )}
            <button
              type="button"
              aria-pressed={onlyConviction}
              onClick={() => setOnlyConviction((v) => !v)}
              className={cn(
                "flex items-center gap-1.5 rounded-lg border px-3 py-1.5 text-sm",
                onlyConviction
                  ? "border-emerald-500/60 bg-emerald-500/10 font-medium"
                  : "text-muted-foreground",
              )}
            >
              <BadgeCheck
                className="size-4 text-emerald-600 dark:text-emerald-400"
                aria-hidden
              />
              {t("High conviction only")}
            </button>
          </div>
          {order === "magic" && (
            <p className="text-muted-foreground text-xs">
              {t(
                "Greenblatt's Magic Formula ranks only by earnings yield (EBIT / EV) and return on capital, with no sector comparison.",
              )}{" "}
              {screen.magic_agreement !== null &&
                t(
                  "It agrees with the multifactor score at {n} (1 = same order, 0 = unrelated).",
                  {
                    n: screen.magic_agreement.toLocaleString(locale, {
                      maximumFractionDigits: 2,
                    }),
                  },
                )}
            </p>
          )}
          <Card className="py-0">
            <div className="divide-y">
              <div
                className={cn(
                  "text-muted-foreground hidden items-end gap-3 px-4 py-2 text-xs lg:grid",
                  GRID[kind],
                )}
              >
                <span>#</span>
                <span>{kind === "funds" ? t("Fund") : t("Company")}</span>
                <span className="text-right">{t("Score")}</span>
                {FACTORS[kind].map((f) => (
                  <span
                    key={f}
                    className="truncate text-center"
                    title={FACTOR[f]}
                  >
                    {FACTOR[f]}
                  </span>
                ))}
                <span />
              </div>
              {shown.map((r) => {
                const isOpen = open === r.cnpj;
                return (
                  <div key={r.cnpj}>
                    <button
                      type="button"
                      onClick={() => setOpen(isOpen ? null : r.cnpj)}
                      aria-expanded={isOpen}
                      className={cn(
                        "hover:bg-muted/50 focus-visible:ring-ring grid w-full grid-cols-[3rem_minmax(0,1fr)_4rem_1.5rem] items-center gap-3 px-4 py-3 text-left text-sm outline-none focus-visible:ring-2 focus-visible:ring-inset",
                        GRID[kind],
                      )}
                    >
                      <span className="text-muted-foreground tabular-nums">
                        {order === "magic" ? (r.magic_rank ?? "—") : r.rank}
                      </span>
                      <span className="min-w-0">
                        <span className="flex min-w-0 items-center gap-2">
                          <span className="font-mono font-medium">
                            {r.ticker}
                          </span>
                          {r.conviction && (
                            <span
                              title={t("High conviction")}
                              className="shrink-0"
                            >
                              <BadgeCheck
                                className="size-4 text-emerald-600 dark:text-emerald-400"
                                role="img"
                                aria-label={t("High conviction")}
                              />
                            </span>
                          )}
                          <span className="min-w-0 truncate">{r.name}</span>
                        </span>
                        <span className="text-muted-foreground block truncate text-xs">
                          {group(r.sector)} ·{" "}
                          {formatCompactMoney(r.market_cap, "BRL")}
                        </span>
                        {(r.flags.length > 0 ||
                          r.tickers.some((c) => held.has(c))) && (
                          <span className="mt-1 flex flex-wrap gap-1">
                            {r.tickers.some((c) => held.has(c)) && (
                              <Badge variant="secondary">
                                {t("In your portfolio")}
                              </Badge>
                            )}
                            {r.flags.map((f) => (
                              <Badge
                                key={f.key}
                                variant="outline"
                                className={cn("border-current/50", flagTone(f))}
                              >
                                {FLAG[f.key][0]}
                              </Badge>
                            ))}
                          </span>
                        )}
                      </span>
                      <span
                        className="text-right font-semibold tabular-nums"
                        title={t("Scores above {n}% of the list", {
                          n: Math.round(r.percentile),
                        })}
                      >
                        {Math.round(r.percentile)}
                      </span>
                      {r.factors.map((f) => (
                        <span key={f.key} className="hidden px-1 lg:block">
                          <ZBar z={f.z} label={FACTOR[f.key]} />
                        </span>
                      ))}
                      <ChevronDown
                        className={cn(
                          "text-muted-foreground size-4 transition-transform",
                          isOpen && "rotate-180",
                        )}
                        aria-hidden
                      />
                    </button>
                    {isOpen && (
                      <Details r={r} kind={kind} realRate={screen.real_rate} />
                    )}
                  </div>
                );
              })}
              {rows.length === 0 && (
                <p className="text-muted-foreground px-4 py-6 text-sm">
                  {kind === "funds"
                    ? t("No fund matches.")
                    : t("No company matches.")}
                </p>
              )}
              {rows.length > LIMIT && (
                <button
                  type="button"
                  onClick={() => setShowAll((v) => !v)}
                  className="text-muted-foreground w-full px-4 py-3 text-left text-sm hover:underline"
                >
                  {showAll
                    ? t("Show fewer")
                    : t("Show all {n}", { n: rows.length })}
                </button>
              )}
            </div>
          </Card>
        </>
      )}
    </div>
  );
}
