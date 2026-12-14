import { BadgeCheck, Plus, X } from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";

import { Button } from "@/components/ui/button";
import { FLAG } from "@/components/screener";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { api, type ContributionPlan, type PlanLine, type ScreenerRow } from "@/lib/api";
import { formatMoney } from "@/lib/format";
import { locale, t } from "@/lib/i18n";
import { cn } from "@/lib/utils";

const RAW = { autoCapitalize: "off", autoCorrect: "off", spellCheck: false } as const;
const pct = (f: string) => new Intl.NumberFormat(locale, { style: "percent", maximumFractionDigits: 1 }).format(Number(f));
const qty = (q: string) => new Intl.NumberFormat(locale).format(Number(q));
const brl = (v: string) => formatMoney(v, "BRL");

type Row = { ticker: string; weight: string };

/** Starting point when there are no targets yet: today's mix in whole percents summing to 100. */
function fromHoldings(lines: PlanLine[]): Row[] {
  const rows = lines.map((l) => ({ ticker: l.ticker, weight: Math.round(Number(l.weight) * 100) }));
  const off = 100 - rows.reduce((s, r) => s + r.weight, 0);
  if (rows.length) rows[0].weight += off;
  return rows.filter((r) => r.weight > 0).map((r) => ({ ticker: r.ticker, weight: String(r.weight) }));
}

const percentOf = (w: string) => Number(w.replace(",", "."));

function TargetsForm({ initial, onSave, onCancel }: { initial: Row[]; onSave: (rows: Row[]) => void; onCancel: () => void }) {
  const [rows, setRows] = useState<Row[]>(initial.length ? initial : [{ ticker: "", weight: "" }]);
  const total = rows.reduce((s, r) => s + (percentOf(r.weight) || 0), 0);
  const tickers = rows.map((r) => r.ticker.trim().toUpperCase());
  const problem = tickers.some((x) => !/^[A-Z0-9]{4,12}$/.test(x))
    ? t("Each line needs a ticker like BOVA11.")
    : new Set(tickers).size !== tickers.length
      ? t("A ticker is listed twice.")
      : rows.some((r) => !(percentOf(r.weight) > 0))
        ? t("Give each asset a share above 0%.")
        : Math.abs(total - 100) > 0.01
          ? t("The shares add up to {total}%; they need to add up to 100%.", { total: Math.round(total * 10) / 10 })
          : null;
  const set = (i: number, patch: Partial<Row>) => setRows(rows.map((r, j) => (j === i ? { ...r, ...patch } : r)));
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!problem) onSave(rows.map((r) => ({ ticker: r.ticker.trim().toUpperCase(), weight: String(percentOf(r.weight)) })));
  };
  return (
    <form onSubmit={submit} className="space-y-3">
      {rows.map((r, i) => (
        <div key={i} className="flex items-center gap-2">
          <Input
            value={r.ticker}
            onChange={(e) => set(i, { ticker: e.target.value.toUpperCase() })}
            placeholder="BOVA11"
            aria-label={t("Ticker")}
            className="h-9 w-32 font-mono"
            {...RAW}
          />
          <div className="relative">
            <Input
              value={r.weight}
              onChange={(e) => set(i, { weight: e.target.value })}
              inputMode="decimal"
              aria-label={t("Share of the portfolio")}
              className="h-9 w-24 pr-7 text-right tabular-nums"
              {...RAW}
            />
            <span className="text-muted-foreground pointer-events-none absolute top-1/2 right-2.5 -translate-y-1/2 text-sm">%</span>
          </div>
          <Button
            type="button"
            variant="ghost"
            size="icon"
            aria-label={t("Remove {ticker}", { ticker: r.ticker || "" })}
            onClick={() => setRows(rows.filter((_, j) => j !== i))}
          >
            <X />
          </Button>
        </div>
      ))}
      <Button type="button" variant="outline" size="sm" onClick={() => setRows([...rows, { ticker: "", weight: "" }])}>
        <Plus /> {t("Add asset")}
      </Button>
      <p className={cn("text-sm", problem ? "text-amber-600 dark:text-amber-400" : "text-muted-foreground")}>
        {problem ?? t("Total: 100%")}
      </p>
      <div className="flex gap-2">
        <Button type="submit" disabled={!!problem}>
          {t("Save targets")}
        </Button>
        <Button type="button" variant="ghost" onClick={onCancel}>
          {t("Cancel")}
        </Button>
      </div>
    </form>
  );
}

/** The screener's verdict on a stock line: its score, the conviction mark and any red flag. */
function Score({ r }: { r: ScreenerRow | undefined }) {
  if (!r) return <span className="text-muted-foreground">—</span>;
  return (
    <span className="inline-flex flex-col items-end gap-0.5">
      <span className="flex items-center gap-1 tabular-nums" title={t("Scores above {n}% of the list", { n: Math.round(r.percentile) })}>
        {r.conviction && <BadgeCheck className="size-3.5 text-emerald-600 dark:text-emerald-400" role="img" aria-label={t("High conviction")} />}
        {Math.round(r.percentile)}
      </span>
      {r.flags.map((f) => (
        <span key={f.key} className="text-xs text-red-600 dark:text-red-400">
          {FLAG[f.key][0]}
        </span>
      ))}
    </span>
  );
}

