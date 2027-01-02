import { ChartColumn, Monitor, Moon, Repeat, Sun, TrendingUp } from "lucide-react";
import { type ReactNode, useState } from "react";

import { Accounts } from "@/components/accounts";
import { B3Import } from "@/components/b3-import";
import { Contribution } from "@/components/contribution";
import { Filing } from "@/components/filing";
import { Connections } from "@/components/connections";
import { ImportStatement } from "@/components/import-statement";
import { Investments } from "@/components/investments";
import { NetWorth } from "@/components/net-worth";
import { Rules } from "@/components/rules";
import type { Page } from "@/components/shell";
import { PageHeader } from "@/components/shell";
import { Spending } from "@/components/spending";
import { Subscriptions } from "@/components/subscriptions";
import { InvestmentAlerts, InvestmentInsights, type SetPaid, useInvestmentReport } from "@/components/tax-report";
import { Crypto } from "@/components/crypto";
import { Transactions } from "@/components/transactions";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Devices } from "@/components/devices";
import { Goals } from "@/components/goals";
import { Loans } from "@/components/loans";
import { Calendar } from "@/components/calendar";
import { mainCurrency } from "@/pages/overview";
import { About } from "@/components/update";
import { YourData } from "@/components/your-data";
import { Month } from "@/components/month";
import { AbroadQuotes } from "@/components/abroad";
import { api, type Dashboard, type TransactionFilter } from "@/lib/api";
import { lang, setLang, t } from "@/lib/i18n";
import { alertsOn, notifyNew, scheduled, setAlertsOn } from "@/lib/alerts";
import { formatDate } from "@/lib/format";
import { isPhone, isWeb } from "@/lib/platform";
import { getTheme, setTheme, type ThemePref } from "@/lib/theme";

function Empty({ icon: Icon, title, children }: { icon: typeof Repeat; title: string; children: ReactNode }) {
  return (
    <Card className="items-center gap-3 px-6 py-14 text-center">
      <span className="bg-accent text-primary flex size-11 items-center justify-center rounded-full">
        <Icon className="size-5" aria-hidden />
      </span>
      <h2 className="font-semibold">{title}</h2>
      <p className="text-muted-foreground max-w-md text-sm">{children}</p>
    </Card>
  );
}

interface Props {
  data: Dashboard;
  owner: string | null;
  onChanged: () => void;
  onError: (e: string) => void;
  onNavigate: (p: Page) => void;
}

export function MonthPage({ data, onOpen }: Props & { onOpen: (filter: TransactionFilter) => void }) {
  return (
    <div className="space-y-6">
      <PageHeader title={t("Month")} description={t("What came in, what went out and what was left, month by month.")} />
      {data.months.length === 0 ? (
        <Empty icon={ChartColumn} title={t("No transactions yet.")}>
          {t("Connect a bank or import a statement and each month shows here.")}
        </Empty>
      ) : (
        <Month months={data.months} pace={data.pace} year={data.year} people={data.by_person} currency={data.currency} categories={data.categories} onOpen={onOpen} />
      )}
    </div>
  );
}

export function TransactionsPage({ data, owner, onChanged, onError, initial }: Props & { initial?: TransactionFilter }) {
  // "Uncategorized" on the Month page opens straight into filing.
  const [filing, setFiling] = useState(initial?.category === "none");
  return (
    <div className="space-y-6">
      <PageHeader title={t("Transactions")} description={t("Everything that came in and went out, newest first.")} />
      {/* Opened on a category or a card's bill: its summary comes first, not what is left to file. */}
      {(filing || (!initial?.category && !initial?.open_bill)) && <Filing owner={owner} categories={data.categories} open={filing} onOpen={setFiling} onChanged={onChanged} onError={onError} />}
      {!filing && (
        <Transactions accounts={data.accounts} categories={data.categories} owner={owner} currency={data.currency} onChanged={onChanged} onError={onError} initial={initial} />
      )}
    </div>
  );
}

export function BudgetPage({ data, onChanged }: Props) {
  return (
    <div className="space-y-6">
      <PageHeader title={t("Budget")} description={t("What you spent this month in each category, against the limits you set.")} />
      <Spending
        month={data.month}
        spending={data.spending}
        total={data.spending_total}
        budgetTotal={data.budget_total}
        tagSpending={data.tag_spending}
        tags={data.tags}
        categories={data.categories}
        onChanged={onChanged}
      />
    </div>
  );
}

