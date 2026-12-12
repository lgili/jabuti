import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type { Category, CategoryKind } from "@/lib/api";
import { cn } from "@/lib/utils";

const GROUPS: [CategoryKind, string][] = [
  ["expense", "Expenses"],
  ["income", "Income"],
  ["transfer", "Transfers"],
];
// Radix Select can't use "" as a value.
const NONE = "none";

export function CategorySelect({
  categories,
  value,
  onChange,
  allowNone = false,
  className,
}: {
  categories: Category[];
  value: string | null;
  onChange: (id: string | null) => void;
  allowNone?: boolean;
  className?: string;
}) {
  return (
    // "" shows the placeholder.
    <Select value={value ?? (allowNone ? NONE : "")} onValueChange={(v) => onChange(v === NONE ? null : v)}>
      <SelectTrigger size="sm" className={cn("w-48", value === null && "text-muted-foreground", className)}>
        <SelectValue placeholder="Category" />
      </SelectTrigger>
      <SelectContent>
        {allowNone && <SelectItem value={NONE}>Uncategorized</SelectItem>}
        {GROUPS.map(([kind, label]) => {
          const items = categories.filter((c) => c.kind === kind);
          return (
            items.length > 0 && (
              <SelectGroup key={kind}>
                <SelectLabel>{label}</SelectLabel>
                {items.map((c) => (
                  <SelectItem key={c.id} value={c.id}>
                    {c.name}
                  </SelectItem>
                ))}
              </SelectGroup>
            )
          );
        })}
      </SelectContent>
    </Select>
  );
}
