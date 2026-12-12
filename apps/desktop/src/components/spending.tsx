import { Amount } from "@/components/amount";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import type { Category, CategoryTotal } from "@/lib/api";
import { formatMoney } from "@/lib/format";

export function Spending({
  month,
  spending,
  total,
  categories,
}: {
  month: string;
  spending: CategoryTotal[];
  total: Record<string, string>;
  categories: Category[];
}) {
  if (spending.length === 0) return null;
  const name = new Map(categories.map((c) => [c.id, c.name]));
  const monthName = new Intl.DateTimeFormat(undefined, { month: "long", timeZone: "UTC" }).format(new Date(month));
  const currencies = [...new Set(spending.map((s) => s.currency))];

  return (
    <Card>
      <CardHeader>
        <CardDescription>Spending · {monthName}</CardDescription>
        <CardTitle className="flex flex-wrap gap-x-6 text-2xl tabular-nums">
          {Object.entries(total).map(([cur, value]) => (
            <span key={cur}>{formatMoney(value, cur)}</span>
          ))}
        </CardTitle>
      </CardHeader>
      <CardContent className="space-y-3">
        {currencies.map((cur) => {
          const rows = spending.filter((s) => s.currency === cur);
          // Bar widths only: Number() is fine for proportions, never for money.
          const max = Math.max(...rows.map((s) => Number(s.spent)));
          return rows.map((s) => (
            <div key={`${cur}-${s.category_id}`} className="grid grid-cols-[10rem_1fr_7rem] items-center gap-3 text-sm">
              <span className={s.category_id ? "truncate" : "text-muted-foreground truncate"}>
                {s.category_id ? name.get(s.category_id) : "Uncategorized"}
              </span>
              <div className="bg-muted h-2 overflow-hidden rounded-full">
                <div
                  className={s.category_id ? "bg-primary h-full rounded-full" : "bg-muted-foreground/40 h-full rounded-full"}
                  style={{ width: `${(Number(s.spent) / max) * 100}%` }}
                />
              </div>
              <Amount value={s.spent} currency={cur} className="text-right font-medium" />
            </div>
          ));
        })}
      </CardContent>
    </Card>
  );
}
