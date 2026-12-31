import { Hash, Pencil } from "lucide-react";
import { type FormEvent, useState } from "react";

import { CategoryIcon } from "@/components/category-icon";
import { CategorySelect } from "@/components/category-select";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { api, type BudgetLine, type Category } from "@/lib/api";
import { formatMoney, isNegative } from "@/lib/format";
import { locale, t } from "@/lib/i18n";
import { cn } from "@/lib/utils";

const RAW = { autoCapitalize: "off", autoCorrect: "off", spellCheck: false } as const;

/** Today's day within `month` ("YYYY-MM-01") and the month's length, for the pace marker. */
function monthDay(month: string): { day: number; days: number } {
  const [y, m] = month.split("-").map(Number);
  const days = new Date(y, m, 0).getDate();
  const now = new Date();
  return { day: now.getFullYear() === y && now.getMonth() + 1 === m ? now.getDate() : days, days };
}

function BudgetForm({
  initial,
  onSave,
  onRemove,
  onCancel,
}: {
  initial: string;
  onSave: (amount: string) => void;
  onRemove?: () => void;
  onCancel: () => void;
}) {
  const [amount, setAmount] = useState(initial);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    onSave(amount);
  };
  return (
    <form onSubmit={submit} className="flex items-center gap-1.5">
      <Input
        autoFocus
        value={amount}
        onChange={(e) => setAmount(e.target.value)}
        onKeyDown={(e) => e.key === "Escape" && onCancel()}
        placeholder={t("Monthly limit")}
        inputMode="decimal"
        className="h-8 w-28"
        aria-label={t("Monthly limit")}
        {...RAW}
      />
      <Button type="submit" size="sm">
        {t("Save")}
      </Button>
      {onRemove && (
        <Button type="button" size="sm" variant="ghost" onClick={onRemove}>
          {t("Remove")}
        </Button>
      )}
    </form>
  );
}

/** A tag and its limit, typed together; `tags` are the ones already in use. */
function TagForm({
  tags,
  onSave,
}: {
  tags: string[];
  onSave: (tag: string, amount: string, whole: boolean) => void;
}) {
  const [tag, setTag] = useState("");
  const [amount, setAmount] = useState("");
  const [whole, setWhole] = useState(false);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    onSave(tag, amount, whole);
  };
  return (
    <form onSubmit={submit} className="flex flex-wrap items-center gap-1.5">
      <Input
        value={tag}
        onChange={(e) => setTag(e.target.value)}
        placeholder={t("Tag, e.g. trip")}
        list="budget-tags"
        className="h-8 w-full sm:w-56"
        aria-label={t("Tag")}
        {...RAW}
      />
      <datalist id="budget-tags">
        {tags.map((x) => (
          <option key={x} value={x} />
        ))}
      </datalist>
      <Input
        value={amount}
        onChange={(e) => setAmount(e.target.value)}
        placeholder={t("Limit")}
        inputMode="decimal"
        className="h-8 w-32"
        aria-label={t("Limit")}
        {...RAW}
      />
      <Select value={whole ? "whole" : "month"} onValueChange={(v) => setWhole(v === "whole")}>
        <SelectTrigger size="sm" className="w-32" aria-label={t("What the limit is for")}>
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="month">{t("each month")}</SelectItem>
          <SelectItem value="whole">{t("in total")}</SelectItem>
        </SelectContent>
      </Select>
      <Button type="submit" size="sm" disabled={!tag.trim() || !amount.trim()}>
        {t("Save")}
      </Button>
    </form>
  );
}

