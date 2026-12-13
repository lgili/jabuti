import { formatMoney, isNegative } from "@/lib/format";
import { cn } from "@/lib/utils";

/**
 * `flow` (default, transactions): money in is green with "+", spending stays neutral, so a list
 * of purchases doesn't shout. `balance`: always neutral.
 */
export function Amount({
  value,
  currency,
  className,
  tone = "flow",
}: {
  value: string;
  currency: string;
  className?: string;
  tone?: "flow" | "balance";
}) {
  const income = tone === "flow" && !isNegative(value) && Number(value) !== 0;
  return (
    <span className={cn("tabular-nums", income && "text-positive", className)}>
      {income && "+"}
      {formatMoney(value, currency)}
    </span>
  );
}
