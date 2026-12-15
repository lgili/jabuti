import { LifeBuoy, Pencil, Plus, Target } from "lucide-react";
import { type FormEvent, useState } from "react";

import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { type Account, api, type GoalLine } from "@/lib/api";
import { formatMoney } from "@/lib/format";
import { locale, t, tName } from "@/lib/i18n";
import { cn } from "@/lib/utils";

const RAW = { autoCapitalize: "off", autoCorrect: "off", spellCheck: false } as const;

/** "dezembro de 2027". */
const monthYear = (iso: string) =>
  new Intl.DateTimeFormat(locale, { month: "long", year: "numeric", timeZone: "UTC" }).format(new Date(iso));

/** Share of the goal already saved, for the bar only (never shown as money). */
export const goalRatio = (g: GoalLine) =>
  Number(g.target) > 0 ? Math.min(Math.max(Number(g.saved) / Number(g.target), 0), 1) : 0;

export function GoalBar({ line, className }: { line: GoalLine; className?: string }) {
  const done = Number(line.remaining) === 0 && Number(line.target) > 0;
  return (
    <div
      className={cn("bg-muted h-2 overflow-hidden rounded-full", className)}
      role="progressbar"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(goalRatio(line) * 100)}
      aria-label={line.goal.name}
    >
      <div
        className={cn("h-full rounded-full", done ? "bg-positive" : "bg-primary")}
        style={{ width: `${goalRatio(line) * 100}%` }}
      />
    </div>
  );
}

/** What to do next, in one line. */
export function goalStatus(line: GoalLine): string {
  const cur = line.goal.currency;
  if (Number(line.target) > 0 && Number(line.remaining) === 0) return t("Reached");
  if (line.monthly_needed && line.goal.due)
    return t("Save {amount} a month until {date}", {
      amount: formatMoney(line.monthly_needed, cur),
      date: monthYear(line.goal.due),
    });
  if (line.eta && line.monthly_pace)
    return t("At the current pace (+{amount}/month), there by {date}", {
      amount: formatMoney(line.monthly_pace, cur),
      date: monthYear(line.eta),
    });
  if (line.monthly_pace) return t("The linked accounts haven't grown in the last months");
  return t("{amount} to go", { amount: formatMoney(line.remaining, cur) });
}