export function GoalsPage({ data, onChanged, onError }: Props) {
  return (
    <div className="space-y-6">
      <PageHeader
        title={t("Goals")}
        description={t("What you're saving for, how far along you are, and how much a month gets you there.")}
      />
      <Goals
        goals={data.goals}
        accounts={data.accounts}
        avgSpending={data.avg_spending}
        currency={mainCurrency(data.net_worth)}
        onChanged={onChanged}
        onError={onError}
      />
    </div>
  );
}

export function CalendarPage({ data }: Props) {
  return (
    <div className="space-y-6">
      <PageHeader title={t("Calendar")} description={t("What's due and what's coming in over the next 30 days.")} />
      <Calendar
        events={data.calendar}
        totals={data.calendar_total}
        accounts={data.accounts}
        balance={data.calendar_balance}
      />
    </div>
  );
}

export function SubscriptionsPage({ data }: Props) {
  return (
    <div className="space-y-6">
      <PageHeader
        title={t("Subscriptions")}
        description={t("Charges that repeat every month or year, found in your history. Price rises are flagged.")}
      />
      {data.recurring.length > 0 ? (
        <Subscriptions recurring={data.recurring} totals={data.recurring_total} accounts={data.accounts} />
      ) : (
        <Empty icon={Repeat} title={t("No subscriptions found yet")}>
          {t("Jabuti spots them once the same charge shows up for three months in a row (or two years).")}
        </Empty>
      )}
    </div>
  );
}

export function InvestmentsPage({ data, owner, onChanged, onError }: Props) {
  const { report, setYear } = useInvestmentReport(owner, data);
  const setPaid: SetPaid = (account, year, month, paid) =>
    api
      .setDarfPaid(account, year, month, paid)
      .then(onChanged)
      .catch((err) => onError(String(err)));
  const removeNote = (id: string) =>
    api
      .deleteBrokerNote(id)
      .then(onChanged)
      .catch((err) => onError(String(err)));
  return (
    <div className="space-y-6">
      <PageHeader
        title={t("Investments")}
        description={t("Positions from your institutions and your B3 statements, at the exchange's latest close.")}
        actions={!isPhone && <B3Import people={data.people} owner={owner} onImported={onChanged} />}
      />
      <InvestmentAlerts report={report} onPaid={setPaid} />
      {data.holdings.length > 0 ? (
        <Investments
          holdings={data.holdings}
          allocation={data.allocation}
          totals={data.investments_total}
          converted={data.converted}
        />
      ) : (
        <Empty icon={TrendingUp} title={t("No investments yet")}>
          {t(
            "Import your statements from the B3 investor area (Extratos → Negociação and Movimentação → download in Excel) to see positions, returns, the month's DARF and what the tax return asks for. Or connect the institution through Meu Pluggy.",
          )}
        </Empty>
      )}
      {report?.abroad && <AbroadQuotes onChanged={onChanged} />}
      <Crypto
        holdings={data.holdings}
        accounts={data.accounts}
        people={data.people}
        owner={owner}
        onChanged={onChanged}
      />
      <Contribution owner={owner} version={data} />
      <InvestmentInsights report={report} owner={owner} onYear={setYear} onPaid={setPaid} onRemoveNote={removeNote} />
    </div>
  );
}

export function AccountsPage({ data, owner, onChanged, onError }: Props) {
  const visible = data.accounts.length > 0 || data.hidden_accounts.length > 0;
  return (
    <div className="space-y-6">
      <PageHeader
        title={t("Accounts")}
        description={t("Your banks, cards and balances.")}
        actions={!isPhone && <ImportStatement accounts={data.accounts} onImported={onChanged} />}
      />
      {data.accounts.length > 0 && (
        <NetWorth
          netWorth={data.net_worth}
          history={data.history}
          changes={data.changes}
          debt={data.debt_total}
          converted={data.converted}
        />
      )}
      <Connections connections={data.connections} repeats={data.repeats} onChanged={onChanged} />
      {visible && (
        <Accounts
          accounts={data.accounts}
          hidden={data.hidden_accounts}
          bills={data.bills}
          cards={data.cards}
          owners={data.owners}
          people={data.people}
          onChanged={onChanged}
        />
      )}
      {visible && (
        <Loans
          loans={data.loans}
          people={data.people}
          owner={owner}
          currency={mainCurrency(data.net_worth)}
          onChanged={onChanged}
          onError={onError}
        />
      )}
    </div>
  );
}

