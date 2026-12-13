import { Sparkles } from "lucide-react";

import { Card, CardContent } from "@/components/ui/card";
import type { Fact as FactData } from "@/lib/api";
import { formatMoney } from "@/lib/format";
import { t } from "@/lib/i18n";

/** The one thing worth reading first. Percentages are display ratios; amounts come from Rust. */
export function Fact({ fact }: { fact: FactData }) {
  let text: string;
  if (fact.kind === "price_rise") {
    const pct = Math.round((Number(fact.to) / Number(fact.from) - 1) * 100);
    text = t("{name} got more expensive: {from} → {to} (+{pct}%).", {
      name: fact.name,
      from: formatMoney(fact.from, fact.currency),
      to: formatMoney(fact.to, fact.currency),
      pct,
    });
  } else {
    const pct = Math.round((Number(fact.spent) / Number(fact.last) - 1) * 100);
    const spent = formatMoney(fact.spent, fact.currency);
    text =
      pct === 0
        ? t("You've spent {spent} so far this month, about the same as by this day last month.", { spent })
        : t(
            pct > 0
              ? "You've spent {spent} so far this month, {pct}% more than by this day last month."
              : "You've spent {spent} so far this month, {pct}% less than by this day last month.",
            { spent, pct: Math.abs(pct) },
          );
  }
  return (
    <Card className="py-4">
      <CardContent className="flex items-center gap-3 text-sm">
        <Sparkles className="text-muted-foreground size-4 shrink-0" />
        <p>{text}</p>
      </CardContent>
    </Card>
  );
}