function GoalForm({
  line,
  accounts,
  avgSpending,
  currency,
  onDone,
  onError,
}: {
  line: GoalLine | null;
  accounts: Account[];
  avgSpending: Record<string, string>;
  currency: string;
  onDone: () => void;
  onError: (e: string) => void;
}) {
  const g = line?.goal;
  const [emergency, setEmergency] = useState(g ? g.months !== null : false);
  const [name, setName] = useState(g?.name ?? "");
  const [target, setTarget] = useState(g?.target ?? "");
  const [months, setMonths] = useState(String(g?.months ?? 6));
  const [due, setDue] = useState(g?.due?.slice(0, 7) ?? "");
  // Ids of accounts outside this view stay linked: only the ones shown can be toggled.
  const [linked, setLinked] = useState<string[]>(g?.accounts ?? []);
  const [saved, setSaved] = useState(g && g.accounts.length === 0 ? g.saved : "");
  const [confirm, setConfirm] = useState(false);
  const cur = g?.currency ?? currency;
  const choices = accounts.filter((a) => a.kind !== "credit_card" && a.currency === cur);
  const avg = avgSpending[cur];

  const submit = (e: FormEvent) => {
    e.preventDefault();
    api
      .setGoal({
        id: g?.id ?? null,
        name: name || (emergency ? t("Emergency fund") : ""),
        currency: cur,
        target: emergency ? null : target,
        months: emergency ? Number(months) : null,
        due: due ? `${due}-01` : null,
        accounts: linked,
        saved: linked.length ? null : saved,
      })
      .then(onDone)
      .catch((err) => onError(String(err)));
  };
  const remove = () => {
    if (!g) return;
    if (!confirm) return setConfirm(true);
    api
      .deleteGoal(g.id)
      .then(onDone)
      .catch((err) => onError(String(err)));
  };

  return (
    <form onSubmit={submit} className="space-y-4">
      <div className="bg-muted inline-flex rounded-lg p-1 text-sm" role="radiogroup" aria-label={t("Kind of goal")}>
        {[
          [false, t("Goal")],
          [true, t("Emergency fund")],
        ].map(([value, label]) => (
          <button
            key={String(value)}
            type="button"
            role="radio"
            aria-checked={emergency === value}
            onClick={() => setEmergency(value as boolean)}
            className={cn(
              "rounded-md px-3 py-1.5",
              emergency === value ? "bg-background font-medium shadow-sm" : "text-muted-foreground",
            )}
          >
            {label as string}
          </button>
        ))}
      </div>

      <div className="grid gap-4 sm:grid-cols-2">
        <div className="space-y-2">
          <Label htmlFor="goal-name">{t("Name")}</Label>
          <Input
            id="goal-name"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder={emergency ? t("Emergency fund") : t("e.g. Trip, new car, house deposit")}
            maxLength={60}
            autoFocus={!g}
          />
        </div>
        {emergency ? (
          <div className="space-y-2">
            <Label htmlFor="goal-months">{t("Months of spending")}</Label>
            <Input
              id="goal-months"
              type="number"
              min={1}
              max={36}
              value={months}
              onChange={(e) => setMonths(e.target.value)}
            />
            <p className="text-muted-foreground text-xs">
              {avg
                ? t("You spend {amount} a month on average (last 3 months). 6 months is the usual advice.", {
                    amount: formatMoney(avg, cur),
                  })
                : t("Sized from your average spending, once there are a few months of transactions.")}
            </p>
          </div>
        ) : (
          <div className="space-y-2">
            <Label htmlFor="goal-target">{t("How much")}</Label>
            <Input
              id="goal-target"
              value={target}
              onChange={(e) => setTarget(e.target.value)}
              inputMode="decimal"
              placeholder="15.000,00"
              {...RAW}
            />
          </div>
        )}
        <div className="space-y-2">
          <Label htmlFor="goal-due">{t("By when (optional)")}</Label>
          <Input id="goal-due" type="month" value={due} onChange={(e) => setDue(e.target.value)} />
        </div>
      </div>

      <fieldset className="space-y-2">
        <legend className="mb-2 text-sm font-medium">{t("Where the money is")}</legend>
        {choices.length > 0 && (
          <div className="grid gap-1.5 sm:grid-cols-2">
            {choices.map((a) => (
              <label
                key={a.id}
                className="hover:bg-accent flex cursor-pointer items-center gap-2.5 rounded-md border px-3 py-2 text-sm"
              >
                <input
                  type="checkbox"
                  className="accent-primary size-4"
                  checked={linked.includes(a.id)}
                  onChange={(e) => setLinked((l) => (e.target.checked ? [...l, a.id] : l.filter((id) => id !== a.id)))}
                />
                <span className="min-w-0 flex-1 truncate">
                  {tName(a.name)} · {a.institution}
                </span>
                <span className="text-muted-foreground tabular-nums">{formatMoney(a.balance, a.currency)}</span>
              </label>
            ))}
          </div>
        )}
        {linked.length === 0 ? (
          <div className="max-w-xs space-y-2 pt-1">
            <Label htmlFor="goal-saved">{t("Saved so far")}</Label>
            <Input
              id="goal-saved"
              value={saved}
              onChange={(e) => setSaved(e.target.value)}
              inputMode="decimal"
              placeholder="0,00"
              {...RAW}
            />
            <p className="text-muted-foreground text-xs">
              {t("Or tick the accounts above, and their balances fill the goal by themselves.")}
            </p>
          </div>
        ) : (
          <p className="text-muted-foreground text-xs">
            {t("Their balances fill the goal by themselves, and their growth tells when you get there.")}
          </p>
        )}
      </fieldset>

      <div className="flex flex-wrap gap-2">
        <Button type="submit">{t("Save")}</Button>
        <Button type="button" variant="ghost" onClick={onDone}>
          {t("Cancel")}
        </Button>
        {g && (
          <Button type="button" variant="ghost" className="text-red-600 dark:text-red-400 sm:ml-auto" onClick={remove}>
            {confirm ? t("Confirm: delete this goal") : t("Delete goal")}
          </Button>
        )}
      </div>
    </form>
  );
}

