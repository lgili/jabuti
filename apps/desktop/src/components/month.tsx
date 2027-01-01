import { ChevronLeft, ChevronRight } from "lucide-react";
import { type ReactNode, useState } from "react";

import { CategoryIcon } from "@/components/category-icon";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import type { Category, MonthSummary, Pace, TransactionFilter } from "@/lib/api";
import { formatMoney, isNegative } from "@/lib/format";
import { locale, t } from "@/lib/i18n";
import { cn } from "@/lib/utils";

const fmt = (month: string, options: Intl.DateTimeFormatOptions) =>
  new Intl.DateTimeFormat(locale, { ...options, timeZone: "UTC" }).format(new Date(month));
const unsigned = (amount: string) => amount.replace("-", "");

function Tile({ label, dot, value, className, children }: { label: string; dot?: string; value: ReactNode; className?: string; children?: ReactNode }) {
  return (
    <div className={cn("min-w-0 space-y-1", className)}>
      <p className="text-muted-foreground flex items-center gap-1.5 text-xs">
        {dot && <span className={cn("size-2 shrink-0 rounded-full", dot)} aria-hidden />}
        {label}
      </p>
      <p className="truncate text-lg font-semibold tabular-nums sm:text-xl">{value}</p>
      {children && <p className="text-muted-foreground text-xs tabular-nums">{children}</p>}
    </div>
  );
}

/** One category of the month: tapping it opens its transactions. */
function Line({ category, name, amount, share, bar, note, warn, onOpen }: { category?: Category; name: string; amount: string; share: number; bar: string; note?: string; warn?: boolean; onOpen: () => void }) {
  return (
    <button
      type="button"
      onClick={onOpen}
      className="hover:bg-muted/50 focus-visible:ring-ring/50 flex w-full items-center gap-3 px-5 py-3 text-left text-sm outline-none focus-visible:ring-2"
    >
      <CategoryIcon category={category} />
      <span className="min-w-0 flex-1 space-y-1.5">
        <span className="flex items-baseline justify-between gap-3">
          <span className="truncate font-medium">{name}</span>
          <span className="shrink-0 tabular-nums">{amount}</span>
        </span>
        <span className="bg-muted block h-1.5 overflow-hidden rounded-full" aria-hidden>
          <span className={cn("block h-full rounded-full", bar)} style={{ width: `${Math.max(share * 100, 2)}%` }} />
        </span>
        {note && <span className={cn("block text-xs tabular-nums", warn ? "text-amber-700 dark:text-amber-400" : "text-muted-foreground")}>{note}</span>}
      </span>
      <ChevronRight className="text-muted-foreground size-4 shrink-0" aria-hidden />
    </button>
  );
}