function Row({
  line,
  name,
  category,
  progress,
  maxSpent,
  editing,
  onEdit,
  onSave,
  onRemove,
  onCancel,
}: {
  line: BudgetLine;
  name: string;
  category?: Category;
  progress: number;
  maxSpent: number;
  editing: boolean;
  onEdit: () => void;
  onSave: (amount: string) => void;
  onRemove: () => void;
  onCancel: () => void;
}) {
  const cur = line.currency;
  // Number() only for bar proportions, never for money shown to the user.
  const ratio = line.limit ? Number(line.spent) / Number(line.limit) : Number(line.spent) / maxSpent;
  const over = line.remaining !== null && isNegative(line.remaining);
  // A limit for all time has no pace to be ahead of.
  const ahead = line.limit !== null && !line.whole && !over && ratio > progress;
  // Uncategorized spending has no budget to set.
  const filed = line.category_id !== null || line.tag !== null;

  return (
    <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-4 gap-y-2 text-sm sm:grid-cols-[13rem_1fr_14rem]">
      <span className={cn("flex min-w-0 items-center gap-3", !filed && "text-muted-foreground")}>
        {line.tag ? (
          <span className="bg-muted text-foreground/70 flex size-8 shrink-0 items-center justify-center rounded-full">
            <Hash className="size-4" aria-hidden />
          </span>
        ) : (
          <CategoryIcon category={category} className="size-8" />
        )}
        <span className="truncate">{name}</span>
      </span>
      <div className="bg-muted relative h-2 rounded-full max-sm:order-last max-sm:col-span-2">
        <div
          className={cn(
            "h-full rounded-full",
            !line.limit && (line.category_id ? "bg-primary/40" : "bg-muted-foreground/30"),
            line.limit && "bg-primary",
            ahead && "bg-amber-500",
            over && "bg-red-500",
          )}
          style={{ width: `${Math.min(ratio, 1) * 100}%` }}
        />
        {line.limit && !line.whole && (
          <div
            className="bg-foreground/50 absolute -top-1 h-4 w-px"
            style={{ left: `${progress * 100}%` }}
            title={t("How much of the month has passed")}
          />
        )}
      </div>
      {editing ? (
        <div className="max-sm:col-span-2">
          <BudgetForm initial={line.limit ?? ""} onSave={onSave} onRemove={line.limit ? onRemove : undefined} onCancel={onCancel} />
        </div>
      ) : (
        <div className="group flex items-center justify-end gap-2">
          <div className="text-right tabular-nums">
            <span className="font-medium">{formatMoney(line.spent, cur)}</span>
            {line.limit && (
              <span className="text-muted-foreground">
                {" "}
                {t(line.whole ? "of {amount} in total" : "of {amount}", { amount: formatMoney(line.limit, cur) })}
              </span>
            )}
            {line.remaining !== null && (
              <p className={cn("text-xs", over ? "text-red-600 dark:text-red-400" : "text-muted-foreground")}>
                {over
                  ? t("{amount} over", { amount: formatMoney(line.remaining.replace("-", ""), cur) })
                  : t("{amount} left", { amount: formatMoney(line.remaining, cur) })}
              </p>
            )}
          </div>
          {filed ? (
            <button
              type="button"
              onClick={onEdit}
              className="text-muted-foreground hover:text-foreground opacity-0 transition-opacity group-hover:opacity-100 focus-visible:opacity-100 max-sm:opacity-100"
              aria-label={t(line.limit ? "Edit budget for {name}" : "Set budget for {name}", { name })}
            >
              <Pencil className="size-3.5" />
            </button>
          ) : (
            <span className="w-3.5" aria-hidden />
          )}
        </div>
      )}
    </div>
  );
}

