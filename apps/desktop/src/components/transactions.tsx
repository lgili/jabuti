import { Fragment, useState } from "react";

import { Amount } from "@/components/amount";
import { RuleOffer } from "@/components/rule-offer";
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
  const [offer, setOffer] = useState<{ id: string; categoryId: string } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  if (transactions.length === 0) return null;
  const accountName = new Map(accounts.map((a) => [a.id, `${a.institution} · ${a.name}`]));

  const setCategory = (t: Transaction, categoryId: string | null) =>
    api
      .setCategory(t.id, categoryId)
      .then(() => {
        setNotice(null);
        setOffer(categoryId ? { id: t.id, categoryId } : null);
        onChanged();
      })
      .catch((e) => onError(String(e)));

  return (
    <section className="space-y-3">
      <h2 className="text-muted-foreground text-sm font-medium">Recent transactions</h2>
      {notice && <p className="text-muted-foreground text-sm">{notice}</p>}
      <Card className="divide-y py-0">
        {transactions.map((t) => {
          const offered = offer?.id === t.id ? categories.find((c) => c.id === offer.categoryId) : undefined;
          return (
          <Fragment key={t.id}>
          <div className="flex items-center gap-4 px-6 py-3">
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
          {offered && (
            <RuleOffer
              description={t.description}
              category={offered}
              onDone={(message) => {
                setOffer(null);
                setNotice(message);
                if (message) onChanged();
              }}
            />
          )}
          </Fragment>
          );
        })}
      </Card>
    </section>
  );
}
