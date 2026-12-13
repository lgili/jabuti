import type { CardOutlook as Outlook } from "@/lib/api";
import { formatDate, formatMonth, formatMoney } from "@/lib/format";
import { t } from "@/lib/i18n";

/** A card's recent bills (bars) and the installments already booked for coming months. */
export function CardOutlook({ outlook, currency }: { outlook: Outlook; currency: string }) {
  // Bar heights are proportions only; every amount shown comes from Rust as a string.
  const max = Math.max(...outlook.bills.map((b) => Number(b.total)), 1);
  return (
    <div className="grid gap-6 px-6 pb-5 sm:grid-cols-2">
      {outlook.bills.length > 1 && (
        <div>
          <p className="text-muted-foreground mb-2 text-xs font-medium">{t("Last {n} bills", { n: outlook.bills.length })}</p>
          <div className="flex h-24 items-end gap-0.5" role="list" aria-label={t("Bills by due date")}>
            {outlook.bills.map((b) => (
              <div
                key={b.due_date}
                role="listitem"
                title={`${formatDate(b.due_date)}: ${formatMoney(b.total, currency)}`}
                aria-label={`${formatDate(b.due_date)}: ${formatMoney(b.total, currency)}`}
                className="group relative flex h-full flex-1 items-end"
              >
                <div
                  className="w-full rounded-t-[4px] bg-[var(--chart-1)] opacity-80 group-hover:opacity-100"
                  style={{ height: `${Math.max((Number(b.total) / max) * 100, 2)}%` }}
                />
              </div>
            ))}
          </div>
          <div className="text-muted-foreground mt-1 flex justify-between text-xs">
            <span>{formatMonth(outlook.bills[0].due_date)}</span>
            <span>{formatMonth(outlook.bills[outlook.bills.length - 1].due_date)}</span>
          </div>
        </div>
      )}
      {outlook.upcoming.length > 0 && (
        <div>
          <p className="text-muted-foreground mb-2 text-xs font-medium">
            {t("Installments already booked")} · {formatMoney(outlook.upcoming_total, currency)}
          </p>
          <ul className="space-y-1 text-sm">
            {outlook.upcoming.slice(0, 6).map((m) => (
              <li key={m.month} className="flex justify-between gap-4">
                <span className="text-muted-foreground">{formatMonth(m.month)}</span>
                <span className="tabular-nums">{formatMoney(m.total, currency)}</span>
              </li>
            ))}
            {outlook.upcoming.length > 6 && (
              <li className="text-muted-foreground text-xs">{t("and {n} more months", { n: outlook.upcoming.length - 6 })}</li>
            )}
          </ul>
        </div>
      )}
    </div>
  );
}
