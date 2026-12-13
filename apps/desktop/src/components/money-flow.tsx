import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import type { Category, MonthFlows } from "@/lib/api";
import { formatMoney, formatMonth } from "@/lib/format";
import { t } from "@/lib/i18n";

const RIGHT_MAX = 7; // more categories than this fold into "Other"
const W = 800;
const BAR = 10;
const GAP = 8;
const SLOT = 34; // every node gets room for its two label lines
const FLOW_HEIGHT = 220; // pixels the whole month's money spans
const X = { left: 190, mid: 395, right: 600 };

interface Node {
  key: string;
  label: string;
  amount: string;
  kind: "flow" | "saved" | "savings";
}

function ribbon(x1: number, a0: number, a1: number, x2: number, b0: number, b1: number) {
  const m = (x1 + x2) / 2;
  return `M${x1},${a0} C${m},${a0} ${m},${b0} ${x2},${b0} L${x2},${b1} C${m},${b1} ${m},${a1} ${x1},${a1} Z`;
}

/** Stacks nodes top-down; heights are proportions of the total (display only), and small
 * nodes still take a full label slot so labels never overlap. */
function stack(nodes: Node[], scale: number, top: number) {
  let y = top;
  return nodes.map((n) => {
    const h = Math.max(Number(n.amount) * scale, 1.5);
    const placed = { ...n, y, h };
    y += Math.max(h + GAP, SLOT);
    return placed;
  });
}

const bottom = (placed: { y: number; h: number }[]) => Math.max(...placed.map((p) => p.y + Math.max(p.h, SLOT - GAP)));

export function MoneyFlow({ flows, month, categories }: { flows: MonthFlows; month: string; categories: Category[] }) {
  const name = new Map(categories.map((c) => [c.id, c.name]));
  const label = (id: string | null) => (id ? t(name.get(id) ?? "Other") : t("Uncategorized"));
  const { currency } = flows;

  const left: Node[] = flows.income.map((f) => ({ key: `in:${f.category_id}`, label: label(f.category_id), amount: f.amount, kind: "flow" }));
  if (Number(flows.from_savings) > 0)
    left.push({ key: "savings", label: t("From savings or credit"), amount: flows.from_savings, kind: "savings" });

  const shown = flows.spending.slice(0, RIGHT_MAX);
  const rest = flows.spending.slice(RIGHT_MAX);
  const right: Node[] = shown.map((f) => ({ key: `out:${f.category_id}`, label: label(f.category_id), amount: f.amount, kind: "flow" }));
  if (rest.length > 0) {
    // A display sum for the folded tail; the exact amounts are in the spending list.
    const other = rest.reduce((s, f) => s + Number(f.amount), 0).toFixed(2);
    right.push({ key: "other", label: t("{n} more categories", { n: rest.length }), amount: other, kind: "flow" });
  }
  if (Number(flows.saved) > 0) right.push({ key: "saved", label: t("Saved"), amount: flows.saved, kind: "saved" });

  const total = left.reduce((s, n) => s + Number(n.amount), 0);
  const scale = FLOW_HEIGHT / total;
  const L = stack(left, scale, 10);
  const R = stack(right, scale, 10);
  const H = Math.max(bottom(L), bottom(R), FLOW_HEIGHT) + 10;
  const midTop = (H - FLOW_HEIGHT) / 2;

  let inAt = midTop;
  let outAt = midTop;
  const labelY = (p: { y: number; h: number }) => p.y + Math.max(p.h, SLOT - GAP) / 2;
  const tone = (n: Node) =>
    n.kind === "saved" ? "fill-[var(--chart-1)] opacity-60" : n.kind === "savings" ? "fill-muted-foreground opacity-25" : "fill-[var(--chart-1)] opacity-25";

  return (
    <Card className="gap-0 py-0">
      <CardHeader className="py-5">
        <CardTitle>{t("Where the money went")} · {formatMonth(month)}</CardTitle>
        <CardDescription>
          {t(
            "Money in on the left, where it went on the right. Transfers between your accounts and card bill payments are left out, so nothing counts twice.",
          )}
        </CardDescription>
      </CardHeader>
      <CardContent className="border-t py-4">
        <div className="overflow-x-auto">
        <svg
          viewBox={`0 0 ${W} ${H}`}
          className="w-full min-w-[640px]"
          role="img"
          aria-label={t("Money in {amount} split by category", { amount: formatMoney(total.toFixed(2), currency) })}
        >
          {L.map((n) => {
            const h = n.h;
            const d = ribbon(X.left + BAR, n.y, n.y + h, X.mid, inAt, inAt + h);
            inAt += h;
            return (
              <path key={n.key} d={d} className={`${tone(n)} transition-opacity hover:opacity-70`}>
                <title>{`${n.label}: ${formatMoney(n.amount, currency)}`}</title>
              </path>
            );
          })}
          {R.map((n) => {
            const h = n.h;
            const d = ribbon(X.mid + BAR, outAt, outAt + h, X.right, n.y, n.y + h);
            outAt += h;
            return (
              <path key={n.key} d={d} className={`${tone(n)} transition-opacity hover:opacity-70`}>
                <title>{`${n.label}: ${formatMoney(n.amount, currency)}`}</title>
              </path>
            );
          })}
          <rect x={X.mid} y={midTop} width={BAR} height={total * scale} rx={2} className="fill-foreground/70" />
          {L.map((n) => (
            <g key={n.key}>
              <rect x={X.left} y={n.y} width={BAR} height={n.h} rx={2} className="fill-foreground/70" />
              <text x={X.left - 8} y={labelY(n)} textAnchor="end" className="fill-foreground text-[12px]">
                <tspan x={X.left - 8} dy="-0.2em" className="font-medium">
                  {n.label}
                </tspan>
                <tspan x={X.left - 8} dy="1.2em" className="fill-muted-foreground tabular-nums">
                  {formatMoney(n.amount, currency)}
                </tspan>
              </text>
            </g>
          ))}
          {R.map((n) => (
            <g key={n.key}>
              <rect x={X.right} y={n.y} width={BAR} height={n.h} rx={2} className="fill-foreground/70" />
              <text x={X.right + BAR + 8} y={labelY(n)} className="fill-foreground text-[12px]">
                <tspan x={X.right + BAR + 8} dy="-0.2em" className="font-medium">
                  {n.label}
                </tspan>
                <tspan x={X.right + BAR + 8} dy="1.2em" className="fill-muted-foreground tabular-nums">
                  {formatMoney(n.amount, currency)}
                </tspan>
              </text>
            </g>
          ))}
        </svg>
        </div>
      </CardContent>
    </Card>
  );
}
