import { Landmark, Pencil, Plus } from "lucide-react";
import { type FormEvent, useState } from "react";

import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { api, type LoanLine } from "@/lib/api";
import { formatMoney } from "@/lib/format";
import { locale, t } from "@/lib/i18n";
import { cn } from "@/lib/utils";

const RAW = {
  autoCapitalize: "off",
  autoCorrect: "off",
  spellCheck: false,
} as const;
const SHARED = "__shared__";

const monthYear = (iso: string) =>
  new Intl.DateTimeFormat(locale, {
    month: "long",
    year: "numeric",
    timeZone: "UTC",
  }).format(new Date(iso));
const shortDate = (iso: string) =>
  new Intl.DateTimeFormat(locale, {
    day: "numeric",
    month: "short",
    year: "numeric",
    timeZone: "UTC",
  }).format(new Date(iso));
/** "0.0139" -> "1,39%" (rates need two decimals). */
const rateText = (fraction: string) =>
  new Intl.NumberFormat(locale, {
    style: "percent",
    maximumFractionDigits: 2,
  }).format(Number(fraction));
/** "0.0139" -> "1,39" for the rate field (display only; Rust parses it back). */
const percentText = (fraction: string) => {
  const text = String(Number((Number(fraction) * 100).toFixed(4)));
  return locale === "pt-BR" ? text.replace(".", ",") : text;
};

function LoanForm({
  line,
  people,
  owner,
  currency,
  onDone,
  onError,
}: {
  line: LoanLine | null;
  people: string[];
  owner: string | null;
  currency: string;
  onDone: () => void;
  onError: (e: string) => void;
}) {
  const l = line?.loan;
  const [name, setName] = useState(l?.name ?? "");
  const [principal, setPrincipal] = useState(l?.principal ?? "");
  const [rate, setRate] = useState(l ? percentText(l.monthly_rate) : "");
  const [yearly, setYearly] = useState(false);
  const [months, setMonths] = useState(String(l?.months ?? 48));
  const [firstDue, setFirstDue] = useState(l?.first_due ?? "");
  const [system, setSystem] = useState<"price" | "sac">(l?.system ?? "price");
  const [who, setWho] = useState(
    l ? (l.owner ?? SHARED) : owner && people.includes(owner) ? owner : SHARED,
  );
  const [confirm, setConfirm] = useState(false);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    api
      .setLoan({
        id: l?.id ?? null,
        name,
        owner: who === SHARED ? null : who,
        currency: l?.currency ?? currency,
        principal,
        rate,
        yearly,
        months: Number(months),
        first_due: firstDue,
        system,
      })
      .then(onDone)
      .catch((err) => onError(String(err)));
  };
  const remove = () => {
    if (!l) return;
    if (!confirm) return setConfirm(true);
    api
      .deleteLoan(l.id)
      .then(onDone)
      .catch((err) => onError(String(err)));
  };

  return (
    <form onSubmit={submit} className="space-y-4">
      <div className="grid gap-4 sm:grid-cols-2">
        <div className="space-y-2">
          <Label htmlFor="loan-name">{t("Name")}</Label>
          <Input
            id="loan-name"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder={t("e.g. Car financing, house, personal loan")}
            maxLength={60}
            autoFocus={!l}
            required
          />
        </div>
        <div className="space-y-2">
          <Label htmlFor="loan-principal">{t("Amount borrowed")}</Label>
          <Input
            id="loan-principal"
            value={principal}
            onChange={(e) => setPrincipal(e.target.value)}
            inputMode="decimal"
            placeholder="45.000,00"
            required
            {...RAW}
          />
        </div>
        <div className="space-y-2">
          <Label htmlFor="loan-rate">{t("Interest rate (%)")}</Label>
          <div className="flex gap-2">
            <Input
              id="loan-rate"
              value={rate}
              onChange={(e) => setRate(e.target.value)}
              inputMode="decimal"
              placeholder={yearly ? "18" : "1,39"}
              required
              {...RAW}
            />
            <Select
              value={yearly ? "year" : "month"}
              onValueChange={(v) => setYearly(v === "year")}
            >
              <SelectTrigger
                className="w-36 shrink-0"
                aria-label={t("Rate period")}
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="month">{t("per month")}</SelectItem>
                <SelectItem value="year">{t("per year")}</SelectItem>
              </SelectContent>
            </Select>
          </div>
        </div>
        <div className="space-y-2">
          <Label htmlFor="loan-months">{t("Installments")}</Label>
          <Input
            id="loan-months"
            type="number"
            min={1}
            max={600}
            value={months}
            onChange={(e) => setMonths(e.target.value)}
            required
          />
        </div>
        <div className="space-y-2">
          <Label htmlFor="loan-first">{t("First installment due")}</Label>
          <Input
            id="loan-first"
            type="date"
            value={firstDue}
            onChange={(e) => setFirstDue(e.target.value)}
            required
          />
        </div>
        {people.length > 0 && (
          <div className="space-y-2">
            <Label htmlFor="loan-owner">{t("Whose")}</Label>
            <Select value={who} onValueChange={setWho}>
              <SelectTrigger id="loan-owner" className="w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {people.map((p) => (
                  <SelectItem key={p} value={p}>
                    {p}
                  </SelectItem>
                ))}
                <SelectItem value={SHARED}>{t("Shared")}</SelectItem>
              </SelectContent>
            </Select>
          </div>
        )}
      </div>

      <fieldset className="space-y-2">
        <legend className="mb-2 text-sm font-medium">
          {t("Amortization system")}
        </legend>
        <div
          className="bg-muted inline-flex rounded-lg p-1 text-sm"
          role="radiogroup"
          aria-label={t("Amortization system")}
        >
          {(
            [
              ["price", t("Price (fixed installment)")],
              ["sac", t("SAC (installments shrink)")],
            ] as const
          ).map(([value, label]) => (
            <button
              key={value}
              type="button"
              role="radio"
              aria-checked={system === value}
              onClick={() => setSystem(value)}
              className={cn(
                "rounded-md px-3 py-1.5",
                system === value
                  ? "bg-background font-medium shadow-sm"
                  : "text-muted-foreground",
              )}
            >
              {label}
            </button>
          ))}
        </div>
        <p className="text-muted-foreground text-xs">
          {t(
            "Car and personal loans are usually Price; house financing is usually SAC. It's in the contract.",
          )}
        </p>
      </fieldset>

      <div className="flex flex-wrap gap-2">
        <Button type="submit">{t("Save")}</Button>
        <Button type="button" variant="ghost" onClick={onDone}>
          {t("Cancel")}
        </Button>
        {l && (
          <Button
            type="button"
            variant="ghost"
            className="text-red-600 sm:ml-auto dark:text-red-400"
            onClick={remove}
          >
            {confirm ? t("Confirm: delete this loan") : t("Delete loan")}
          </Button>
        )}
      </div>
    </form>
  );
}

