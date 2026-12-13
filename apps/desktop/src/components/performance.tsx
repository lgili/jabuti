import { CartesianGrid, Line, LineChart, XAxis, YAxis } from "recharts";

import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { type ChartConfig, ChartContainer, ChartTooltip } from "@/components/ui/chart";
import type { InvestmentReport, ReturnPoint } from "@/lib/api";
import { formatFullDate, formatPercent } from "@/lib/format";
import { locale, t } from "@/lib/i18n";

type Series = "portfolio" | "cdi" | "ibov";

const SERIES: [Series, string, string][] = [
  ["portfolio", t("Your portfolio"), "var(--chart-1)"],
  ["cdi", "CDI", "var(--chart-2)"],
  ["ibov", t("Ibovespa (BOVA11)"), "var(--chart-4)"],
];

const config = Object.fromEntries(SERIES.map(([k, label, color]) => [k, { label, color }])) satisfies ChartConfig;

// Display only: the returns are computed exactly in Rust.
const pct = (v: string | null) => (v === null ? null : Number(v) * 100);

function Value({ v }: { v: string | null }) {
  const n = pct(v);
  if (n === null) return <span className="text-muted-foreground">—</span>;
  return <span className={n < 0 ? "text-red-600 dark:text-red-400" : ""}>{formatPercent(n, true)}</span>;
}

function Tip({ active, payload }: { active?: boolean; payload?: { payload: ReturnPoint }[] }) {
  const p = active && payload?.[0]?.payload;
  if (!p) return null;
  return (
    <div className="bg-background space-y-1 rounded-lg border px-3 py-2 text-xs shadow-xl">
      <p className="text-muted-foreground">{formatFullDate(p.date)}</p>
      {SERIES.map(([k, label, color]) => (
        <p key={k} className="flex items-center gap-2 tabular-nums">
          <span className="size-2 rounded-full" style={{ background: color }} aria-hidden />
          <span className="flex-1">{label}</span>
          <Value v={p[k]} />
        </p>
      ))}
    </div>
  );
}

/** Time-weighted return of the B3 portfolio next to the CDI and the Ibovespa. */
export function Performance({ performance }: { performance: NonNullable<InvestmentReport["performance"]> }) {
  const { points, windows } = performance;
  const label = { ytd: t("This year"), "12m": t("12 months"), all: "" };
  const data = points.map((p) => ({ ...p, portfolioN: pct(p.portfolio), cdiN: pct(p.cdi), ibovN: pct(p.ibov) }));
  const month = new Intl.DateTimeFormat(locale, { month: "short", year: "2-digit", timeZone: "UTC" });
  return (
    <Card>
      <CardHeader>
        <CardTitle>{t("Returns")}</CardTitle>
        <CardDescription>
          {t("What the portfolio earned on its own, without counting what you put in or took out, next to the CDI and the Ibovespa.")}
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-6">
        <div className="overflow-x-auto">
<table className="w-full max-w-xl text-sm [&_td+td]:pl-3 [&_td+td]:whitespace-nowrap [&_th+th]:pl-3">
          <thead className="text-muted-foreground text-left text-xs">
            <tr>
              <th className="pb-2 font-medium" />
              {windows.map((w) => (
                <th key={w.key} className="pb-2 text-right font-medium">
                  {w.key === "all" ? t("Since {date}", { date: formatFullDate(w.from) }) : label[w.key]}
                </th>
              ))}
            </tr>
          </thead>
          <tbody className="divide-y">
            {SERIES.map(([k, name, color]) => (
              <tr key={k}>
                <td className="py-2">
                  <span className="flex items-center gap-2">
                    <span className="size-2.5 rounded-full" style={{ background: color }} aria-hidden />
                    <span className={k === "portfolio" ? "font-medium" : ""}>{name}</span>
                  </span>
                </td>
                {windows.map((w) => (
                  <td key={w.key} className={`py-2 text-right tabular-nums ${k === "portfolio" ? "font-medium" : ""}`}>
                    <Value v={w[k]} />
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
</div>
        <ChartContainer config={config} className="aspect-auto h-60 w-full">
          <LineChart data={data} margin={{ top: 8, right: 8, bottom: 0, left: 0 }}>
            <CartesianGrid vertical={false} />
            <XAxis
              dataKey="date"
              tickLine={false}
              axisLine={false}
              minTickGap={32}
              tickFormatter={(d: string) => month.format(new Date(d))}
            />
            <YAxis
              width={56}
              tickLine={false}
              axisLine={false}
              tickFormatter={(v: number) => formatPercent(v)}
            />
            <ChartTooltip cursor={{ strokeWidth: 1 }} content={<Tip />} />
            {SERIES.map(([k, , color]) => (
              <Line
                key={k}
                dataKey={`${k}N`}
                type="monotone"
                stroke={color}
                strokeWidth={k === "portfolio" ? 2.5 : 1.75}
                dot={false}
                connectNulls
                isAnimationActive={false}
              />
            ))}
          </LineChart>
        </ChartContainer>
        {windows.every((w) => w.cdi === null) && (
          <p className="text-muted-foreground text-xs">
            {t("CDI not available yet: the central bank's service did not answer. Jabuti tries again on its own.")}
          </p>
        )}
        <p className="text-muted-foreground text-xs">
          {t("Monthly, from the exchange's month-end prices; contributions inside a month are weighted by the days invested. Income received counts as return.")}
        </p>
      </CardContent>
    </Card>
  );
}
