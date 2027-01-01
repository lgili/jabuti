import { ArrowRight, CreditCard, Landmark, Laptop, Receipt, Repeat, Settings, Sparkles, TrendingDown, TrendingUp, Upload, Wallet } from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { type ReactNode, useEffect, useState } from "react";

import { Amount } from "@/components/amount";
import { CategoryIcon } from "@/components/category-icon";
import { Fact } from "@/components/fact";
import { B3Import } from "@/components/b3-import";
import { Agenda } from "@/components/calendar";
import { GoalBar, goalStatus } from "@/components/goals";
import { ImportStatement } from "@/components/import-statement";
import { MoneyFlow } from "@/components/money-flow";
import { NetWorth } from "@/components/net-worth";
import { needsAttention } from "@/components/connections";
import type { Page } from "@/components/shell";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { api, type Dashboard, type TransactionRow } from "@/lib/api";
import { formatDate, formatMoney, isNegative } from "@/lib/format";
import { locale, t, tName } from "@/lib/i18n";
import { isPhone } from "@/lib/platform";
import { cn } from "@/lib/utils";

/** The currency most of the money is in: BRL when present. */
export const mainCurrency = (totals: Record<string, string>) =>
  "BRL" in totals ? "BRL" : (Object.keys(totals)[0] ?? "BRL");

function Stat({
  icon: Icon,
  label,
  value,
  suffix,
  children,
  onClick,
}: {
  icon: typeof Wallet;
  label: string;
  value: string;
  /** Smaller text after the value, e.g. "/month". */
  suffix?: string;
  children?: ReactNode;
  onClick?: () => void;
}) {
  return (
    <Card
      className={cn(
        "gap-2 p-4 sm:gap-3 sm:p-5",
        onClick && "hover:border-primary/40 focus-visible:ring-ring cursor-pointer transition-colors outline-none focus-visible:ring-2",
      )}
      onClick={onClick}
      onKeyDown={(e) => onClick && (e.key === "Enter" || e.key === " ") && onClick()}
      role={onClick ? "link" : undefined}
      tabIndex={onClick ? 0 : undefined}
    >
      <div className="text-muted-foreground flex items-center gap-2 text-sm">
        <span className="bg-accent text-primary flex size-7 items-center justify-center rounded-md">
          <Icon className="size-4" aria-hidden />
        </span>
        {label}
      </div>
      <p className="truncate text-lg font-semibold tracking-tight tabular-nums sm:text-[1.375rem]">
        {value}
        {suffix && <span className="text-muted-foreground text-sm font-normal">{suffix}</span>}
      </p>
      <div className="text-muted-foreground min-h-5 text-xs">{children}</div>
    </Card>
  );
}

function SectionCard({ title, action, onAction, children }: { title: string; action: string; onAction: () => void; children: ReactNode }) {
  return (
    <Card className="gap-0 py-0">
      <div className="flex items-center justify-between px-5 py-4">
        <h2 className="font-semibold">{title}</h2>
        <Button variant="ghost" size="sm" className="text-muted-foreground" onClick={onAction}>
          {action} <ArrowRight />
        </Button>
      </div>
      {children}
    </Card>
  );
}

function Welcome({ data, onNavigate, onDemo, onImported }: { data: Dashboard; onNavigate: (p: Page) => void; onDemo: () => void; onImported: () => void }) {
  const demo: [typeof Landmark, string, string, ReactNode] = [
    Sparkles,
    t("Try it with demo data"),
    t("Fake accounts and a year of history, to see everything Jabuti does."),
    <Button size="sm" variant="outline" onClick={onDemo}>
      {t("Load demo data")}
    </Button>,
  ];
  // The phone shows what the Mac has: banks and statements are set up there.
  const phone: [typeof Landmark, string, string, ReactNode][] = [
    [
      Laptop,
      t("Pair with your computer"),
      t("Everything Jabuti on your computer knows, on this phone, synced over your Wi-Fi."),
      <Button size="sm" onClick={() => onNavigate("settings")}>
        {t("Pair with the computer")}
      </Button>,
    ],
    demo,
  ];
  const options: [typeof Landmark, string, string, ReactNode][] = isPhone ? phone : [
    [
      Landmark,
      t("Connect your bank"),
      t("Open Finance through Meu Pluggy, free. Balances and transactions update every day."),
      <Button size="sm" onClick={() => onNavigate("accounts")}>
        {t("Connect bank")}
      </Button>,
    ],
    [
      Upload,
      t("Import a statement"),
      t("An OFX or CSV file exported from your bank's app or website."),
      <ImportStatement accounts={data.accounts} onImported={onImported} />,
    ],
    [
      Receipt,
      t("Start with your investments"),
      t(
        "No bank needed. In the B3 investor area, download Negociação and Movimentação (under Extratos) in Excel and pick both files: positions, returns, the month's DARF and what the tax return asks for.",
      ),
      <div className="flex flex-wrap items-start gap-2">
        <B3Import
          people={data.people}
          owner={null}
          onImported={(ok) => {
            onImported();
            if (ok) onNavigate("investments");
          }}
        />
        <Button size="sm" variant="ghost" onClick={() => openUrl("https://www.investidor.b3.com.br/")}>
          {t("Open the B3 investor area")}
        </Button>
      </div>,
    ],
    demo,
  ];
  return (
    <div className="mx-auto max-w-3xl space-y-8 py-10 text-center">
      <div className="space-y-2">
        <h1 className="text-3xl font-semibold tracking-tight">{t("Welcome to Jabuti")}</h1>
        <p className="text-muted-foreground">
          {isPhone
            ? t("Your money and investments in one place, kept on your devices.")
            : t("Your money and investments in one place, on your computer. Start whichever way suits you:")}
        </p>
      </div>
      <div className={cn("grid gap-4 text-left", !isPhone && "sm:grid-cols-2")}>
        {options.map(([Icon, title, body, action]) => (
          <Card key={title} className="gap-3 p-5">
            <span className="bg-accent text-primary flex size-9 items-center justify-center rounded-lg">
              <Icon className="size-5" aria-hidden />
            </span>
            <h2 className="font-semibold">{title}</h2>
            <p className="text-muted-foreground flex-1 text-sm">{body}</p>
            <div>{action}</div>
          </Card>
        ))}
      </div>
    </div>
  );
}

