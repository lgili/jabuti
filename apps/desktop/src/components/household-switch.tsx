import { Button } from "@/components/ui/button";
import { t } from "@/lib/i18n";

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
  const options: [string | null, string][] = [[null, t("Everyone")], ...people.map((p): [string, string] => [p, p]), ["shared", t("Shared")]];
  return (
    <div className="flex gap-1" role="group" aria-label={t("Whose money")}>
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
