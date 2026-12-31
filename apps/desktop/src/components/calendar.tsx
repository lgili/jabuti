import { Coins, CreditCard, Landmark, Receipt, Repeat, TriangleAlert } from "lucide-react";

import { Amount } from "@/components/amount";
import { Card } from "@/components/ui/card";
import type { Account, BalanceProjection, CalendarEvent } from "@/lib/api";
import { formatMoney, monthName } from "@/lib/format";
import { locale, t, tName } from "@/lib/i18n";
import { cn } from "@/lib/utils";

const ICON = { bill: CreditCard, recurring: Repeat, income: Coins, installment: Landmark, tax: Receipt } as const;

/** "Hoje", "Amanhã" or "seg., 22 de dez.". */
function dayLabel(iso: string): string {
  const today = new Date().toLocaleDateString("en-CA");
  const tomorrow = new Date(Date.now() + 86_400_000).toLocaleDateString("en-CA");
  if (iso === today) return t("Today");
  if (iso === tomorrow) return t("Tomorrow");
  return new Intl.DateTimeFormat(locale, { weekday: "short", day: "numeric", month: "short", timeZone: "UTC" }).format(
    new Date(iso),
  );
}

function EventRow({ event, accounts }: { event: CalendarEvent; accounts: Account[] }) {
  const Icon = ICON[event.kind];
  const account = accounts.find((a) => a.id === event.account_id);
  const name =
    event.kind === "bill"
      ? t("{card} bill", { card: tName(event.name) })
      : event.kind === "tax"
        ? t("DARF on {month}'s sales", { month: monthName(event.name) })
        : event.name;
  const notes = [
    account && event.kind !== "bill" && tName(account.name),
    event.kind === "installment" && t("loan installment"),
    event.kind === "tax" && t("code 6015, paid at your bank"),
    event.on_card && t("paid with the card bill"),
    event.estimated && t("expected, from past payments"),
  ].filter(Boolean);
  return (
    <div className="flex items-center gap-3 py-2.5">
      <span
        className={cn(
          "flex size-8 shrink-0 items-center justify-center rounded-full",
          event.kind === "income" ? "bg-positive/15 text-positive" : "bg-accent text-primary",
        )}
      >
        <Icon className="size-4" aria-hidden />
      </span>
      <div className="min-w-0 flex-1">
        <p className="truncate text-sm font-medium">{name}</p>
        {notes.length > 0 && <p className="text-muted-foreground truncate text-xs">{notes.join(" · ")}</p>}
      </div>
      <Amount
        value={event.amount}
        currency={event.currency}
        className={cn("text-sm font-medium", (event.on_card || event.estimated) && "text-muted-foreground")}
      />
    </div>
  );
}

/** The next weeks, grouped by day. `limit` cuts the list (Home shows a few). */
export function Agenda({
  events,
  accounts,
  limit,
  balance = {},
}: {
  events: CalendarEvent[];
  accounts: Account[];
  limit?: number;
  /** Shows what's left in the bank at the end of each day. */
  balance?: Record<string, BalanceProjection>;
}) {
  const shown = limit ? events.slice(0, limit) : events;
  const days = [...new Set(shown.map((e) => e.date))];
  if (shown.length === 0)
    return <p className="text-muted-foreground py-2 text-sm">{t("Nothing due in the next 30 days.")}</p>;
  return (
    <div className="space-y-3">
      {days.map((day) => (
        <section key={day}>
          <div className="text-muted-foreground flex items-baseline justify-between gap-3 text-xs">
            <h3 className="font-medium first-letter:uppercase">{dayLabel(day)}</h3>
            <p className="tabular-nums">
              {Object.entries(balance)
                .filter(([, p]) => p.days[day] !== undefined)
                .map(([cur, p]) => t("balance {amount}", { amount: formatMoney(p.days[day], cur) }))
                .join(" · ")}
            </p>
          </div>
          <div className="divide-y">
            {shown
              .filter((e) => e.date === day)
              .map((e, i) => (
                <EventRow key={`${e.kind}:${e.name}:${i}`} event={e} accounts={accounts} />
              ))}
          </div>
        </section>
      ))}
    </div>
  );
}

export function Calendar({
  events,
  totals,
  accounts,
  balance,
}: {
  events: CalendarEvent[];
  totals: Record<string, { out: string; income: string }>;
  accounts: Account[];
  balance: Record<string, BalanceProjection>;
}) {
  return (
    <div className="space-y-4">
      <div className="grid gap-3 sm:grid-cols-2">
        {Object.entries(totals).map(([cur, total]) => (
          <div key={cur} className="contents">
            <Card className="gap-1 px-5 py-4">
              <p className="text-muted-foreground text-sm">{t("Going out")}</p>
              <p className="text-xl font-semibold tabular-nums">{formatMoney(total.out, cur)}</p>
            </Card>
            <Card className="gap-1 px-5 py-4">
              <p className="text-muted-foreground text-sm">{t("Expected income")}</p>
              <p className="text-positive text-xl font-semibold tabular-nums">{formatMoney(total.income, cur)}</p>
            </Card>
          </div>
        ))}
      </div>
      {Object.entries(balance).map(([cur, p]) => (
        <Card key={cur} className="gap-3 px-5 py-4">
          <p className="text-muted-foreground text-sm">{t("Money in the bank")}</p>
          <dl className="grid gap-3 sm:grid-cols-3">
            {[
              [t("Today"), p.start],
              [t("Lowest, {date}", { date: dayLabel(p.lowest_date).toLowerCase() }), p.lowest],
              [t("After all of this"), p.end],
            ].map(([label, value]) => (
              <div key={label}>
                <dt className="text-muted-foreground text-xs">{label}</dt>
                <dd className="text-lg font-semibold tabular-nums">{formatMoney(value, cur)}</dd>
              </div>
            ))}
          </dl>
          {p.negative_from && (
            <p className="flex items-start gap-2 text-sm">
              <TriangleAlert className="mt-0.5 size-4 shrink-0 text-amber-600" aria-hidden />
              {p.start.startsWith("-")
                ? t("The balance is already below zero.")
                : t("Runs out {date}: {amount} short of what's due.", {
                    date: dayLabel(p.negative_from).toLowerCase(),
                    amount: formatMoney(p.days[p.negative_from].replace("-", ""), cur),
                  })}
            </p>
          )}
        </Card>
      ))}
      <Card className="px-5 py-4">
        <Agenda events={events} accounts={accounts} balance={balance} />
      </Card>
      <p className="text-muted-foreground text-xs">
        {t(
          "Card bills, loan installments, DARFs, charges that repeat and income that repeats (a salary, a pension), both found in your history, and investment income paid every month or every quarter. Charges on a card are paid with its bill, so they're not added twice. Expected income repeats the last amount paid. The money in the bank is what's in checking, savings and cash today, less what's due and plus the income paid into those accounts; a dividend that stays at the broker isn't added.",
        )}
      </p>
    </div>
  );
}
