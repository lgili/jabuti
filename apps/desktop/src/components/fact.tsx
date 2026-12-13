import { Sparkles } from "lucide-react";

import { Card, CardContent } from "@/components/ui/card";
import type { Fact as FactData } from "@/lib/api";
import { formatMoney } from "@/lib/format";

/** The one thing worth reading first. Percentages are display ratios; amounts come from Rust. */
export function Fact({ fact }: { fact: FactData }) {
  let text: string;
  if (fact.kind === "price_rise") {
    const pct = Math.round((Number(fact.to) / Number(fact.from) - 1) * 100);
    text = `${fact.name} got more expensive: ${formatMoney(fact.from, fact.currency)} → ${formatMoney(fact.to, fact.currency)} (+${pct}%).`;
  } else {
    const pct = Math.round((Number(fact.spent) / Number(fact.last) - 1) * 100);
    const compare = pct === 0 ? "about the same as" : `${Math.abs(pct)}% ${pct > 0 ? "more" : "less"} than`;
    text = `You've spent ${formatMoney(fact.spent, fact.currency)} so far this month, ${compare} by this day last month.`;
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
