import { ArrowRight, ChevronLeft, ChevronRight } from "lucide-react";
import { type ReactNode, useState } from "react";

import { CategoryIcon } from "@/components/category-icon";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import type { Category, MonthSummary, Pace, PersonMonths, TransactionFilter, YearSummary } from "@/lib/api";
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
export function Line({ category, name, amount, share, bar, note, warn, onOpen }: { category?: Category; name: string; amount: string; share: number; bar: string; note?: string; warn?: boolean; onOpen: () => void }) {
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

function Totals({ m, money, inNote, outNote }: { m: Pick<MonthSummary, "income" | "spending" | "left">; money: (v: string) => string; inNote?: ReactNode; outNote?: ReactNode }) {
  return (
    <div className="grid grid-cols-2 gap-x-4 gap-y-4 sm:grid-cols-3">
      <Tile label={t("Came in")} dot="bg-chart-1" value={money(m.income)}>
        {inNote}
      </Tile>
      <Tile label={t("Went out")} dot="bg-chart-2" value={money(m.spending)}>
        {outNote}
      </Tile>
      <Tile
        className="border-border max-sm:col-span-2 max-sm:border-t max-sm:pt-4"
        label={isNegative(m.left) ? t("Short") : t("Left over")}
        value={<span className={isNegative(m.left) ? "text-red-600 dark:text-red-400" : "text-positive"}>{money(unsigned(m.left))}</span>}
      />
    </div>
  );
}

/** The running month against the usual by today's day, and where it ends if the rest goes as usual. */
function PaceNote({ pace, money }: { pace: Pace; money: (v: string) => string }) {
  // Number() only to pick the wording; within a tenth of the usual is "about the same".
  const by = { day: pace.day, usual: money(pace.usual) };
  const amount = money(unsigned(pace.over));
  return (
    <div className="space-y-1 text-sm">
      <p className="tabular-nums">
        {Math.abs(Number(pace.over)) <= Number(pace.usual) * 0.1
          ? t("By day {day} you have usually spent {usual}. This month is about the same.", by)
          : !isNegative(pace.over)
            ? t("By day {day} you have usually spent {usual}. This month: {amount} more.", { ...by, amount })
            : t("By day {day} you have usually spent {usual}. This month: {amount} less.", { ...by, amount })}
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
  );
}

/** A total of the running month against what the whole month is expected to reach. */
function Progress({ label, dot, bar, value, share, note }: { label: string; dot: string; bar: string; value: string; /** 0 to 1 of what is expected. */ share?: number; note?: ReactNode }) {
  return (
    <div className="min-w-0 space-y-1.5">
      <p className="text-muted-foreground flex items-center gap-1.5 text-xs">
        <span className={cn("size-2 shrink-0 rounded-full", dot)} aria-hidden />
        {label}
      </p>
      <p className="truncate text-lg font-semibold tabular-nums sm:text-xl">{value}</p>
      {share !== undefined && (
        <div className="bg-muted h-1.5 overflow-hidden rounded-full" aria-hidden>
          <div className={cn("h-full rounded-full", bar)} style={{ width: `${Math.min(share, 1) * 100}%` }} />
        </div>
      )}
      {note && <p className="text-muted-foreground text-xs tabular-nums">{note}</p>}
    </div>
  );
}

/**
 * The running month on the Home page, in numbers: what went out and came in so far against
 * what the month is expected to reach, where it ends, and the categories that weighed most.
 * The Month page has the rest.
 */
export function MonthNow({
  months,
  pace,
  rest,
  budget,
  currency,
  categories,
  onOpen,
  onMonth,
}: {
  months: MonthSummary[];
  pace: Pace | null;
  /** What is still expected to go out: the fixed bills to come, and what is left for the rest. */
  rest?: { fixed: string; free: string; per_day: string } | null;
  /** The month's total budget: shown when there is no history to expect from. */
  budget?: string;
  currency: string;
  categories: Category[];
  onOpen: (filter: TransactionFilter) => void;
  onMonth: () => void;
}) {
  const m = months[months.length - 1];
  const category = new Map(categories.map((c) => [c.id, c]));
  const money = (v: string) => formatMoney(v, currency);
  const top = m.categories.slice(0, 4);
  const most = Math.max(...top.map((c) => Number(c.amount)), 1); // proportions only
  // Number() only for the bars' proportions.
  const share = (v: string, of: string) => (Number(of) > 0 ? Number(v) / Number(of) : 0);

  return (
    <Card className="gap-0 py-0">
      <div className="flex items-center justify-between gap-3 px-5 py-3">
        <h2 className="min-w-0 truncate font-semibold first-letter:uppercase">{fmt(m.month, { month: "long" })}</h2>
        <Button variant="ghost" size="sm" className="text-muted-foreground -mr-2 shrink-0 max-md:h-11" onClick={onMonth}>
          {t("Month")} <ArrowRight />
        </Button>
      </div>
      <div className="xl:grid xl:grid-cols-[3fr_2fr]">
        <div className="space-y-4 px-5 pb-5">
          <div className="grid grid-cols-2 gap-4">
            <Progress
              label={t("Went out")}
              dot="bg-chart-2"
              bar="bg-chart-2"
              value={money(m.spending)}
              share={pace ? share(m.spending, pace.forecast_spending) : budget ? share(m.spending, budget) : undefined}
              note={
                pace
                  ? t("of {amount} expected", { amount: money(pace.forecast_spending) })
                  : budget && t("of {amount} budgeted", { amount: money(budget) })
              }
            />
            <Progress
              label={t("Came in")}
              dot="bg-chart-1"
              bar="bg-chart-1"
              value={money(m.income)}
              share={pace ? share(m.income, pace.forecast_income) : undefined}
              note={pace && t("of {amount} expected", { amount: money(pace.forecast_income) })}
            />
          </div>
          {rest && (
            <dl className="border-border grid grid-cols-2 gap-4 border-t pt-3">
              {[
                [t("Fixed bills still to come"), rest.fixed, ""],
                [t("Free until the month ends"), rest.free, Number(rest.free) > 0 ? t("{amount} a day", { amount: money(rest.per_day) }) : ""],
              ].map(([label, value, note]) => (
                <div key={label} className="min-w-0">
                  <dt className="text-muted-foreground text-xs">{label}</dt>
                  <dd className="truncate font-semibold tabular-nums">{money(value)}</dd>
                  {note && <dd className="text-muted-foreground truncate text-xs tabular-nums">{note}</dd>}
                </div>
              ))}
            </dl>
          )}
          {pace ? (
            <div className="border-border space-y-1 border-t pt-3">
              <p className="flex items-baseline justify-between gap-3 text-sm">
                <span>{isNegative(pace.forecast_left) ? t("Expected to end short by") : t("Expected to be left over")}</span>
                <span className={cn("shrink-0 font-semibold tabular-nums", isNegative(pace.forecast_left) ? "text-red-600 dark:text-red-400" : "text-positive")}>
                  {money(unsigned(pace.forecast_left))}
                </span>
              </p>
              <p className="text-muted-foreground text-xs">{t("Expected from the three months before.")}</p>
            </div>
          ) : (
            <p className="border-border flex items-baseline justify-between gap-3 border-t pt-3 text-sm">
              <span>{isNegative(m.left) ? t("Short") : t("Left over")}</span>
              <span className={cn("shrink-0 font-semibold tabular-nums", isNegative(m.left) ? "text-red-600 dark:text-red-400" : "text-positive")}>
                {money(unsigned(m.left))}
              </span>
            </p>
          )}
        </div>
        {top.length > 0 && (
          <div className="divide-y border-t xl:border-t-0 xl:border-l">
            {top.map((c) => {
              // Only "above usual" is said: "below" says nothing while the month runs.
              const above = c.over !== null && Number(c.over) > Number(c.usual) * 0.1;
              return (
                <Line
                  key={c.category_id ?? "none"}
                  category={c.category_id ? category.get(c.category_id) : undefined}
                  name={c.category_id ? t(category.get(c.category_id)?.name ?? "Uncategorized") : t("Uncategorized")}
                  amount={money(c.amount)}
                  share={Number(c.amount) / most}
                  bar="bg-chart-2"
                  note={above && c.over !== null ? t("{amount} above usual", { amount: money(c.over) }) : undefined}
                  warn={above}
                  onOpen={() => onOpen({ category: c.category_id ?? "none", month: m.month.slice(0, 7) })}
                />
              );
            })}
          </div>
        )}
      </div>
    </Card>
  );
}

/** What came in, what went out and what was left in a month, with the last 12 to pick from. */
export function Month({ months, pace, year, people = [], currency, categories, onOpen }: { months: MonthSummary[]; pace: Pace | null; year?: YearSummary | null; people?: PersonMonths[]; currency: string; categories: Category[]; onOpen: (filter: TransactionFilter) => void }) {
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
  // Who the month's money belongs to: one row per person with anything in it.
  const shares = people.flatMap((p) => p.months.filter((x) => x.month === m.month).map((x) => ({ owner: p.owner, ...x })));
  const mostOut = Math.max(...shares.map((x) => Number(x.spending)), 1);
  const [wholeYear, setWholeYear] = useState(false);
  const yearLines = year ? (wholeYear ? year.categories : year.categories.slice(0, 8)) : [];
  const mostYear = Math.max(...yearLines.map((c) => Number(c.amount)), 1);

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

          <Totals m={m} money={money} inNote={change(m.income_change)} outNote={change(m.spending_change)} />

          {running && pace && (
            <div className="border-border border-t pt-4">
              <PaceNote pace={pace} money={money} />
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

      {shares.length > 1 && (
        <Card className="gap-0 py-0">
          <h2 className="px-5 py-4 font-semibold">{t("Per person")}</h2>
          <div className="divide-y border-t">
            {shares.map((x) => (
              <div key={x.owner ?? ""} className="space-y-1.5 px-5 py-3 text-sm">
                <p className="flex items-baseline justify-between gap-3">
                  <span className="truncate font-medium">{x.owner ?? t("Shared")}</span>
                  <span className="shrink-0 tabular-nums">{money(x.spending)}</span>
                </p>
                <span className="bg-muted block h-1.5 overflow-hidden rounded-full" aria-hidden>
                  <span className="bg-chart-2 block h-full rounded-full" style={{ width: `${Math.max((Number(x.spending) / mostOut) * 100, 2)}%` }} />
                </span>
                <p className="text-muted-foreground text-xs tabular-nums">
                  {t("Came in")}: {money(x.income)}
                </p>
              </div>
            ))}
          </div>
        </Card>
      )}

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

      {year && (
        <Card className="gap-0 py-0">
          <div className="space-y-4 px-5 py-4">
            <h2 className="font-semibold">{t("The last {n} months", { n: year.months })}</h2>
            <Totals m={year} money={money} />
          </div>
          <div className="divide-y border-t">
            {yearLines.map((c) => (
              <Line
                key={c.category_id ?? "none"}
                category={c.category_id ? category.get(c.category_id) : undefined}
                name={label(c.category_id)}
                amount={money(c.amount)}
                share={Number(c.amount) / mostYear}
                bar="bg-chart-2"
                note={t("{amount} a month", { amount: money(c.monthly) })}
                onOpen={() => onOpen({ category: c.category_id ?? "none" })}
              />
            ))}
            {year.categories.length > 8 && !wholeYear && (
              <div className="px-5 py-2">
                <Button variant="ghost" size="sm" className="max-md:h-11" onClick={() => setWholeYear(true)}>
                  {t("Show all ({n})", { n: year.categories.length })}
                </Button>
              </div>
            )}
          </div>
        </Card>
      )}
    </div>
  );
}
