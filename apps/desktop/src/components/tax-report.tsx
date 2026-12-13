import { TriangleAlert } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";

import { CLASS_LABEL } from "@/components/investments";
import { Performance } from "@/components/performance";
import { Badge } from "@/components/ui/badge";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { api, type InvestmentReport, type TaxYear, type TradeKind } from "@/lib/api";
import { formatFullDate, formatMoney, isNegative } from "@/lib/format";
import { locale, t } from "@/lib/i18n";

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
              <div key={m.month} role="listitem" className="group flex flex-1 flex-col items-center gap-1.5" title={`${label}: ${formatMoney(m.total, "BRL")}`}>
                <span className="text-muted-foreground text-[10px] tabular-nums opacity-0 transition-opacity group-hover:opacity-100">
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

function Tax({ tax, years, year, onYear }: { tax: TaxYear; years: number[]; year: number; onYear: (y: number) => void }) {
  const income = INCOME_GROUPS.map((g) => ({ ...g, lines: tax.income.filter((l) => g.kinds.includes(l.kind)) })).filter(
    (g) => g.lines.length > 0,
  );
  return (
    <Card>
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

        <Section
          title={t("Sales per month")}
          note={t("Stocks sold up to R$ 20,000 in a month have exempt gains; real estate funds and ETFs never do.")}
        >
          {tax.months.length === 0 ? (
            <p className="text-muted-foreground text-sm">{t("No sales in {year}.", { year })}</p>
          ) : (
            <div className="overflow-x-auto">
<table className="w-full text-sm whitespace-nowrap [&_td+td]:pl-4 [&_th+th]:pl-4">
              <thead className="text-muted-foreground text-left text-xs">
                <tr>
                  <th className="pb-2 font-medium">{t("Month")}</th>
                  <th className="pb-2 font-medium">{t("Type")}</th>
                  <th className="pb-2 text-right font-medium">{t("Sold")}</th>
                  <th className="pb-2 text-right font-medium">{t("Gain")}</th>
                  <th className="pb-2 text-right font-medium" />
                </tr>
              </thead>
              <tbody className="divide-y">
                {tax.months.map((m) => (
                  <tr key={`${m.month}-${m.class}`}>
                    <td className="py-2 capitalize">{monthName(m.month)}</td>
                    <td className="text-muted-foreground py-2">{CLASS_LABEL[m.class]}</td>
                    <td className="py-2 text-right tabular-nums">{formatMoney(m.sales, "BRL")}</td>
                    <td className={`py-2 text-right tabular-nums ${isNegative(m.gain) ? "text-red-600 dark:text-red-400" : ""}`}>
                      {formatMoney(m.gain, "BRL")}
                    </td>
                    <td className="py-2 text-right">
                      <Badge variant={m.exempt ? "secondary" : "outline"}>{m.exempt ? t("Exempt") : t("Taxable")}</Badge>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
</div>
          )}
        </Section>

        <p className="text-muted-foreground border-t pt-4 text-xs">
          {t(
            "A base to check, not the tax itself: day trades, losses carried from earlier months and tax withheld at source are not counted. When in doubt, ask an accountant.",
          )}
        </p>
      </CardContent>
    </Card>
  );
}

/** Income and the income-tax base, from B3 statements of the person in view. */
export function InvestmentInsights({ owner, version }: { owner: string | null; version: unknown }) {
  const [report, setReport] = useState<InvestmentReport | null>(null);
  const [year, setYear] = useState<number | null>(null);

  useEffect(() => {
    api.investmentReport(owner, year).then(setReport).catch(() => setReport(null));
  }, [owner, year, version]);

  if (!report || report.years.length === 0) return null;
  const mixed = owner === null && report.owners.length > 1;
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
      {report.performance && <Performance performance={report.performance} />}
      <Income report={report} />
      {mixed ? (
        <Card className="py-5">
          <CardContent className="text-muted-foreground text-sm">
            {t("Income tax is per person: pick someone in the sidebar to see their return.")}
          </CardContent>
        </Card>
      ) : (
        report.tax && <Tax tax={report.tax} years={report.years} year={report.tax.year} onYear={setYear} />
      )}
    </>
  );
}
