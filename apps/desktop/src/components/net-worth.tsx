import { TrendingDown, TrendingUp } from "lucide-react";
import { useState } from "react";
import { CartesianGrid, Line, LineChart, XAxis, YAxis } from "recharts";

import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader } from "@/components/ui/card";
import { type ChartConfig, ChartContainer, ChartTooltip } from "@/components/ui/chart";
import { AllInReais } from "@/components/abroad";
import type { Change, Converted, NetWorthPoint } from "@/lib/api";
import { formatCompactMoney, formatMoney, formatPercent, isNegative } from "@/lib/format";
import { locale, t } from "@/lib/i18n";
import { cn } from "@/lib/utils";

const RANGES: [number, string, string][] = [
  [30, t("1M"), t("past month")],
  [90, t("3M"), t("past 3 months")],
  [365, t("1Y"), t("past year")],
  [0, t("All"), t("all time")],
];

const config = { value: { label: t("Net worth"), color: "var(--chart-1)" } } satisfies ChartConfig;

const fullDate = (iso: string) =>
  new Intl.DateTimeFormat(locale, { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" }).format(
    new Date(iso),
  );

function daysAgo(days: number): string {
  const d = new Date();
  d.setDate(d.getDate() - days);
  return d.toLocaleDateString("en-CA"); // YYYY-MM-DD in local time
}

interface Point {
  date: string;
  /** For plotting only. */
  value: number;
  /** Exact decimal string, for display. */
  label: string;
}

function PointTooltip({ active, payload, currency }: { active?: boolean; payload?: { payload: Point }[]; currency: string }) {
  const p = active && payload?.[0]?.payload;
  if (!p) return null;
  return (
    <div className="bg-background rounded-lg border px-3 py-2 text-xs shadow-xl">
      <p className="text-sm font-semibold tabular-nums">{formatMoney(p.label, currency)}</p>
      <p className="text-muted-foreground">{fullDate(p.date)}</p>
    </div>
  );
}

export function NetWorth({
  netWorth,
  history,
  changes,
  stale = [],
  hideTotal = false,
  debt = {},
  converted,
}: {
  netWorth: Record<string, string>;
  history: NetWorthPoint[];
  changes: Change[];
  /** Banks whose last sync failed or stalled: the total may be out of date. */
  stale?: string[];
  /** When the total already shows elsewhere on the page: only the chart and the change. */
  hideTotal?: boolean;
  /** Currency -> still owed on loans, already taken off the total. */
  debt?: Record<string, string>;
  converted?: Converted | null;
}) {
  const currencies = Object.keys(netWorth);
  const [currency, setCurrency] = useState(currencies.includes("BRL") ? "BRL" : currencies[0]);
  const [range, setRange] = useState(365);
  if (!currency || !netWorth[currency]) return null;

  const from = range ? daysAgo(range) : "";
  const data: Point[] = history
    .filter((p) => p.currency === currency && p.date >= from)
    .map((p) => ({ date: p.date, value: Number(p.total), label: p.total }));
  // A single snapshot has nothing to compare against: "+R$0.00" would be noise.
  const change = data.length < 2 ? undefined : changes.find((c) => c.currency === currency && c.days === range);
  const down = change ? isNegative(change.delta) : false;
  // Percent is display-only; the amounts themselves come exact from Rust.
  const pct = change && Number(change.start) !== 0 ? (Number(change.delta) / Math.abs(Number(change.start))) * 100 : null;
  const rangeLabel = RANGES.find(([d]) => d === range)?.[2];

  return (
    <Card>
      <CardHeader className="flex flex-row flex-wrap items-start justify-between gap-4">
        <div className="space-y-1">
          <CardDescription>{hideTotal ? t("Net worth over time") : t("Net worth")}</CardDescription>
          {!hideTotal && (
            <p className="text-4xl font-semibold tracking-tight tabular-nums sm:text-5xl">{formatMoney(netWorth[currency], currency)}</p>
          )}
          {!hideTotal && Number(debt[currency] ?? 0) > 0 && (
            <p className="text-muted-foreground text-sm">
              {t("After {amount} still owed on loans", { amount: formatMoney(debt[currency], currency) })}
            </p>
          )}
          {!hideTotal && converted && <AllInReais amount={converted.net_worth} rates={converted.rates} />}
          {stale.length > 0 && (
            <p className="text-sm text-amber-700 dark:text-amber-400">
              {t("May be out of date: {banks} stopped updating.", { banks: stale.join(", ") })}
            </p>
          )}
          {change && (
            <p
              className={cn(
                "flex items-center gap-1 text-sm tabular-nums",
                down ? "text-red-600 dark:text-red-400" : "text-emerald-700 dark:text-emerald-400",
              )}
            >
              {down ? <TrendingDown className="size-4" /> : <TrendingUp className="size-4" />}
              {down ? "" : "+"}
              {formatMoney(change.delta, currency)}
              {pct !== null && ` (${formatPercent(pct, true)})`}
              <span className="text-muted-foreground"> · {rangeLabel}</span>
            </p>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2 sm:flex-col sm:items-end">
          {currencies.length > 1 && (
            <div className="flex gap-1" role="group" aria-label={t("Currency")}>
              {currencies.map((c) => (
                <Button key={c} size="sm" variant={c === currency ? "secondary" : "ghost"} onClick={() => setCurrency(c)}>
                  {c}
                </Button>
              ))}
            </div>
          )}
          <div className="flex gap-1" role="group" aria-label={t("Time range")}>
            {RANGES.map(([days, label]) => (
              <Button
                key={label}
                size="sm"
                variant={days === range ? "secondary" : "ghost"}
                onClick={() => setRange(days)}
                aria-pressed={days === range}
              >
                {label}
              </Button>
            ))}
          </div>
        </div>
      </CardHeader>
      <CardContent>
        {data.length < 2 ? (
          <p className="text-muted-foreground py-8 text-center text-sm">
            {t("History builds up from today: Jabuti saves a snapshot of your balances every day it runs.")}
          </p>
        ) : (
          <ChartContainer config={config} className="aspect-auto h-56 w-full">
            <LineChart data={data} margin={{ top: 8, right: 8, bottom: 0, left: 0 }}>
              <CartesianGrid vertical={false} strokeWidth={1} />
              <XAxis
                dataKey="date"
                tickLine={false}
                axisLine={false}
                minTickGap={48}
                tickMargin={8}
                tickFormatter={(d: string) =>
                  new Intl.DateTimeFormat(locale, {
                    day: range && range <= 90 ? "numeric" : undefined,
                    month: "short",
                    timeZone: "UTC",
                  }).format(new Date(d))
                }
              />
              <YAxis
                domain={["auto", "auto"]}
                tickLine={false}
                axisLine={false}
                width={64}
                tickFormatter={(v: number) => formatCompactMoney(v, currency)}
              />
              <ChartTooltip cursor={{ strokeWidth: 1 }} content={<PointTooltip currency={currency} />} />
              <Line
                dataKey="value"
                type="monotone"
                stroke="var(--color-value)"
                strokeWidth={2}
                strokeLinecap="round"
                strokeLinejoin="round"
                dot={false}
                // Morphing one range into another draws shapes that never existed.
                isAnimationActive={false}
                activeDot={{ r: 4, strokeWidth: 2, stroke: "var(--card)" }}
              />
            </LineChart>
          </ChartContainer>
        )}
      </CardContent>
    </Card>
  );
}
