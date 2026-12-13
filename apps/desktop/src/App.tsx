import { useCallback, useEffect, useState } from "react";

import { Amount } from "@/components/amount";
import { Connections } from "@/components/connections";
import { ImportStatement } from "@/components/import-statement";
import { Investments } from "@/components/investments";
import { NetWorth } from "@/components/net-worth";
import { Rules } from "@/components/rules";
import { Spending } from "@/components/spending";
import { Transactions } from "@/components/transactions";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { type AccountKind, api, type Dashboard } from "@/lib/api";
import { formatDate, formatMoney } from "@/lib/format";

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
        <NetWorth netWorth={data.net_worth} history={data.history} changes={data.changes} />
      )}

      {data && data.holdings.length > 0 && (
        <Investments holdings={data.holdings} allocation={data.allocation} totals={data.investments_total} />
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
            <CardDescription>
              Connect a bank above, import a statement exported from your bank (OFX or CSV), or explore Jabuti
              with fake demo data.
            </CardDescription>
          </CardHeader>
          <CardContent className="flex flex-wrap items-start gap-3">
            <ImportStatement accounts={data.accounts} onImported={refresh} />
            <Button variant="outline" size="sm" onClick={loadDemo}>
              Load demo data
            </Button>
          </CardContent>
        </Card>
      )}

      {data && data.accounts.length > 0 && (
        <section className="space-y-3">
          <div className="flex items-start justify-between gap-4">
            <h2 className="text-muted-foreground pt-2 text-sm font-medium">Accounts</h2>
            <ImportStatement accounts={data.accounts} onImported={refresh} />
          </div>
          <Card className="divide-y py-0">
            {data.accounts.map((a) => {
              const bill = data.bills.find((b) => b.account_id === a.id);
              return (
                <div key={a.id} className="flex items-center justify-between gap-4 px-6 py-4">
                  <div className="min-w-0">
                    <p className="truncate font-medium">{a.name}</p>
                    <p className="text-muted-foreground text-sm">{a.institution}</p>
                  </div>
                  <div className="flex items-center gap-3">
                    <Badge variant="secondary">{KIND_LABEL[a.kind]}</Badge>
                    {bill ? (
                      <div className="text-right">
                        <p className="font-medium tabular-nums">
                          Bill {formatMoney(bill.total, a.currency)}{" "}
                          <span className="text-muted-foreground font-normal">· due {formatDate(bill.due_date)}</span>
                        </p>
                        <p className="text-muted-foreground text-xs tabular-nums">
                          {formatMoney(a.balance.replace("-", ""), a.currency)} limit used, incl. open cycle and
                          future installments
                        </p>
                      </div>
                    ) : (
                      <Amount value={a.balance} currency={a.currency} className="w-36 text-right font-medium" />
                    )}
                  </div>
                </div>
              );
            })}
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
