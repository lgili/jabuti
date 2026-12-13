import { Button } from "@/components/ui/button";

/** Everyone / one person / shared: every total and list follows this choice. */
export function HouseholdSwitch({
  people,
  value,
  onChange,
}: {
  people: string[];
  value: string | null;
  onChange: (owner: string | null) => void;
}) {
  const options: [string | null, string][] = [[null, "Everyone"], ...people.map((p): [string, string] => [p, p]), ["shared", "Shared"]];
  return (
    <div className="ml-auto flex gap-1" role="group" aria-label="Whose money">
      {options.map(([v, label]) => (
        <Button
          key={label}
          size="sm"
          variant={value === v ? "default" : "ghost"}
          aria-pressed={value === v}
          onClick={() => onChange(v)}
        >
          {label}
        </Button>
      ))}
    </div>
  );
}
