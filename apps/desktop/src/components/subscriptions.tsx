import { TrendingUp } from "lucide-react";
import { useState } from "react";

import { Badge } from "@/components/ui/badge";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import type { Account, Recurring } from "@/lib/api";
import { formatDate, formatMoney } from "@/lib/format";
import { t, tName } from "@/lib/i18n";

const SHOWN = 8;

/** Subscriptions and bills found in the history, with price rises called out. */
export function Subscriptions({
  recurring,
  totals,
  accounts,
}: {
  recurring: Recurring[];
  totals: Record<string, string>;
  accounts: Account[];
}) {
  const [all, setAll] = useState(false);
  const account = new Map(accounts.map((a) => [a.id, tName(a.name)]));
  const rises = recurring.filter((r) => r.previous_amount);
  const shown = all ? recurring : recurring.slice(0, SHOWN);

  return (
    <Card className="gap-0 py-0">
      <CardHeader className="py-5">
        <CardTitle>{t("Subscriptions & bills")}</CardTitle>
        <CardDescription>
          {Object.entries(totals)
            .map(([currency, total]) => t("{amount}/month", { amount: formatMoney(total, currency) }))
            .join(" + ")}{" "}
          {t("in {n} charges that repeat", { n: recurring.length })}
          {rises.length > 0 && ` · ${t("{n} got more expensive", { n: rises.length })}`}
        </CardDescription>
      </CardHeader>
      <CardContent className="divide-y border-t px-0">
        {shown.map((r) => {
          // A ratio for display only; the amounts themselves come from Rust.
          const rise = r.previous_amount ? Math.round((Number(r.amount) / Number(r.previous_amount) - 1) * 100) : 0;
          return (
            <div key={`${r.account_id}:${r.name}:${r.amount}`} className="flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3 sm:flex-nowrap sm:px-6">
              <div className="min-w-0 flex-1">
                <p className="truncate text-sm font-medium">{r.name}</p>
                <p className="text-muted-foreground truncate text-xs">
                  {account.get(r.account_id)} · {t("next around {date}", { date: formatDate(r.next_date) })}
                </p>
              </div>
              <div className="flex items-center gap-2 max-sm:order-2 max-sm:basis-full sm:contents">
              {r.previous_amount && (
                <Badge variant="outline" className="text-amber-700 dark:text-amber-400">
                  <TrendingUp /> +{rise}% ({t("was {amount}", { amount: formatMoney(r.previous_amount, r.currency) })})
                </Badge>
              )}
              <Badge variant="secondary">{r.period === "monthly" ? t("Monthly") : t("Yearly")}</Badge>
              </div>
              <span className="text-right text-sm font-medium whitespace-nowrap tabular-nums max-sm:order-1 sm:w-28">
                {formatMoney(r.amount, r.currency)}
              </span>
            </div>
          );
        })}
        {recurring.length > SHOWN && (
          <button
            type="button"
            className="text-muted-foreground w-full px-6 py-3 text-left text-sm hover:underline"
            onClick={() => setAll((v) => !v)}
          >
            {all ? t("Show fewer") : t("Show all {n}", { n: recurring.length })}
          </button>
        )}
      </CardContent>
    </Card>
  );
}