function LoanCard({ line, onEdit }: { line: LoanLine; onEdit: () => void }) {
  const l = line.loan;
  const cur = l.currency;
  const done = line.paid >= l.months;
  return (
    <Card className="gap-3 px-5 py-4">
      <div className="flex items-start gap-3">
        <span className="bg-accent text-primary flex size-9 shrink-0 items-center justify-center rounded-full">
          <Landmark className="size-4.5" aria-hidden />
        </span>
        <div className="min-w-0 flex-1">
          <h3 className="truncate font-semibold">{l.name}</h3>
          <p className="text-muted-foreground text-xs">
            {[
              l.system === "price" ? "Price" : "SAC",
              t("{rate} a month ({yearly} a year)", {
                rate: rateText(l.monthly_rate),
                yearly: rateText(line.yearly_rate),
              }),
              l.owner,
            ]
              .filter(Boolean)
              .join(" · ")}
          </p>
        </div>
        <Button
          variant="ghost"
          size="icon"
          className="text-muted-foreground -mt-1 -mr-2"
          onClick={onEdit}
          aria-label={t("Edit {name}", { name: l.name })}
        >
          <Pencil />
        </Button>
      </div>
      <div
        className="bg-muted h-2 overflow-hidden rounded-full"
        role="progressbar"
        aria-valuemin={0}
        aria-valuemax={l.months}
        aria-valuenow={line.paid}
        aria-label={t("{paid} of {months} installments paid", {
          paid: line.paid,
          months: l.months,
        })}
      >
        <div
          className={cn(
            "h-full rounded-full",
            done ? "bg-positive" : "bg-primary",
          )}
          style={{ width: `${Math.min(line.paid / l.months, 1) * 100}%` }}
        />
      </div>
      <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1 text-sm">
        <span className="tabular-nums">
          <span className="font-medium">{formatMoney(line.balance, cur)}</span>
          <span className="text-muted-foreground"> {t("still owed")}</span>
        </span>
        <span className="text-muted-foreground">
          {t("{paid} of {months} installments paid", {
            paid: line.paid,
            months: l.months,
          })}
        </span>
      </div>
      <p className="text-muted-foreground text-xs">
        {line.next
          ? t("Next: {amount} on {date} · ends {end}", {
              amount: formatMoney(line.next.payment, cur),
              date: shortDate(line.next.due),
              end: monthYear(line.last_due),
            })
          : t("Paid off")}
        {Number(line.interest_left) > 0 &&
          " · " +
            t("{amount} of interest still to pay", {
              amount: formatMoney(line.interest_left, cur),
            })}
      </p>
    </Card>
  );
}

/** Loans and financing typed from the contract; what's owed comes off the net worth. */
export function Loans({
  loans,
  people,
  owner,
  currency,
  onChanged,
  onError,
}: {
  loans: LoanLine[];
  people: string[];
  owner: string | null;
  currency: string;
  onChanged: () => void;
  onError: (e: string) => void;
}) {
  // null = closed, "new" = adding, or the id being edited.
  const [editing, setEditing] = useState<string | null>(null);
  const done = () => {
    setEditing(null);
    onChanged();
  };
  const form = (line: LoanLine | null) => (
    <Card className="px-5 py-5">
      <LoanForm
        key={line?.loan.id ?? "new"}
        line={line}
        people={people}
        owner={owner}
        currency={currency}
        onDone={done}
        onError={onError}
      />
    </Card>
  );
  return (
    <section className="space-y-3">
      <div className="flex flex-wrap items-end justify-between gap-2">
        <div>
          <h2 className="font-semibold">{t("Loans and financing")}</h2>
          <p className="text-muted-foreground text-sm">
            {t(
              "Typed from the contract. What you still owe comes off the net worth, and installments show on the calendar.",
            )}
          </p>
        </div>
        {editing !== "new" && (
          <Button variant="outline" size="sm" onClick={() => setEditing("new")}>
            <Plus /> {t("New loan")}
          </Button>
        )}
      </div>
      {editing === "new" && form(null)}
      <div className="grid gap-4 lg:grid-cols-2">
        {loans.map((line) =>
          editing === line.loan.id ? (
            <div key={line.loan.id} className="lg:col-span-2">
              {form(line)}
            </div>
          ) : (
            <LoanCard
              key={line.loan.id}
              line={line}
              onEdit={() => setEditing(line.loan.id)}
            />
          ),
        )}
      </div>
    </section>
  );
}