function Choice<T extends string>({ value, options, onChange, label }: { value: T; options: [T, string, ReactNode?][]; onChange: (v: T) => void; label: string }) {
  return (
    <div className="bg-muted inline-flex rounded-lg p-1" role="group" aria-label={label}>
      {options.map(([v, text, icon]) => (
        <Button
          key={v}
          size="sm"
          variant="ghost"
          aria-pressed={value === v}
          className={value === v ? "bg-card hover:bg-card shadow-sm" : "text-muted-foreground"}
          onClick={() => onChange(v)}
        >
          {icon}
          {text}
        </Button>
      ))}
    </div>
  );
}

function Setting({ title, description, children }: { title: string; description: string; children: ReactNode }) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-4 px-6 py-5">
      <div className="space-y-0.5">
        <p className="font-medium">{title}</p>
        <p className="text-muted-foreground text-sm">{description}</p>
      </div>
      {children}
    </div>
  );
}

export function SettingsPage({ data, onChanged }: Props) {
  const [theme, setThemeState] = useState<ThemePref>(getTheme());
  const [alerts, setAlerts] = useState(alertsOn());
  const [alertsBlocked, setAlertsBlocked] = useState(false);
  const [ahead, setAhead] = useState(scheduled);
  return (
    <div className="space-y-8">
      <PageHeader title={t("Settings")} />
      {/* On the phone, the Mac it syncs with matters most; files and the AI server live on the Mac. */}
      {isPhone && !isWeb && <Devices />}
      <section className="space-y-3">
        <h2 className="text-muted-foreground text-sm font-medium">{t("Appearance")}</h2>
        <Card className="gap-0 divide-y py-0">
          <Setting title={t("Theme")} description={isPhone ? t("System follows the phone: light by day, dark at night.") : t("System follows macOS: light by day, dark at night.")}>
            <Choice
              label={t("Theme")}
              value={theme}
              onChange={(v) => {
                setTheme(v);
                setThemeState(v);
              }}
              options={[
                ["system", t("System"), <Monitor />],
                ["light", t("Light"), <Sun />],
                ["dark", t("Dark"), <Moon />],
              ]}
            />
          </Setting>
          <Setting title={t("Language")} description={t("Numbers and dates follow the language too.")}>
            <Choice
              label={t("Language")}
              value={lang}
              onChange={setLang}
              options={[
                ["pt", "Português"],
                ["en", "English"],
              ]}
            />
          </Setting>
        </Card>
      </section>
      <section className="space-y-3" hidden={isWeb}>
        <h2 className="text-muted-foreground text-sm font-medium">{t("Alerts")}</h2>
        <Card className="gap-0 py-0">
          <Setting
            title={t("Notifications")}
            description={t(
              "A card bill due in 3 days, a budget at 80% or used up, a subscription that got pricier, a charge far above usual, and on the computer, a stock or fund you hold that got a red flag or fell in the screener. Checked on this device when it syncs.",
            )}
          >
            <Choice
              label={t("Notifications")}
              value={alerts ? "on" : "off"}
              onChange={(v) =>
                setAlertsOn(v === "on").then((on) => {
                  setAlerts(on);
                  setAlertsBlocked(v === "on" && !on);
                  (on ? notifyNew(data).catch(() => {}) : Promise.resolve()).then(() => setAhead(scheduled()));
                })
              }
              options={[
                ["off", t("Off")],
                ["on", t("On")],
              ]}
            />
          </Setting>
          {alerts && isPhone && (
            <p className="text-muted-foreground px-6 pb-5 text-sm">
              {ahead.next
                ? t("Scheduled to arrive with the app closed: {n}, next on {date}", {
                    n: ahead.count,
                    date: formatDate(ahead.next),
                  })
                : t("Nothing scheduled to arrive with the app closed in the next 30 days")}
            </p>
          )}
          {alertsBlocked && (
            <p className="px-6 pb-5 text-sm text-amber-700 dark:text-amber-400">
              {t("The system blocked Jabuti's notifications: allow them in its settings, then turn this on again.")}
            </p>
          )}
        </Card>
      </section>
      <section className="space-y-3">
        <h2 className="text-muted-foreground text-sm font-medium">{t("Categorization")}</h2>
        <Rules rules={data.rules} categories={data.categories} onChanged={onChanged} />
      </section>
      {!isPhone && <Devices />}
      {!isPhone && <YourData />}
      <About />
    </div>
  );
}