export function Spending({
  month,
  spending,
  total,
  budgetTotal,
  tagSpending,
  tags,
  categories,
  onChanged,
}: {
  month: string;
  spending: BudgetLine[];
  total: Record<string, string>;
  budgetTotal: Record<string, string>;
  tagSpending: BudgetLine[];
  tags: string[];
  categories: Category[];
  onChanged: () => void;
}) {
  const [editing, setEditing] = useState<string | null>(null);
  const [adding, setAdding] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const name = new Map(categories.map((c) => [c.id, t(c.name)]));
  const monthName = new Intl.DateTimeFormat(locale, { month: "long", timeZone: "UTC" }).format(new Date(month));
  const { day, days } = monthDay(month);
  const progress = day / days;
  const currencies = [...new Set(spending.map((s) => s.currency))];
  // shortcut: new budgets use the main spending currency (BRL by default); add a picker for multi-currency budgets.
  const mainCurrency = Object.keys(total)[0] ?? "BRL";
  const expenseCategories = categories.filter(
    (c) => c.kind === "expense" && !spending.some((s) => s.category_id === c.id && s.limit),
  );

  // Opening, cancelling or finishing an edit clears any stale error.
  const edit = (key: string | null) => {
    setEditing(key);
    setError(null);
  };
  const pick = (categoryId: string | null) => {
    setAdding(categoryId);
    setError(null);
  };
  const done = () => {
    edit(null);
    pick(null);
    onChanged();
  };
  const save = (categoryId: string, currency: string, amount: string) =>
    api
      .setBudget(categoryId, currency, amount)
      .then(done)
      .catch((e) => setError(String(e)));
  const remove = (categoryId: string, currency: string) =>
    api
      .deleteBudget(categoryId, currency)
      .then(done)
      .catch((e) => setError(String(e)));

  return (
    <Card>
      <CardHeader>
        <CardDescription>
          {t("Spending · {month} · day {day} of {days}", { month: monthName, day, days })}
        </CardDescription>
        <CardTitle className="flex flex-wrap items-baseline gap-x-6 text-2xl tabular-nums">
          {Object.keys(total).length === 0 && <span>{formatMoney("0", mainCurrency)}</span>}
          {Object.entries(total).map(([cur, value]) => (
            <span key={cur}>
              {formatMoney(value, cur)}
              {budgetTotal[cur] && (
                <span className="text-muted-foreground text-base font-normal">
                  {" "}
                  {t("of {amount} budgeted", { amount: formatMoney(budgetTotal[cur], cur) })}
                </span>
              )}
            </span>
          ))}
        </CardTitle>
      </CardHeader>
      <CardContent className="space-y-3">
        {spending.length === 0 && <p className="text-muted-foreground text-sm">{t("No spending yet this month.")}</p>}
        {currencies.map((cur) => {
          const rows = spending.filter((s) => s.currency === cur);
          const maxSpent = Math.max(...rows.map((s) => Number(s.spent)), 1);
          return rows.map((line) => {
            const key = `${cur}-${line.category_id}`;
            return (
              <Row
                key={key}
                line={line}
                name={line.category_id ? (name.get(line.category_id) ?? "?") : t("Uncategorized")}
                category={categories.find((c) => c.id === line.category_id)}
                progress={progress}
                maxSpent={maxSpent}
                editing={editing === key}
                onEdit={() => edit(key)}
                onCancel={() => edit(null)}
                onSave={(amount) => line.category_id && save(line.category_id, cur, amount)}
                onRemove={() => line.category_id && remove(line.category_id, cur)}
              />
            );
          });
        })}
        <div className="flex flex-wrap items-center gap-2 border-t pt-4">
          <CategorySelect
            categories={expenseCategories}
            value={adding}
            onChange={pick}
            className="w-full sm:w-56"
          />
          {adding ? (
            <BudgetForm
              key={adding}
              initial=""
              onSave={(amount) => save(adding, mainCurrency, amount)}
              onCancel={() => pick(null)}
            />
          ) : (
            <span className="text-muted-foreground text-sm">{t("Pick a category to set a monthly budget")}</span>
          )}
        </div>
        <div className="space-y-3 border-t pt-4">
          <p className="text-muted-foreground text-sm">
            {t(
              "By tag: a limit on what a #tag in your notes adds up to, whatever the category. Each month, or in total for something with an end, like a trip or a renovation.",
            )}
          </p>
          {tagSpending.map((line) => {
            const tag = line.tag ?? "";
            const key = `tag-${line.currency}-${tag}`;
            const change = (call: Promise<void>) => call.then(done).catch((e) => setError(String(e)));
            return (
              <Row
                key={key}
                line={line}
                name={`#${tag}`}
                progress={progress}
                maxSpent={1}
                editing={editing === key}
                onEdit={() => edit(key)}
                onCancel={() => edit(null)}
                onSave={(amount) => change(api.setTagBudget(tag, line.currency, amount, line.whole))}
                onRemove={() => change(api.deleteTagBudget(tag, line.currency))}
              />
            );
          })}
          <TagForm
            key={tagSpending.length}
            tags={tags.filter((x) => !tagSpending.some((s) => s.tag === x))}
            onSave={(tag, amount, whole) =>
              api
                .setTagBudget(tag, mainCurrency, amount, whole)
                .then(done)
                .catch((e) => setError(String(e)))
            }
          />
        </div>
        {error && <p className="text-sm text-red-600 dark:text-red-400">{error}</p>}
      </CardContent>
    </Card>
  );
}
