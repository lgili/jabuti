import { Amount } from "@/components/amount";
import { CategorySelect } from "@/components/category-select";
import { Badge } from "@/components/ui/badge";
import { Card } from "@/components/ui/card";
import { type Account, api, type Category, type Transaction } from "@/lib/api";
import { formatDate } from "@/lib/format";

export function Transactions({
  transactions,
  accounts,
  categories,
  onChanged,
  onError,
}: {
  transactions: Transaction[];
  accounts: Account[];
  categories: Category[];
  onChanged: () => void;
  onError: (e: string) => void;
}) {
  if (transactions.length === 0) return null;
  const accountName = new Map(accounts.map((a) => [a.id, `${a.institution} · ${a.name}`]));

  const setCategory = (t: Transaction, categoryId: string | null) =>
    api
      .setCategory(t.id, categoryId)
      .then(onChanged)
      .catch((e) => onError(String(e)));

  return (
    <section className="space-y-3">
      <h2 className="text-muted-foreground text-sm font-medium">Recent transactions</h2>
      <Card className="divide-y py-0">
        {transactions.map((t) => (
          <div key={t.id} className="flex items-center gap-4 px-6 py-3">
            <span className="text-muted-foreground w-14 shrink-0 text-sm tabular-nums">{formatDate(t.date)}</span>
            <div className="min-w-0 flex-1">
              <p className="truncate text-sm font-medium">{t.description}</p>
              <p className="text-muted-foreground truncate text-xs">{accountName.get(t.account_id)}</p>
            </div>
            {t.pending && <Badge variant="outline">Pending</Badge>}
            <CategorySelect
              categories={categories}
              value={t.category_id}
              onChange={(id) => setCategory(t, id)}
              allowNone
            />
            <Amount value={t.amount} currency={t.currency} className="w-32 text-right text-sm font-medium" />
          </div>
        ))}
      </Card>
    </section>
  );
}