export function Overview({
  data,
  owner,
  onNavigate,
  onDemo,
  onChanged,
}: {
  data: Dashboard;
  owner: string | null;
  onNavigate: (p: Page) => void;
  onDemo: () => void;
  onChanged: () => void;
}) {
  const [recent, setRecent] = useState<TransactionRow[]>([]);
  useEffect(() => {
    let current = true; // a slower, older answer must not overwrite a newer one
    api
      .searchTransactions({ owner: owner ?? undefined })
      .then((p) => current && setRecent(p.rows.slice(0, 7)))
      .catch(() => current && setRecent([]));
    return () => {
      current = false;
    };
  }, [owner, data]);

  if (owner === null && data.accounts.length === 0 && data.hidden_accounts.length === 0)
    return <Welcome data={data} onNavigate={onNavigate} onDemo={onDemo} onImported={onChanged} />;

  const cur = mainCurrency(data.net_worth);
  const month = new Intl.DateTimeFormat(locale, { month: "long", timeZone: "UTC" }).format(new Date(data.month));
  const change = data.changes.find((c) => c.currency === cur && c.days === 30 && Number(c.delta) !== 0);
  const today = new Date().toLocaleDateString("en-CA");
  const bill = data.bills
    .filter((b) => b.due_date >= today)
    .sort((a, b) => a.due_date.localeCompare(b.due_date))[0];
  const spent = data.spending_total[cur] ?? "0";
  const budget = data.budget_total[cur];
  const top = data.spending.filter((s) => s.currency === cur).slice(0, 6);
  const maxSpent = Math.max(...top.map((s) => Number(s.spent)), 1); // proportions only
  const category = new Map(data.categories.map((c) => [c.id, c]));
  const account = new Map(data.accounts.map((a) => [a.id, tName(a.name)]));
  const greeting = new Intl.DateTimeFormat(locale, { weekday: "long", day: "numeric", month: "long" }).format(new Date());

  return (
    <div className="space-y-6">
      <header className="flex items-start justify-between gap-4">
        <div className="space-y-1">
          <p className="text-muted-foreground text-sm first-letter:uppercase">{greeting}</p>
          <h1 className="text-2xl font-semibold tracking-tight">{t("Home")}</h1>
        </div>
        {/* The phone's tab bar has no room for it. */}
        <Button variant="ghost" size="icon" className="-mr-2 size-11 md:hidden" aria-label={t("Settings")} onClick={() => onNavigate("settings")}>
          <Settings className="size-5" />
        </Button>
      </header>

      {data.fact && <Fact fact={data.fact} />}

      <div className="grid grid-cols-2 gap-3 sm:gap-4 lg:grid-cols-4">
        <Stat icon={Wallet} label={t("Net worth")} value={formatMoney(data.net_worth[cur] ?? "0", cur)} onClick={() => onNavigate("accounts")}>
          {change ? (
            <span className={cn("inline-flex items-center gap-1", isNegative(change.delta) ? "text-red-600 dark:text-red-400" : "text-positive")}>
              {isNegative(change.delta) ? <TrendingDown className="size-3.5" /> : <TrendingUp className="size-3.5" />}
              {isNegative(change.delta) ? "" : "+"}
              {formatMoney(change.delta, cur)} {t("past month")}
            </span>
          ) : (
            t("{n} accounts", { n: data.accounts.length })
          )}
        </Stat>
        <Stat icon={TrendingDown} label={t("Spent in {month}", { month })} value={formatMoney(spent, cur)} onClick={() => onNavigate("budget")}>
          {budget ? (
            <div className="space-y-1.5">
              <div className="bg-muted h-1.5 overflow-hidden rounded-full">
                <div
                  className={cn("h-full rounded-full", Number(spent) > Number(budget) ? "bg-red-500" : "bg-primary")}
                  style={{ width: `${Math.min(Number(spent) / Number(budget), 1) * 100}%` }}
                />
              </div>
              {t("of {amount} budgeted", { amount: formatMoney(budget, cur) })}
            </div>
          ) : (
            t("No budget set")
          )}
        </Stat>
        <Stat
          icon={CreditCard}
          label={t("Next card bill")}
          value={bill ? formatMoney(bill.total, cur) : "—"}
          onClick={() => onNavigate("accounts")}
        >
          {bill ? t("due {date}", { date: formatDate(bill.due_date) }) : t("No open bill")}
        </Stat>
        <Stat
          icon={Repeat}
          label={t("Subscriptions")}
          value={formatMoney(data.recurring_total[cur] ?? "0", cur)}
          suffix={t("/month")}
          onClick={() => onNavigate("subscriptions")}
        >
          {t("{n} charges that repeat", { n: data.recurring.length })}
        </Stat>
      </div>

      {data.history.filter((p) => p.currency === cur).length >= 2 && (
        <NetWorth
          hideTotal
          netWorth={data.net_worth}
          history={data.history}
          changes={data.changes}
          stale={data.connections.filter(needsAttention).map((c) => `${c.institution ?? t("a bank")} (${c.owner})`)}
        />
      )}

      <div className="grid gap-6 lg:grid-cols-2">
        <SectionCard title={t("Spending in {month}", { month })} action={t("Budget")} onAction={() => onNavigate("budget")}>
          <div className="space-y-3 px-5 pb-5">
            {top.length === 0 && <p className="text-muted-foreground text-sm">{t("No spending yet this month.")}</p>}
            {top.map((s) => {
              const c = s.category_id ? category.get(s.category_id) : undefined;
              return (
                <div key={s.category_id ?? "none"} className="flex items-center gap-3">
                  <CategoryIcon category={c} className="size-8" />
                  <div className="min-w-0 flex-1 space-y-1.5">
                    <div className="flex justify-between gap-3 text-sm">
                      <span className="truncate">{c ? t(c.name) : t("Uncategorized")}</span>
                      <span className="font-medium tabular-nums">{formatMoney(s.spent, cur)}</span>
                    </div>
                    <div className="bg-muted h-1.5 overflow-hidden rounded-full">
                      <div className="bg-chart-1 h-full rounded-full" style={{ width: `${(Number(s.spent) / maxSpent) * 100}%` }} />
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        </SectionCard>

        <SectionCard title={t("Recent transactions")} action={t("See all")} onAction={() => onNavigate("transactions")}>
          <div className="divide-y border-t">
            {recent.length === 0 && <p className="text-muted-foreground px-5 py-4 text-sm">{t("No transactions yet.")}</p>}
            {recent.map((r) => (
              <div key={r.id} className="flex items-center gap-3 px-5 py-2.5">
                <CategoryIcon category={r.category_id ? category.get(r.category_id) : undefined} className="size-8" />
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-medium">{r.description}</p>
                  <p className="text-muted-foreground truncate text-xs">
                    {formatDate(r.date)} · {account.get(r.account_id)}
                  </p>
                </div>
                <Amount value={r.amount} currency={r.currency} className="text-sm font-medium" />
              </div>
            ))}
          </div>
        </SectionCard>
      </div>

      <div className="grid gap-6 lg:grid-cols-2">
        <SectionCard title={t("Coming up")} action={t("Calendar")} onAction={() => onNavigate("calendar")}>
          <div className="px-5 pb-4">
            <Agenda events={data.calendar} accounts={data.accounts} limit={5} />
          </div>
        </SectionCard>

        <SectionCard title={t("Goals")} action={data.goals.length ? t("See all") : t("New goal")} onAction={() => onNavigate("goals")}>
          <div className="space-y-4 px-5 pb-5">
            {data.goals.length === 0 && (
              <p className="text-muted-foreground text-sm">
                {t("Saving for something, or building an emergency fund? Set a goal and see how much a month gets you there.")}
              </p>
            )}
            {data.goals.slice(0, 4).map((g) => (
              <div key={g.goal.id} className="space-y-1.5">
                <div className="flex justify-between gap-3 text-sm">
                  <span className="truncate font-medium">{g.goal.name}</span>
                  <span className="text-muted-foreground shrink-0 tabular-nums">{formatMoney(g.target, g.goal.currency)}</span>
                </div>
                <GoalBar line={g} className="h-1.5" />
                <p className="text-muted-foreground truncate text-xs">{goalStatus(g)}</p>
              </div>
            ))}
          </div>
        </SectionCard>
      </div>

      {data.flows && <MoneyFlow flows={data.flows} month={data.flows_month} categories={data.categories} />}
    </div>
  );
}
