import { ArrowDown, Check, Receipt, TriangleAlert } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";

import { CLASS_LABEL } from "@/components/investments";
import { Performance } from "@/components/performance";
import { TaxSheet } from "@/components/tax-sheet";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { api, type InvestmentReport, type Losses, type TaxYear, type TradeKind } from "@/lib/api";
import { formatFullDate, formatMoney, isNegative } from "@/lib/format";
import { locale, t } from "@/lib/i18n";
import { cn } from "@/lib/utils";

/** Marks a B3 account's DARF for a month as paid, or not. */
export type SetPaid = (accountId: string, year: number, month: number, paid: boolean) => void;

const monthKey = (m: { year: number; month: number }) => `${m.year}-${String(m.month).padStart(2, "0")}`;

/** Where "Income tax" scrolls to. */
const TAX_ID = "income-tax";

const monthName = (m: number, style: "long" | "short" = "long") =>
  new Intl.DateTimeFormat(locale, { month: style, timeZone: "UTC" }).format(new Date(Date.UTC(2000, m - 1, 1)));

const qty = (q: string) => new Intl.NumberFormat(locale, { maximumFractionDigits: 6 }).format(Number(q));

/** Income groups the way the tax return asks for them. */
const INCOME_GROUPS: { title: string; kinds: TradeKind[] }[] = [
  { title: t("Exempt income: dividends"), kinds: ["dividend"] },
  { title: t("Exempt income: real estate funds"), kinds: ["fii_income"] },
  { title: t("Taxed at source: interest on equity (JCP)"), kinds: ["jcp"] },
  { title: t("Other income"), kinds: ["other_income"] },
];

function Section({ title, note, children }: { title: string; note?: string; children: ReactNode }) {
  return (
    <section className="space-y-3">
      <div>
        <h3 className="font-medium">{title}</h3>
        {note && <p className="text-muted-foreground text-sm">{note}</p>}
      </div>
      {children}
    </section>
  );
}

function Income({ report }: { report: InvestmentReport }) {
  if (report.income.length === 0) return null;
  const max = Math.max(...report.income.map((m) => Number(m.total)), 1); // proportions only
  return (
    <Card>
      <CardHeader>
        <CardDescription>{t("Dividends and income · last 12 months")}</CardDescription>
        <CardTitle className="text-3xl tabular-nums">{formatMoney(report.income_total, "BRL")}</CardTitle>
      </CardHeader>
      <CardContent>
        <div className="flex h-36 items-end gap-2" role="list" aria-label={t("Income per month")}>
          {report.income.map((m) => {
            const [y, mo] = m.month.split("-").map(Number);
            const label = `${monthName(mo, "short")} ${y}`;
            return (
              <div key={m.month} role="listitem" className="group flex min-w-0 flex-1 flex-col items-center gap-1.5" title={`${label}: ${formatMoney(m.total, "BRL")}`}>
                <span className="text-muted-foreground text-[10px] whitespace-nowrap tabular-nums opacity-0 transition-opacity group-hover:opacity-100">
                  {formatMoney(m.total, "BRL")}
                </span>
                <div
                  className="bg-chart-1 group-hover:bg-primary w-full max-w-10 rounded-t-[4px] transition-colors"
                  style={{ height: `${Math.max((Number(m.total) / max) * 96, 2)}px` }}
                  aria-label={`${label}: ${formatMoney(m.total, "BRL")}`}
                />
                <span className="text-muted-foreground text-xs">{monthName(mo, "short").replace(".", "")}</span>
              </div>
            );
          })}
        </div>
      </CardContent>
    </Card>
  );
}

const red = (v: string) => (isNegative(v) ? "text-red-600 dark:text-red-400" : "");
const zero = (v: string) => Number(v) === 0;

function Result({ value }: { value: string }) {
  if (zero(value)) return <span className="text-muted-foreground">—</span>;
  return <span className={red(value)}>{formatMoney(value, "BRL")}</span>;
}

function LossLine({ label, losses }: { label: string; losses: Losses }) {
  const parts = [
    [t("ordinary"), losses.ordinary],
    [t("day trade"), losses.day_trade],
    [t("real estate funds"), losses.fii],
  ].filter(([, v]) => !zero(v));
  if (parts.length === 0) return null;
  return (
    <p className="text-sm">
      <span className="text-muted-foreground">{label}: </span>
      {parts.map(([k, v]) => `${k} ${formatMoney(v, "BRL")}`).join(" · ")}
    </p>
  );
}

