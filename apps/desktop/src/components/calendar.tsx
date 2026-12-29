import { Coins, CreditCard, Landmark, Receipt, Repeat } from "lucide-react";

import { Amount } from "@/components/amount";
import { Card } from "@/components/ui/card";
import type { Account, CalendarEvent } from "@/lib/api";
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
export function Agenda({ events, accounts, limit }: { events: CalendarEvent[]; accounts: Account[]; limit?: number }) {
  const shown = limit ? events.slice(0, limit) : events;
  const days = [...new Set(shown.map((e) => e.date))];
  if (shown.length === 0)
    return <p className="text-muted-foreground py-2 text-sm">{t("Nothing due in the next 30 days.")}</p>;
  return (
    <div className="space-y-3">
      {days.map((day) => (
        <section key={day}>
          <h3 className="text-muted-foreground text-xs font-medium first-letter:uppercase">{dayLabel(day)}</h3>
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
}: {
  events: CalendarEvent[];
  totals: Record<string, { out: string; income: string }>;
  accounts: Account[];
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
      <Card className="px-5 py-4">
        <Agenda events={events} accounts={accounts} />
      </Card>
      <p className="text-muted-foreground text-xs">
        {t(
          "Card bills, loan installments, DARFs, charges that repeat and income that repeats (a salary, a pension), both found in your history, and investment income paid every month. Charges on a card are paid with its bill, so they're not added twice. Expected income repeats the last amount paid.",
        )}
      </p>
    </div>
  );
}
