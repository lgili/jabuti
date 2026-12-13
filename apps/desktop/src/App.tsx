import { Eye, EyeOff } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";

import { Accounts } from "@/components/accounts";
import { Fact } from "@/components/fact";
import { HouseholdSwitch } from "@/components/household-switch";
import { MoneyFlow } from "@/components/money-flow";
import { Subscriptions } from "@/components/subscriptions";
import { YourData } from "@/components/your-data";
import { Connections, needsAttention } from "@/components/connections";
import { ImportStatement } from "@/components/import-statement";
import { Investments } from "@/components/investments";
import { NetWorth } from "@/components/net-worth";
import { Rules } from "@/components/rules";
import { Spending } from "@/components/spending";
import { Transactions } from "@/components/transactions";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { api, type Dashboard } from "@/lib/api";
import { privacy } from "@/lib/format";
import { lang, setLang, t } from "@/lib/i18n";

export default function App() {
  const [data, setData] = useState<Dashboard | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [owner, setOwner] = useState<string | null>(null);
  // Re-renders everything when toggled; formatMoney reads the flag.
  const [hidden, setHidden] = useState(privacy.get());

  // Only the newest request may paint: switching people quickly must not show stale totals.
  const latest = useRef(0);
  const refresh = useCallback(() => {
    const n = ++latest.current;
    api
      .dashboard(owner)
      .then((d) => n === latest.current && setData(d))
      .catch((e) => setError(String(e)));
  }, [owner]);

  useEffect(refresh, [refresh]);

  const loadDemo = () => api.loadDemoData().then(refresh).catch((e) => setError(String(e)));

  return (
    <main className="mx-auto max-w-5xl space-y-8 p-8">
      <header className="flex items-baseline gap-3">
        <h1 className="text-2xl font-semibold tracking-tight">🐢 Jabuti</h1>
        <p className="text-muted-foreground text-sm">{t("Your money, on your device.")}</p>
        <div className="ml-auto flex items-center gap-2">
          {data && data.people.length >= 2 && (
            <HouseholdSwitch people={data.people} value={owner} onChange={setOwner} />
          )}
          <Button
            size="icon"
            variant="ghost"
            aria-pressed={hidden}
            aria-label={hidden ? t("Show amounts") : t("Hide amounts")}
            title={hidden ? t("Show amounts") : t("Hide amounts (privacy mode)")}
            onClick={() => {
              privacy.set(!hidden);
              setHidden(!hidden);
            }}
          >
            {hidden ? <EyeOff /> : <Eye />}
          </Button>
          <Button
            size="sm"
            variant="ghost"
            className="w-10"
            title={lang === "pt" ? "Switch to English" : "Mudar para português"}
            onClick={() => setLang(lang === "pt" ? "en" : "pt")}
          >
            {lang === "pt" ? "EN" : "PT"}
          </Button>
        </div>
      </header>

      {error && (
        <Card className="border-red-500/50">
          <CardContent className="text-sm text-red-600 dark:text-red-400">{error}</CardContent>
        </Card>
      )}

      {data?.fact && <Fact fact={data.fact} />}

      {data && data.accounts.length > 0 && (
        <NetWorth
          netWorth={data.net_worth}
          history={data.history}
          changes={data.changes}
          stale={data.connections.filter(needsAttention).map((c) => `${c.institution ?? t("a bank")} (${c.owner})`)}
        />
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

      {data?.flows && <MoneyFlow flows={data.flows} month={data.flows_month} categories={data.categories} />}

      {data && data.recurring.length > 0 && (
        <Subscriptions recurring={data.recurring} totals={data.recurring_total} accounts={data.accounts} />
      )}

      {data && <Connections connections={data.connections} onChanged={refresh} />}

      {data && owner === null && data.accounts.length === 0 && data.hidden_accounts.length === 0 && (
        <Card>
          <CardHeader>
            <CardTitle>{t("No accounts yet")}</CardTitle>
            <CardDescription>
              {t(
                "Connect a bank above, import a statement exported from your bank (OFX or CSV), or explore Jabuti with fake demo data.",
              )}
            </CardDescription>
          </CardHeader>
          <CardContent className="flex flex-wrap items-start gap-3">
            <ImportStatement accounts={data.accounts} onImported={refresh} />
            <Button variant="outline" size="sm" onClick={loadDemo}>
              {t("Load demo data")}
            </Button>
          </CardContent>
        </Card>
      )}

      {data && (data.accounts.length > 0 || data.hidden_accounts.length > 0) && (
        <section className="space-y-3">
          <div className="flex items-start justify-between gap-4">
            <h2 className="text-muted-foreground pt-2 text-sm font-medium">{t("Accounts")}</h2>
            <ImportStatement accounts={data.accounts} onImported={refresh} />
          </div>
          <Accounts
            accounts={data.accounts}
            hidden={data.hidden_accounts}
            bills={data.bills}
            cards={data.cards}
            owners={data.owners}
            people={data.people}
            onChanged={refresh}
          />
        </section>
      )}

      {data && (
        <Transactions
          accounts={data.accounts}
          categories={data.categories}
          owner={owner}
          onChanged={refresh}
          onError={setError}
        />
      )}

      {data && <Rules rules={data.rules} categories={data.categories} onChanged={refresh} />}

      {data && (data.accounts.length > 0 || data.hidden_accounts.length > 0) && <YourData />}
    </main>
  );
}
