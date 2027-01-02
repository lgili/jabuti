import { useState } from "react";

import { Badge } from "@/components/ui/badge";
import { Card, CardContent, CardDescription, CardHeader } from "@/components/ui/card";
import { AllInReais } from "@/components/abroad";
import type { AssetClass, ClassTotal, Converted, Holding } from "@/lib/api";
import { formatFullDate, formatMoney, formatPercent, isNegative } from "@/lib/format";
import { locale, t } from "@/lib/i18n";

export const CLASS_LABEL: Record<AssetClass, string> = {
  stock: t("Stocks"),
  reit: t("Real estate funds (FII)"),
  etf: t("ETFs"),
  fixed_income: t("Fixed income"),
  treasury: "Tesouro Direto",
  fund: t("Funds"),
  pension: t("Pension (PGBL/VGBL)"),
  crypto: t("Crypto"),
  other: t("Other"),
};

const LIST_LIMIT = 12;

function Gain({ h }: { h: Holding }) {
  if (!h.gain || !h.cost) return <span className="text-muted-foreground">—</span>;
  const down = isNegative(h.gain);
  // Percent is display-only; the gain itself comes exact from Rust.
  const pct = (Number(h.gain) / Number(h.cost)) * 100;
  return (
    <span className={down ? "text-red-600 dark:text-red-400" : "text-emerald-700 dark:text-emerald-400"}>
      {down ? "" : "+"}
      {formatMoney(h.gain, h.currency)} ({formatPercent(pct, true)})
    </span>
  );
}

export function Investments({
  holdings,
  allocation,
  totals,
  converted,
}: {
  holdings: Holding[];
  allocation: ClassTotal[];
  totals: Record<string, string>;
  converted?: Converted | null;
}) {
  const currencies = Object.keys(totals);
  const [currency, setCurrency] = useState(currencies.includes("BRL") ? "BRL" : currencies[0]);
  const [showAll, setShowAll] = useState(false);
  if (!currency || !totals[currency]) return null;

  const classes = allocation.filter((c) => c.currency === currency);
  const total = Number(totals[currency]); // proportions only
  const rows = holdings.filter((h) => h.currency === currency);
  const shown = showAll ? rows : rows.slice(0, LIST_LIMIT);

  return (
    <Card>
      <CardHeader className="flex flex-row flex-wrap items-start justify-between gap-4">
        <div className="space-y-1">
          <CardDescription>{t("Investments")}</CardDescription>
          <p className="text-4xl font-semibold tracking-tight tabular-nums">{formatMoney(totals[currency], currency)}</p>
          <p className="text-muted-foreground text-sm">
            {t("{n} positions", { n: rows.length })}
          </p>
          {converted && <AllInReais amount={converted.investments} rates={converted.rates} />}
        </div>
        {currencies.length > 1 && (
          <div className="flex gap-1">
            {currencies.map((c) => (
              <button
                key={c}
                type="button"
                onClick={() => setCurrency(c)}
                className={`rounded-md px-3 py-1.5 text-sm ${c === currency ? "bg-muted font-medium" : "text-muted-foreground"}`}
              >
                {c}
              </button>
            ))}
          </div>
        )}
      </CardHeader>
      <CardContent className="space-y-6">
        <div className="space-y-2">
          {classes.map((c) => {
            const share = total > 0 ? (Number(c.value) / total) * 100 : 0;
            return (
              <div key={c.class} className="grid grid-cols-[minmax(0,1fr)_auto_3rem] items-center gap-3 text-sm sm:grid-cols-[12rem_1fr_7rem_3.5rem]">
                <span>{CLASS_LABEL[c.class]}</span>
                <div className="bg-muted hidden h-2 rounded-full sm:block">
                  <div className="h-2 rounded-full bg-[var(--chart-1)]" style={{ width: `${share}%` }} />
                </div>
                <span className="text-right tabular-nums">{formatMoney(c.value, currency)}</span>
                <span className="text-muted-foreground text-right tabular-nums">{formatPercent(share)}</span>
              </div>
            );
          })}
        </div>
        <div className="divide-y rounded-lg border">
          {shown.map((h) => (
            <div key={h.id} className="flex items-center justify-between gap-4 px-4 py-3 text-sm">
              <div className="min-w-0">
                <p className="truncate font-medium">
                  {h.code && <span className="mr-2 font-mono">{h.code}</span>}
                  {h.name !== h.code && h.name}
                </p>
                <p className="text-muted-foreground text-xs">
                  {h.quantity &&
                    (h.class === "crypto"
                      ? Number(h.quantity).toLocaleString(locale, { maximumFractionDigits: 10 })
                      : t("{n} units", { n: Number(h.quantity).toLocaleString(locale) }))}
                  {h.quantity && h.due_date && " · "}
                  {h.due_date && t("matures {date}", { date: formatFullDate(h.due_date) })}
                </p>
              </div>
              <div className="flex shrink-0 items-center gap-4">
                <Badge variant="secondary" className="hidden sm:inline-flex">
                  {CLASS_LABEL[h.class]}
                </Badge>
                <div className="text-right sm:w-48">
                  <p className="font-medium tabular-nums">{formatMoney(h.value, h.currency)}</p>
                  <p className="text-xs tabular-nums">
                    <Gain h={h} />
                  </p>
                </div>
              </div>
            </div>
          ))}
          {rows.length > LIST_LIMIT && (
            <button
              type="button"
              onClick={() => setShowAll((v) => !v)}
              className="text-muted-foreground w-full px-4 py-3 text-left text-sm hover:underline"
            >
              {showAll ? t("Show fewer") : t("Show all {n} positions", { n: rows.length })}
            </button>
          )}
        </div>
      </CardContent>
    </Card>
  );
}