/** What came in, what went out and what was left in a month, with the last 12 to pick from. */
export function Month({ months, pace, currency, categories, onOpen }: { months: MonthSummary[]; pace: Pace | null; currency: string; categories: Category[]; onOpen: (filter: TransactionFilter) => void }) {
  const [at, setAt] = useState(months.length - 1);
  const i = Math.min(at, months.length - 1);
  const m = months[i];
  const category = new Map(categories.map((c) => [c.id, c]));
  const money = (v: string) => formatMoney(v, currency);
  // The month still running: its totals aren't final, so it isn't compared with a whole one.
  const running = i === months.length - 1;
  const name = fmt(m.month, { month: "long", year: "numeric" });
  const before = i > 0 ? fmt(months[i - 1].month, { month: "long" }) : "";
  const change = (delta: string | null) =>
    delta === null || running || Number(delta) === 0
      ? undefined
      : isNegative(delta)
        ? t("{amount} less than in {month}", { amount: money(unsigned(delta)), month: before })
        : t("{amount} more than in {month}", { amount: money(delta), month: before });
  // Number() only for proportions, never for money shown.
  const top = Math.max(...months.flatMap((x) => [Number(x.income), Number(x.spending)]), 1);
  const height = (v: string) => `${Number(v) > 0 ? Math.max((Number(v) / top) * 112, 2) : 0}px`;
  const open = (id: string | null) => onOpen({ category: id ?? "none", month: m.month.slice(0, 7) });
  const label = (id: string | null) => (id ? t(category.get(id)?.name ?? "Uncategorized") : t("Uncategorized"));
  const most = Math.max(...m.categories.map((c) => Number(c.amount)), 1);
  const mostIn = Math.max(...m.sources.map((c) => Number(c.amount)), 1);

  return (
    <div className="space-y-6">
      <Card className="gap-5 py-5">
        <CardContent className="space-y-5 px-5">
          <div className="flex items-center justify-between gap-2">
            <Button variant="ghost" size="icon" className="size-11" disabled={i === 0} onClick={() => setAt(i - 1)} aria-label={t("Previous month")}>
              <ChevronLeft className="size-5" />
            </Button>
            <div className="min-w-0 text-center" aria-live="polite">
              <h2 className="truncate font-semibold first-letter:uppercase">{name}</h2>
              {running && <p className="text-muted-foreground text-xs">{t("so far")}</p>}
            </div>
            <Button variant="ghost" size="icon" className="size-11" disabled={running} onClick={() => setAt(i + 1)} aria-label={t("Next month")}>
              <ChevronRight className="size-5" />
            </Button>
          </div>

          <div className="grid grid-cols-2 gap-x-4 gap-y-4 sm:grid-cols-3">
            <Tile label={t("Came in")} dot="bg-chart-1" value={money(m.income)}>
              {change(m.income_change)}
            </Tile>
            <Tile label={t("Went out")} dot="bg-chart-2" value={money(m.spending)}>
              {change(m.spending_change)}
            </Tile>
            <Tile
              className="border-border max-sm:col-span-2 max-sm:border-t max-sm:pt-4"
              label={isNegative(m.left) ? t("Short") : t("Left over")}
              value={<span className={isNegative(m.left) ? "text-red-600 dark:text-red-400" : "text-positive"}>{money(unsigned(m.left))}</span>}
            />
          </div>

          {running && pace && (
            <div className="border-border space-y-1 border-t pt-4 text-sm">
              <p className="tabular-nums">
                {(() => {
                  // Number() only to pick the wording; within a tenth of the usual is "about the same".
                  const by = { day: pace.day, usual: money(pace.usual) };
                  if (Math.abs(Number(pace.over)) <= Number(pace.usual) * 0.1)
                    return t("By day {day} you have usually spent {usual}. This month is about the same.", by);
                  const amount = money(unsigned(pace.over));
                  return !isNegative(pace.over)
                    ? t("By day {day} you have usually spent {usual}. This month: {amount} more.", { ...by, amount })
                    : t("By day {day} you have usually spent {usual}. This month: {amount} less.", { ...by, amount });
                })()}
              </p>
              <p className="text-muted-foreground tabular-nums">
                {isNegative(pace.forecast_left)
                  ? t("If the rest of the month goes as usual, it ends {amount} short ({income} in, {spending} out).", {
                      amount: money(unsigned(pace.forecast_left)),
                      income: money(pace.forecast_income),
                      spending: money(pace.forecast_spending),
                    })
                  : t("If the rest of the month goes as usual, it ends with {amount} left over ({income} in, {spending} out).", {
                      amount: money(pace.forecast_left),
                      income: money(pace.forecast_income),
                      spending: money(pace.forecast_spending),
                    })}
              </p>
            </div>
          )}

          <div className="flex h-36 items-end gap-1" role="group" aria-label={t("Income and spending per month")}>
            {months.map((x, j) => {
              const title = t("{month}: {income} in, {spending} out", {
                month: fmt(x.month, { month: "long", year: "numeric" }),
                income: money(x.income),
                spending: money(x.spending),
              });
              return (
                <button
                  key={x.month}
                  type="button"
                  onClick={() => setAt(j)}
                  aria-pressed={j === i}
                  aria-label={title}
                  title={title}
                  className={cn(
                    "group focus-visible:ring-ring/50 flex h-full min-w-0 flex-1 flex-col items-center justify-end gap-1.5 rounded-md pb-1 outline-none focus-visible:ring-2",
                    j === i ? "bg-muted/60" : "opacity-55 hover:opacity-100",
                  )}
                >
                  <span className="flex w-full items-end justify-center gap-0.5">
                    <span className="bg-chart-1 w-full max-w-3 rounded-t-[3px]" style={{ height: height(x.income) }} />
                    <span className="bg-chart-2 w-full max-w-3 rounded-t-[3px]" style={{ height: height(x.spending) }} />
                  </span>
                  <span className={cn("text-[10px] leading-none", j === i ? "text-foreground font-medium" : "text-muted-foreground")}>
                    {fmt(x.month, { month: "short" }).replace(".", "")}
                  </span>
                </button>
              );
            })}
          </div>
        </CardContent>
      </Card>

      <div className="grid gap-6 lg:grid-cols-2">
        <Card className="gap-0 py-0">
          <div className="flex items-baseline justify-between gap-3 px-5 py-4">
            <h2 className="font-semibold">{t("Where it went")}</h2>
            <span className="text-muted-foreground text-sm tabular-nums">{money(m.spending)}</span>
          </div>
          {m.categories.length === 0 ? (
            <p className="text-muted-foreground px-5 pb-5 text-sm">{t("Nothing went out this month.")}</p>
          ) : (
            <div className="divide-y border-t">
              {m.categories.map((c) => {
                // Within a tenth of the usual is noise; "below" says nothing while the month runs.
                const far = c.over !== null && Math.abs(Number(c.over)) > Number(c.usual) * 0.1;
                const above = far && Number(c.over) > 0;
                const note =
                  c.over === null || !far || (running && !above)
                    ? undefined
                    : above
                      ? t("{amount} above usual", { amount: money(c.over) })
                      : t("{amount} below usual", { amount: money(unsigned(c.over)) });
                return (
                  <Line
                    key={c.category_id ?? "none"}
                    category={c.category_id ? category.get(c.category_id) : undefined}
                    name={label(c.category_id)}
                    amount={money(c.amount)}
                    share={Number(c.amount) / most}
                    bar="bg-chart-2"
                    note={note}
                    warn={above}
                    onOpen={() => open(c.category_id)}
                  />
                );
              })}
            </div>
          )}
          {m.categories.some((c) => c.usual !== null) && (
            <p className="text-muted-foreground border-t px-5 py-3 text-xs">{t("Usual is the average of the three months before.")}</p>
          )}
        </Card>

        <Card className="gap-0 self-start py-0">
          <div className="flex items-baseline justify-between gap-3 px-5 py-4">
            <h2 className="font-semibold">{t("Where it came from")}</h2>
            <span className="text-muted-foreground text-sm tabular-nums">{money(m.income)}</span>
          </div>
          {m.sources.length === 0 ? (
            <p className="text-muted-foreground px-5 pb-5 text-sm">{t("Nothing came in this month.")}</p>
          ) : (
            <div className="divide-y border-t">
              {m.sources.map((c) => (
                <Line
                  key={c.category_id ?? "none"}
                  category={c.category_id ? category.get(c.category_id) : undefined}
                  name={label(c.category_id)}
                  amount={money(c.amount)}
                  share={Number(c.amount) / mostIn}
                  bar="bg-chart-1"
                  onOpen={() => open(c.category_id)}
                />
              ))}
            </div>
          )}
        </Card>
      </div>
    </div>
  );
}