/** Each month's tax on sales: the results by kind, the losses still to offset and the DARF. */
function TaxMonths({ tax, paid, onPaid }: { tax: TaxYear; paid: string[]; onPaid?: (year: number, month: number, paid: boolean) => void }) {
  const last = tax.months.at(-1);
  const unknown = [...new Set(tax.months.flatMap((m) => m.unknown))];
  return (
    <Section
      title={t("Tax on sales, month by month")}
      note={t(
        "Stocks: 15%, exempt when the month's ordinary stock sales stay under R$ 20,000. ETFs, BDRs and options: 15%. Day trades and real estate funds: 20%. Each kind of loss offsets future gains of the same kind. The tax brokers withhold (0.005% of a day's sales, 1% of day-trade gains) is already taken off the DARF: estimated, or the real amount on days whose brokerage note you imported (PDF, with the same button as the B3 statements), which also puts the note's fees in the cost.",
      )}
    >
      <LossLine label={t("Losses carried in from earlier years")} losses={tax.losses_before} />
      {tax.months.length === 0 ? (
        <p className="text-muted-foreground text-sm">{t("No sales in {year}.", { year: tax.year })}</p>
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full text-sm whitespace-nowrap [&_td+td]:pl-4 [&_th+th]:pl-4">
            <thead className="text-muted-foreground text-left text-xs">
              <tr>
                <th className="pb-2 font-medium">{t("Month")}</th>
                <th className="pb-2 text-right font-medium">{t("Ordinary")}</th>
                <th className="pb-2 text-right font-medium">{t("Day trade")}</th>
                <th className="pb-2 text-right font-medium">{t("Real estate funds")}</th>
                <th className="pb-2 text-right font-medium">{t("Tax")}</th>
                <th className="pb-2 text-right font-medium">{t("DARF (code 6015)")}</th>
              </tr>
            </thead>
            <tbody className="divide-y">
              {tax.months.map((m) => (
                <tr key={m.month} className="align-top">
                  <td className="py-2 capitalize">{monthName(m.month)}</td>
                  <td className="py-2 text-right tabular-nums">
                    <Result value={m.ordinary} />
                    {m.exempt && !zero(m.exempt_gain) && (
                      <p className="text-muted-foreground text-xs">
                        {t("+ {amount} exempt", { amount: formatMoney(m.exempt_gain, "BRL") })}
                      </p>
                    )}
                  </td>
                  <td className="py-2 text-right tabular-nums">
                    <Result value={m.day_trade} />
                  </td>
                  <td className="py-2 text-right tabular-nums">
                    <Result value={m.fii} />
                  </td>
                  <td className="py-2 text-right tabular-nums">
                    {zero(m.tax) ? "—" : formatMoney(m.tax, "BRL")}
                    {!zero(m.deducted) && (
                      <p className="text-muted-foreground text-xs">
                        {t("− {amount} withheld", { amount: formatMoney(m.deducted, "BRL") })}
                      </p>
                    )}
                  </td>
                  <td className="py-2 text-right tabular-nums">
                    {m.darf ? (
                      <>
                        <span className="font-medium">{formatMoney(m.darf.amount, "BRL")}</span>
                        <p className="text-muted-foreground text-xs">
                          {t("due {date}", { date: formatFullDate(m.darf.due) })}
                        </p>
                        {onPaid && (
                          <label className="text-muted-foreground mt-1 inline-flex cursor-pointer items-center gap-1.5 text-xs">
                            <input
                              type="checkbox"
                              className="accent-primary size-3.5"
                              checked={paid.includes(monthKey(m))}
                              onChange={(e) => onPaid(m.year, m.month, e.target.checked)}
                            />
                            {t("paid")}
                          </label>
                        )}
                      </>
                    ) : !zero(m.carried) ? (
                      <span className="text-muted-foreground text-xs">{t("under R$ 10: added to the next one")}</span>
                    ) : (
                      <span className="text-muted-foreground">—</span>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {last && <LossLine label={t("Losses still to offset after {month}", { month: monthName(last.month) })} losses={last.losses} />}
      {last && !zero(last.credit) && (
        <p className="text-sm">
          <span className="text-muted-foreground">{t("Withheld tax not used yet")}: </span>
          {formatMoney(last.credit, "BRL")}
          <span className="text-muted-foreground">
            {" · "}
            {t("it comes off the next DARFs of {year}; what is left in December goes in the yearly return as tax paid.", {
              year: tax.year,
            })}
          </span>
        </p>
      )}
      {unknown.length > 0 && (
        <p className="text-muted-foreground text-sm">
          {t("Not counted here: sales of {tickers} (fixed income, Treasury, an exercised option, or a ticker the exchange data doesn't know). An exercised option's premium belongs in the price of the shares: adjust that by hand.", {
            tickers: unknown.join(", "),
          })}
        </p>
      )}
    </Section>
  );
}

/** The year's brokerage notes, each removable (importing its PDF again brings it back). */
function Notes({ notes, onRemove }: { notes: InvestmentReport["notes"]; onRemove: (id: string) => void }) {
  const [confirm, setConfirm] = useState<string | null>(null);
  if (notes.length === 0) return null;
  return (
    <Section
      title={t("Brokerage notes")}
      note={t(
        "Removing a note puts its day back to the statement's values and to the estimate of the tax withheld. Importing the PDF again brings it back.",
      )}
    >
      <div className="overflow-x-auto">
        <table className="w-full text-sm whitespace-nowrap [&_td+td]:pl-4 [&_th+th]:pl-4">
          <thead className="text-muted-foreground text-left text-xs">
            <tr>
              <th className="pb-2 font-medium">{t("Trading day")}</th>
              <th className="pb-2 text-right font-medium">{t("Fees")}</th>
              <th className="pb-2 text-right font-medium">{t("Tax withheld")}</th>
              <th className="pb-2">
                <span className="sr-only">{t("Remove")}</span>
              </th>
            </tr>
          </thead>
          <tbody className="divide-y">
            {notes.map((n) => (
              <tr key={n.id}>
                <td className="py-2">
                  {formatFullDate(n.date)}
                  {n.waiting && (
                    <p className="text-muted-foreground text-xs">
                      {t("no trades here on this day: import the B3 statement that covers it")}
                    </p>
                  )}
                </td>
                <td className="py-2 text-right tabular-nums">{formatMoney(n.fees, "BRL")}</td>
                <td className="py-2 text-right tabular-nums">{formatMoney(n.withheld, "BRL")}</td>
                <td className="py-2 text-right">
                  <Button
                    size="sm"
                    variant={confirm === n.id ? "destructive" : "ghost"}
                    onClick={() => (confirm === n.id ? onRemove(n.id) : setConfirm(n.id))}
                  >
                    {confirm === n.id ? t("Remove this note?") : t("Remove")}
                  </Button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </Section>
  );
}

/** The tax to pay now, or that there is none, with a way down to the income tax section. */
function TaxStatus({ darf, onPaid }: { darf: InvestmentReport["next_darf"]; onPaid: () => void }) {
  return (
    <Card className={cn("py-4", darf && "border-amber-500/50")} role="status">
      <CardContent className="flex flex-wrap items-center gap-x-3 gap-y-2 text-sm">
        <Receipt className={cn("size-4 shrink-0", darf ? "text-amber-600" : "text-muted-foreground")} aria-hidden />
        <span className="flex-1">
          {darf
            ? t("DARF for {month}: {amount}, code 6015, due {date}.", {
                month: `${monthName(darf.month)} ${darf.year}`,
                amount: formatMoney(darf.amount, "BRL"),
                date: formatFullDate(darf.due),
              })
            : t("No DARF to pay right now.")}
        </span>
        {darf && (
          <Button size="sm" variant="ghost" onClick={onPaid}>
            <Check /> {t("I paid it")}
          </Button>
        )}
        <Button
          size="sm"
          variant="outline"
          onClick={() => document.getElementById(TAX_ID)?.scrollIntoView({ behavior: "smooth" })}
        >
          {t("Income tax")} <ArrowDown />
        </Button>
      </CardContent>
    </Card>
  );
}

/** How much in stocks can still be sold this month with the gain staying exempt. */
function ExemptionRoom({ room }: { room: NonNullable<InvestmentReport["exemption"]> }) {
  const used = Math.min(Number(room.sold) / Number(room.limit), 1); // proportion only
  const over = Number(room.left) === 0;
  return (
    <Card className="py-4">
      <CardContent className="space-y-2 text-sm">
        <div className="flex flex-wrap items-baseline justify-between gap-x-3">
          <span className="text-muted-foreground">
            {over ? t("Stock exemption used up this month") : t("Still exempt to sell in stocks this month")}
          </span>
          <span className="text-xl font-semibold tabular-nums">{formatMoney(room.left, "BRL")}</span>
        </div>
        <div
          className="bg-muted h-2 overflow-hidden rounded-full"
          role="progressbar"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.round(used * 100)}
          aria-label={t("Sold of the month's exemption")}
        >
          <div className={cn("h-full rounded-full", over ? "bg-amber-500" : "bg-primary")} style={{ width: `${used * 100}%` }} />
        </div>
        <p className="text-muted-foreground text-xs">
          {t("{sold} of {limit} sold", { sold: formatMoney(room.sold, "BRL"), limit: formatMoney(room.limit, "BRL") })}
          {" · "}
          {over
            ? t("the month's whole stock gain pays 15%")
            : t("past the limit, the month's whole stock gain pays 15%")}
        </p>
      </CardContent>
    </Card>
  );
}

function Tax({
  tax,
  years,
  year,
  onYear,
  owner,
  paid,
  onPaid,
  notes,
  onRemoveNote,
}: {
  tax: TaxYear;
  years: number[];
  year: number;
  onYear: (y: number) => void;
  owner: string | null;
  paid: string[];
  onPaid?: (year: number, month: number, paid: boolean) => void;
  notes: InvestmentReport["notes"];
  onRemoveNote: (id: string) => void;
}) {
  const income = INCOME_GROUPS.map((g) => ({ ...g, lines: tax.income.filter((l) => g.kinds.includes(l.kind)) })).filter(
    (g) => g.lines.length > 0,
  );
  return (
    <Card id={TAX_ID} className="scroll-mt-4">
      <CardHeader className="flex flex-row flex-wrap items-start justify-between gap-4">
        <div className="space-y-1">
          <CardTitle>{t("Income tax {year}", { year })}</CardTitle>
          <CardDescription>
            {t("What to check in the {next} return (base year {year}), from your B3 statements.", { next: year + 1, year })}
          </CardDescription>
        </div>
        <Select value={String(year)} onValueChange={(v) => onYear(Number(v))}>
          <SelectTrigger className="h-8 w-28" aria-label={t("Year")}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {years.map((y) => (
              <SelectItem key={y} value={String(y)}>
                {y}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </CardHeader>
      <CardContent className="space-y-8">
        <Section
          title={t("Assets and rights · on {date}", { date: formatFullDate(`${year}-12-31`) })}
          note={t("The return asks for what you paid (average cost), not the market value.")}
        >
          {tax.holdings.length === 0 ? (
            <p className="text-muted-foreground text-sm">{t("Nothing held at the end of {year}.", { year })}</p>
          ) : (
            <div className="overflow-x-auto">
<table className="w-full text-sm whitespace-nowrap [&_td+td]:pl-4 [&_th+th]:pl-4">
              <thead className="text-muted-foreground text-left text-xs">
                <tr>
                  <th className="pb-2 font-medium">{t("Asset")}</th>
                  <th className="pb-2 font-medium">{t("Type")}</th>
                  <th className="pb-2 text-right font-medium">{t("Quantity")}</th>
                  <th className="pb-2 text-right font-medium">{t("Average price")}</th>
                  <th className="pb-2 text-right font-medium">{t("Cost")}</th>
                </tr>
              </thead>
              <tbody className="divide-y">
                {tax.holdings.map((h) => (
                  <tr key={h.ticker}>
                    <td className="py-2 font-medium">{h.ticker}</td>
                    <td className="text-muted-foreground py-2">{CLASS_LABEL[h.class]}</td>
                    <td className="py-2 text-right tabular-nums">{qty(h.quantity)}</td>
                    <td className="py-2 text-right tabular-nums">
                      {/* Display only: the exact cost comes from Rust. */}
                      {formatMoney((Number(h.cost) / Number(h.quantity)).toFixed(2), "BRL")}
                    </td>
                    <td className="py-2 text-right font-medium tabular-nums">{formatMoney(h.cost, "BRL")}</td>
                  </tr>
                ))}
              </tbody>
            </table>
</div>
          )}
        </Section>

        <Section title={t("Income received in {year}", { year })}>
          {income.length === 0 && <p className="text-muted-foreground text-sm">{t("No income in {year}.", { year })}</p>}
          <div className="grid gap-4 md:grid-cols-2">
            {income.map((g) => (
              <div key={g.title} className="bg-muted/40 space-y-2 rounded-lg p-4">
                <p className="text-sm font-medium">{g.title}</p>
                {g.lines.map((l) => (
                  <div key={l.ticker} className="flex justify-between text-sm">
                    <span>{l.ticker}</span>
                    <span className="tabular-nums">{formatMoney(l.total, "BRL")}</span>
                  </div>
                ))}
              </div>
            ))}
          </div>
        </Section>

        <TaxSheet owner={owner} year={year} />

        <TaxMonths tax={tax} paid={paid} onPaid={onPaid} />

        <Notes notes={notes} onRemove={onRemoveNote} />

        <p className="text-muted-foreground border-t pt-4 text-xs">
          {t(
            "A base to check: futures, forwards and gold are left out, and an exercised option needs its premium moved into the price of the shares by hand. When in doubt, ask an accountant.",
          )}
        </p>
      </CardContent>
    </Card>
  );
}

/** The report of the person in view, refetched when `version` changes; `setYear` picks the tax year. */
export function useInvestmentReport(owner: string | null, version: unknown) {
  const [report, setReport] = useState<InvestmentReport | null>(null);
  const [year, setYear] = useState<number | null>(null);
  useEffect(() => {
    api.investmentReport(owner, year).then(setReport).catch(() => setReport(null));
  }, [owner, year, version]);
  return { report: report && report.years.length > 0 ? report : null, setYear };
}

/** What needs attention first: a missing statement, and the tax to pay now. */
export function InvestmentAlerts({ report, onPaid }: { report: InvestmentReport | null; onPaid: SetPaid }) {
  if (!report) return null;
  const darf = report.next_darf;
  return (
    <>
      {report.oversold.length > 0 && (
        <Card className="border-amber-500/50 py-4" role="alert">
          <CardContent className="flex items-start gap-3 text-sm">
            <TriangleAlert className="mt-0.5 size-4 shrink-0 text-amber-600" aria-hidden />
            <span>
              {t("Sales without a matching purchase in {tickers}: a B3 statement is missing (import older periods too).", {
                tickers: report.oversold.join(", "),
              })}
            </span>
          </CardContent>
        </Card>
      )}
      {report.tax && (
        <TaxStatus
          darf={darf}
          onPaid={() => darf && onPaid(darf.account_id, darf.year, darf.month, true)}
        />
      )}
      {report.exemption && <ExemptionRoom room={report.exemption} />}
    </>
  );
}

/** Returns, income and the income-tax base, from B3 statements of the person in view. */
export function InvestmentInsights({
  report,
  owner,
  onYear,
  onPaid,
  onRemoveNote,
}: {
  report: InvestmentReport | null;
  owner: string | null;
  onYear: (y: number) => void;
  onPaid: SetPaid;
  onRemoveNote: (id: string) => void;
}) {
  if (!report) return null;
  const mixed = owner === null && report.owners.length > 1;
  const account = report.account_id;
  return (
    <>
      {report.abroad && (report.performance || report.tax) && (
        <p className="text-muted-foreground text-sm">
          {t("What you hold abroad is left out of the returns, income and tax figures below: they follow Brazil's exchange and rules.")}
        </p>
      )}
      {report.performance && <Performance performance={report.performance} />}
      <Income report={report} />
      {mixed ? (
        <Card className="py-5">
          <CardContent className="text-muted-foreground text-sm">
            {t("Income tax is per person: pick someone in the sidebar to see their return.")}
          </CardContent>
        </Card>
      ) : (
        report.tax && (
          <Tax
            tax={report.tax}
            years={report.years}
            year={report.tax.year}
            onYear={onYear}
            owner={owner}
            paid={report.paid}
            onPaid={account ? (y, m, paid) => onPaid(account, y, m, paid) : undefined}
            notes={report.notes}
            onRemoveNote={onRemoveNote}
          />
        )
      )}
    </>
  );
}
