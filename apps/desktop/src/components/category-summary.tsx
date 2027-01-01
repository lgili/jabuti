import { useEffect, useState } from "react";

import { CategoryIcon } from "@/components/category-icon";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { api, type Category, type CategoryDetail } from "@/lib/api";
import { formatMoney } from "@/lib/format";
import { locale, t } from "@/lib/i18n";
import { cn } from "@/lib/utils";

const fmt = (month: string, options: Intl.DateTimeFormatOptions) =>
  new Intl.DateTimeFormat(locale, { ...options, timeZone: "UTC" }).format(new Date(month));
const SHOWN = 6;

/**
 * A category before its transactions: the year month by month (a tap picks the month) and who
 * the money went to in the chosen one (a tap searches for them in the list below).
 */
export function CategorySummary({
  owner,
  category,
  month,
  currency,
  refresh,
  onMonth,
  onPayee,
}: {
  owner: string | null;
  category: Category;
  /** "YYYY-MM". */
  month: string;
  currency: string;
  /** Changes when a transaction did, to read the numbers again. */
  refresh: unknown;
  onMonth: (month: string) => void;
  onPayee: (words: string) => void;
}) {
  const [detail, setDetail] = useState<CategoryDetail | null>(null);
  const [all, setAll] = useState(false);

  useEffect(() => {
    let live = true;
    api
      .categoryDetail(owner, category.id, month)
      .then((d) => live && setDetail(d))
      .catch(() => live && setDetail(null));
    return () => {
      live = false;
    };
  }, [owner, category.id, month, refresh]);

  if (!detail) return null;
  const money = (v: string) => formatMoney(v, currency);
  const income = category.kind === "income";
  const bar = income ? "bg-chart-1" : "bg-chart-2";
  const at = detail.months.find((m) => m.month.startsWith(month));
  // Number() only for proportions, never for money shown.
  const top = Math.max(...detail.months.map((m) => Number(m.amount)), 1);
  const most = Math.max(...detail.payees.map((p) => Number(p.amount)), 1);
  const payees = all ? detail.payees : detail.payees.slice(0, SHOWN);

  return (
    <Card className="gap-0 py-0">
      <div className="flex items-center gap-3 px-5 pt-5">
        <CategoryIcon category={category} />
        <div className="min-w-0 flex-1">
          <h2 className="truncate font-semibold">{t(category.name)}</h2>
          <p className="text-muted-foreground text-xs first-letter:uppercase">{fmt(`${month}-01`, { month: "long", year: "numeric" })}</p>
        </div>
        {at && <p className="text-lg font-semibold tabular-nums">{money(at.amount)}</p>}
      </div>

      {detail.months.length > 1 && (
        <div className="flex h-32 items-end gap-1 px-5 pt-4" role="group" aria-label={t("{category} per month", { category: t(category.name) })}>
          {detail.months.map((m) => {
            const on = m.month.startsWith(month);
            const title = t("{month}: {amount}", { month: fmt(m.month, { month: "long", year: "numeric" }), amount: money(m.amount) });
            return (
              <button
                key={m.month}
                type="button"
                onClick={() => onMonth(m.month.slice(0, 7))}
                aria-pressed={on}
                aria-label={title}
                title={title}
                className={cn(
                  "focus-visible:ring-ring/50 flex h-full min-w-0 flex-1 flex-col items-center justify-end gap-1.5 rounded-md pb-1 outline-none focus-visible:ring-2",
                  on ? "bg-muted/60" : "opacity-55 hover:opacity-100",
                )}
              >
                <span
                  className={cn("w-full max-w-4 rounded-t-[3px]", bar)}
                  style={{ height: `${Number(m.amount) > 0 ? Math.max((Number(m.amount) / top) * 96, 2) : 0}px` }}
                />
                <span className={cn("text-[10px] leading-none", on ? "text-foreground font-medium" : "text-muted-foreground")}>
                  {fmt(m.month, { month: "short" }).replace(".", "")}
                </span>
              </button>
            );
          })}
        </div>
      )}

      {detail.payees.length > 0 && (
        <div className="mt-4 divide-y border-t">
          <h3 className="text-muted-foreground px-5 py-3 text-xs font-medium">{income ? t("Where it came from") : t("Where it went")}</h3>
          {payees.map((p) => (
            <button
              key={p.pattern ?? p.name}
              type="button"
              onClick={() => onPayee(p.pattern ?? p.name)}
              className="hover:bg-muted/50 focus-visible:ring-ring/50 block min-h-11 w-full space-y-1.5 px-5 py-2.5 text-left text-sm outline-none focus-visible:ring-2"
            >
              <span className="flex items-baseline justify-between gap-3">
                <span className="flex min-w-0 items-baseline gap-1.5">
                  <span className="truncate">{p.name.replace("|", " · ")}</span>
                  {p.count > 1 && <span className="text-muted-foreground shrink-0 tabular-nums">{p.count}×</span>}
                </span>
                <span className="shrink-0 tabular-nums">{money(p.amount)}</span>
              </span>
              <span className="bg-muted block h-1.5 overflow-hidden rounded-full" aria-hidden>
                <span className={cn("block h-full rounded-full", bar)} style={{ width: `${Math.max((Number(p.amount) / most) * 100, 2)}%` }} />
              </span>
            </button>
          ))}
          {detail.payees.length > SHOWN && !all && (
            <div className="px-5 py-2">
              <Button variant="ghost" size="sm" className="max-md:h-11" onClick={() => setAll(true)}>
                {t("Show all ({n})", { n: detail.payees.length })}
              </Button>
            </div>
          )}
        </div>
      )}
    </Card>
  );
}