function PlanTable({ plan, split, scores }: { plan: ContributionPlan; split: boolean; scores: Map<string, ScreenerRow> }) {
  const scored = plan.lines.some((l) => scores.has(l.ticker));
  return (
    <div className="overflow-x-auto">
      <table className="w-full text-sm">
        <thead className="text-muted-foreground text-xs">
          <tr className="border-b">
            <th className="py-2 text-left font-normal">{t("Asset")}</th>
            <th className="py-2 text-right font-normal">{t("Now")}</th>
            <th className="py-2 text-right font-normal">{t("Target")}</th>
            {scored && <th className="py-2 text-right font-normal">{t("Screener score")}</th>}
            {split && <th className="py-2 text-right font-normal">{t("Buy")}</th>}
            {split && <th className="hidden py-2 text-right font-normal sm:table-cell">{t("After")}</th>}
          </tr>
        </thead>
        <tbody>
          {plan.lines.map((l) => {
            const target = Number(l.target) > 0;
            return (
              <tr key={l.ticker} className="border-b last:border-0">
                <td className="py-2 font-mono font-medium">{l.ticker}</td>
                <td className="py-2 text-right tabular-nums">{pct(l.weight)}</td>
                <td className="text-muted-foreground py-2 text-right tabular-nums">{target ? pct(l.target) : "—"}</td>
                {scored && (
                  <td className="py-2 text-right">
                    <Score r={scores.get(l.ticker)} />
                  </td>
                )}
                {split && (
                  <td className="py-2 text-right tabular-nums">
                    {Number(l.quantity) > 0 ? (
                      <>
                        <div className="font-medium">{brl(l.buy)}</div>
                        <div className="text-muted-foreground text-xs">
                          {qty(l.quantity)} × {brl(l.price ?? "0")}
                        </div>
                      </>
                    ) : target && l.price === null ? (
                      <span className="text-muted-foreground text-xs">{t("no price on B3")}</span>
                    ) : (
                      <span className="text-muted-foreground">—</span>
                    )}
                  </td>
                )}
                {split && <td className="hidden py-2 text-right tabular-nums sm:table-cell">{pct(l.weight_after)}</td>}
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

/** "I have R$ X this month: what do I buy?" towards the person's own target mix. */
export function Contribution({ owner, version }: { owner: string | null; version: unknown }) {
  const [plan, setPlan] = useState<ContributionPlan | null>(null);
  const [amount, setAmount] = useState("");
  const [split, setSplit] = useState(false);
  const [editing, setEditing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [scores, setScores] = useState(new Map<string, ScreenerRow>());

  const load = (value: string) =>
    api
      .contributionPlan(owner, value)
      .then((p) => {
        setPlan(p);
        setSplit(value.trim() !== "");
        setError(null);
      })
      .catch((e) => setError(t(String(e))));

  useEffect(() => {
    setSplit(false);
    load("");
  }, [owner, version]);
  // The screener's scores for the stocks, if its data was downloaded; nothing otherwise.
  useEffect(() => {
    api
      .screener()
      .then((s) => setScores(new Map([...s.rows, ...s.funds].flatMap((r) => r.tickers.map((c) => [c, r] as const)))))
      .catch(() => {});
  }, []);

  if (!plan || plan.lines.length === 0) return null; // nothing on the exchange yet
  const targets = plan.lines.filter((l) => Number(l.target) > 0);
  const current: Row[] = targets.length
    ? targets.map((l) => ({ ticker: l.ticker, weight: String(Math.round(Number(l.target) * 1000) / 10) }))
    : fromHoldings(plan.lines);

  const save = (rows: Row[]) =>
    api
      .setTargets(owner, rows)
      .then(() => {
        setEditing(false);
        return load(split ? amount : "");
      })
      .catch((e) => setError(t(String(e))));

  const submit = (e: FormEvent) => {
    e.preventDefault();
    load(amount);
  };

  return (
    <Card>
      <CardHeader className="flex flex-row items-start justify-between gap-4">
        <div className="space-y-1.5">
          <CardTitle>{t("Monthly contribution")}</CardTitle>
          <CardDescription>
            {t(
              "Type how much you'll invest: it goes to what is below your target mix, in whole shares, the furthest behind first. Nothing is sold.",
            )}
          </CardDescription>
        </div>
        {!editing && targets.length > 0 && (
          <Button variant="outline" size="sm" onClick={() => setEditing(true)}>
            {t("Edit targets")}
          </Button>
        )}
      </CardHeader>
      <CardContent className="space-y-4">
        {editing ? (
          <TargetsForm initial={current} onSave={save} onCancel={() => setEditing(false)} />
        ) : targets.length === 0 ? (
          <div className="space-y-3">
            <p className="text-muted-foreground text-sm">
              {t("Set the mix you want, e.g. BOVA11 50%, HGLG11 30%, IVVB11 20%. It starts from what you hold today.")}
            </p>
            <Button onClick={() => setEditing(true)}>{t("Set targets")}</Button>
          </div>
        ) : (
          <>
            <form onSubmit={submit} className="flex items-center gap-2">
              <Input
                value={amount}
                onChange={(e) => setAmount(e.target.value)}
                placeholder={t("Amount, e.g. 2.000")}
                inputMode="decimal"
                aria-label={t("Amount to invest")}
                className="h-9 w-44"
                {...RAW}
              />
              <Button type="submit">{t("Split")}</Button>
            </form>
            <PlanTable plan={plan} split={split} scores={scores} />
            {split && (
              <p className="text-muted-foreground text-sm">
                {t("Buying {invested}; {leftover} left over, not enough for one more share of what is below target.", {
                  invested: brl(plan.invested),
                  leftover: brl(plan.leftover),
                })}
              </p>
            )}
          </>
        )}
        {error && <p className="text-destructive text-sm">{error}</p>}
      </CardContent>
    </Card>
  );
}
