import { formatMoney, isNegative } from "@/lib/format";
import { cn } from "@/lib/utils";

export function Amount({ value, currency, className }: { value: string; currency: string; className?: string }) {
  return (
    <span className={cn("tabular-nums", isNegative(value) && "text-red-600 dark:text-red-400", className)}>
      {formatMoney(value, currency)}
    </span>
  );
}