function GoalCard({ line, accounts, onEdit }: { line: GoalLine; accounts: Account[]; onEdit: () => void }) {
  const g = line.goal;
  const cur = g.currency;
  const names = g.accounts.map((id) => accounts.find((a) => a.id === id)).filter((a) => a !== undefined);
  const Icon = g.months !== null ? LifeBuoy : Target;
  return (
    <Card className="gap-3 px-5 py-4">
      <div className="flex items-start gap-3">
        <span className="bg-accent text-primary flex size-9 shrink-0 items-center justify-center rounded-full">
          <Icon className="size-4.5" aria-hidden />
        </span>
        <div className="min-w-0 flex-1">
          <h2 className="truncate font-semibold">{g.name}</h2>
          <p className="text-muted-foreground text-xs">
            {g.months !== null && t("{n} months of spending", { n: g.months }) + " · "}
            {g.accounts.length === 0
              ? t("amount typed by hand")
              : names.length
                ? names.map((a) => tName(a.name)).join(", ")
                : t("{n} linked accounts", { n: g.accounts.length })}
          </p>
        </div>
        <Button
          variant="ghost"
          size="icon"
          className="text-muted-foreground -mt-1 -mr-2"
          onClick={onEdit}
          aria-label={t("Edit {name}", { name: g.name })}
        >
          <Pencil />
        </Button>
      </div>
      <GoalBar line={line} />
      <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1 text-sm">
        <span className="tabular-nums">
          <span className="font-medium">{formatMoney(line.saved, cur)}</span>
          <span className="text-muted-foreground"> {t("of {amount}", { amount: formatMoney(line.target, cur) })}</span>
        </span>
        <span className="text-muted-foreground">{goalStatus(line)}</span>
      </div>
    </Card>
  );
}

export function Goals({
  goals,
  accounts,
  avgSpending,
  currency,
  onChanged,
  onError,
}: {
  goals: GoalLine[];
  accounts: Account[];
  avgSpending: Record<string, string>;
  currency: string;
  onChanged: () => void;
  onError: (e: string) => void;
}) {
  // null = closed, "new" = adding, or the id being edited.
  const [editing, setEditing] = useState<string | null>(goals.length === 0 ? "new" : null);
  const done = () => {
    setEditing(null);
    onChanged();
  };
  const form = (line: GoalLine | null) => (
    <Card className="px-5 py-5">
      <GoalForm
        key={line?.goal.id ?? "new"}
        line={line}
        accounts={accounts}
        avgSpending={avgSpending}
        currency={currency}
        onDone={done}
        onError={onError}
      />
    </Card>
  );
  return (
    <div className="space-y-4">
      {editing === "new" ? (
        form(null)
      ) : (
        <Button onClick={() => setEditing("new")}>
          <Plus /> {t("New goal")}
        </Button>
      )}
      <div className="grid gap-4 lg:grid-cols-2">
        {goals.map((line) =>
          editing === line.goal.id ? (
            <div key={line.goal.id} className="lg:col-span-2">
              {form(line)}
            </div>
          ) : (
            <GoalCard key={line.goal.id} line={line} accounts={accounts} onEdit={() => setEditing(line.goal.id)} />
          ),
        )}
      </div>
    </div>
  );
}
