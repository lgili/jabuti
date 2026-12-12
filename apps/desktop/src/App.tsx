import { useCallback, useEffect, useState } from "react";

import { Amount } from "@/components/amount";
import { Connections } from "@/components/connections";
import { Rules } from "@/components/rules";
import { Spending } from "@/components/spending";
import { Transactions } from "@/components/transactions";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { type AccountKind, api, type Dashboard } from "@/lib/api";

const KIND_LABEL: Record<AccountKind, string> = {
  checking: "Checking",
  savings: "Savings",
  credit_card: "Credit card",
  investment: "Investments",
  cash: "Cash",
};

export default function App() {
  const [data, setData] = useState<Dashboard | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(() => {
    api.dashboard().then(setData).catch((e) => setError(String(e)));
  }, []);

  useEffect(refresh, [refresh]);

  const loadDemo = () => api.loadDemoData().then(refresh).catch((e) => setError(String(e)));

  return (
    <main className="mx-auto max-w-5xl space-y-8 p-8">
      <header className="flex items-baseline gap-3">
        <h1 className="text-2xl font-semibold tracking-tight">🐢 Jabuti</h1>
        <p className="text-muted-foreground text-sm">Your money, on your device.</p>
      </header>

      {error && (
        <Card className="border-red-500/50">
          <CardContent className="text-sm text-red-600 dark:text-red-400">{error}</CardContent>
        </Card>
      )}

      {data && data.accounts.length > 0 && (
        <section className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
          {Object.entries(data.net_worth).map(([currency, total]) => (
            <Card key={currency}>
              <CardHeader>
                <CardDescription>Net worth · {currency}</CardDescription>
                <CardTitle className="text-3xl">
                  <Amount value={total} currency={currency} />
                </CardTitle>
              </CardHeader>
            </Card>
          ))}
        </section>
      )}

      {data && data.accounts.length > 0 && (
        <Spending
          month={data.month}
          spending={data.spending}
          total={data.spending_total}
          budgetTotal={data.budget_total}
          categories={data.categories}
          onChanged={refresh}
        />
      )}

      {data && <Connections connections={data.connections} onChanged={refresh} />}

      {data && data.accounts.length === 0 && (
        <Card>
          <CardHeader>
            <CardTitle>No accounts yet</CardTitle>
            <CardDescription>Add a bank connection above, or explore Jabuti with fake demo data.</CardDescription>
          </CardHeader>
          <CardContent>
            <Button variant="outline" onClick={loadDemo}>
              Load demo data
            </Button>
          </CardContent>
        </Card>
      )}

      {data && data.accounts.length > 0 && (
        <section className="space-y-3">
          <h2 className="text-muted-foreground text-sm font-medium">Accounts</h2>
          <Card className="divide-y py-0">
            {data.accounts.map((a) => (
              <div key={a.id} className="flex items-center justify-between gap-4 px-6 py-4">
                <div className="min-w-0">
                  <p className="truncate font-medium">{a.name}</p>
                  <p className="text-muted-foreground text-sm">{a.institution}</p>
                </div>
                <div className="flex items-center gap-3">
                  <Badge variant="secondary">{KIND_LABEL[a.kind]}</Badge>
                  <Amount value={a.balance} currency={a.currency} className="w-36 text-right font-medium" />
                </div>
              </div>
            ))}
          </Card>
        </section>
      )}

      {data && (
        <Transactions
          transactions={data.transactions}
          accounts={data.accounts}
          categories={data.categories}
          onChanged={refresh}
          onError={setError}
        />
      )}

      {data && <Rules rules={data.rules} categories={data.categories} onChanged={refresh} />}
    </main>
  );
}
