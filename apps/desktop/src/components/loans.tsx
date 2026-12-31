import { HandCoins, Landmark, Pencil, Plus, TriangleAlert } from "lucide-react";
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
import { api, type ExtraEffect, type LoanLine } from "@/lib/api";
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

const EFFECTS = [
  ["term", t("Shorter term")],
  ["installment", t("Smaller installments")],
] as const;

/** An extra payment on a loan: see what it changes, then record it. */
function ExtraForm({
  line,
  onDone,
  onCancel,
  onError,
}: {
  line: LoanLine;
  onDone: () => void;
  onCancel: () => void;
  onError: (e: string) => void;
}) {
  const cur = line.loan.currency;
  const [amount, setAmount] = useState("");
  const [date, setDate] = useState(() =>
    new Date().toLocaleDateString("en-CA"),
  );
  const [effect, setEffect] = useState<"term" | "installment">("term");
  const [preview, setPreview] = useState<ExtraEffect | null>(null);
  const input = { loan: line.loan.id, date, amount, effect };
  // A preview is of what was typed: any change drops it.
  const change =
    <T,>(set: (v: T) => void) =>
    (v: T) => {
      set(v);
      setPreview(null);
    };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    api
      .addLoanExtra(input)
      .then(onDone)
      .catch((err) => onError(String(err)));
  };
  const see = () =>
    api
      .previewLoanExtra(input)
      .then(setPreview)
      .catch((err) => onError(String(err)));
  const id = `extra-${line.loan.id}`;

  return (
    <form onSubmit={submit} className="space-y-3 border-t pt-3">
      <div className="grid gap-3 sm:grid-cols-2">
        <div className="space-y-2">
          <Label htmlFor={`${id}-amount`}>{t("Extra payment")}</Label>
          <Input
            id={`${id}-amount`}
            value={amount}
            onChange={(e) => change(setAmount)(e.target.value)}
            inputMode="decimal"
            placeholder="5.000,00"
            autoFocus
            required
            {...RAW}
          />
        </div>
        <div className="space-y-2">
          <Label htmlFor={`${id}-date`}>{t("Paid on")}</Label>
          <Input
            id={`${id}-date`}
            type="date"
            value={date}
            onChange={(e) => change(setDate)(e.target.value)}
            required
          />
        </div>
      </div>
      <div
        className="bg-muted inline-flex rounded-lg p-1 text-sm"
        role="radiogroup"
        aria-label={t("What the payment shortens")}
      >
        {EFFECTS.map(([value, label]) => (
          <button
            key={value}
            type="button"
            role="radio"
            aria-checked={effect === value}
            onClick={() => change(setEffect)(value)}
            className={cn(
              "rounded-md px-3 py-1.5",
              effect === value
                ? "bg-background font-medium shadow-sm"
                : "text-muted-foreground",
            )}
          >
            {label}
          </button>
        ))}
      </div>
      {preview && (
        <p role="status" className="bg-muted/50 rounded-lg p-3 text-sm">
          {[
            !preview.last_due && t("It pays the loan off."),
            t("{amount} less interest.", {
              amount: formatMoney(preview.saved.interest, cur),
            }),
            preview.last_due &&
              preview.saved.months > 0 &&
              t("Ends {end}; installments spared: {n}.", {
                end: monthYear(preview.last_due),
                n: preview.saved.months,
              }),
            preview.payment &&
              preview.payment_before &&
              preview.payment !== preview.payment_before &&
              t("The next installment goes from {before} to {after}.", {
                before: formatMoney(preview.payment_before, cur),
                after: formatMoney(preview.payment, cur),
              }),
          ]
            .filter(Boolean)
            .join(" ")}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <Button type="button" variant="outline" size="sm" onClick={see}>
          {t("See what it changes")}
        </Button>
        <Button type="submit" size="sm">
          {t("Record payment")}
        </Button>
        <Button type="button" variant="ghost" size="sm" onClick={onCancel}>
          {t("Cancel")}
        </Button>
      </div>
    </form>
  );
}

function LoanCard({
  line,
  onEdit,
  onChanged,
  onError,
}: {
  line: LoanLine;
  onEdit: () => void;
  onChanged: () => void;
  onError: (e: string) => void;
}) {
  const l = line.loan;
  const cur = l.currency;
  // Extra payments can end the loan in fewer installments than the contract says.
  const months = line.schedule.length;
  const done = !line.next;
  const [paying, setPaying] = useState(false);
  const [confirm, setConfirm] = useState<string | null>(null);
  const mark = (paid: boolean) =>
    api
      .markLoanInstallment(l.id, paid)
      .then(onChanged)
      .catch((err) => onError(String(err)));
  const remove = (id: string) =>
    confirm === id
      ? api
          .deleteLoanExtra(id)
          .then(onChanged)
          .catch((err) => onError(String(err)))
      : setConfirm(id);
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
        aria-valuemax={months}
        aria-valuenow={line.paid}
        aria-label={t("{paid} of {months} installments paid", {
          paid: line.paid,
          months,
        })}
      >
        <div
          className={cn(
            "h-full rounded-full",
            done ? "bg-positive" : "bg-primary",
          )}
          style={{ width: `${done ? 100 : (line.paid / months) * 100}%` }}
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
            months,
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
      {line.overdue > 0 && line.overdue_since && (
        <div className="flex items-start gap-2 text-sm">
          <TriangleAlert
            className="mt-0.5 size-4 shrink-0 text-amber-600"
            aria-hidden
          />
          <div className="min-w-0 flex-1 space-y-2">
            <p>
              {t(
                "Installments overdue: {n}, since {date}: {amount}. The bank's fine and late interest aren't included.",
                {
                  n: line.overdue,
                  date: shortDate(line.overdue_since),
                  amount: formatMoney(line.overdue_amount, cur),
                },
              )}
            </p>
            <Button variant="outline" size="sm" onClick={() => mark(true)}>
              {t("I paid one")}
            </Button>
          </div>
        </div>
      )}
      {l.extras.length > 0 && (
        <div className="space-y-1 text-xs">
          <p className="text-muted-foreground">
            {t(
              "Extra payments: {amount} less interest, installments spared: {n}.",
              {
                amount: formatMoney(line.saved_interest, cur),
                n: line.saved_months,
              },
            )}
          </p>
          <ul>
            {l.extras.map((e) => (
              <li key={e.id} className="flex items-center gap-2">
                <span className="flex-1 tabular-nums">
                  {formatMoney(e.amount, cur)}
                  <span className="text-muted-foreground">
                    {" · "}
                    {shortDate(e.date)}
                    {" · "}
                    {e.effect === "term"
                      ? t("Shorter term")
                      : t("Smaller installments")}
                  </span>
                </span>
                <Button
                  variant={confirm === e.id ? "destructive" : "ghost"}
                  size="sm"
                  className="h-7 text-xs"
                  onClick={() => remove(e.id)}
                >
                  {confirm === e.id ? t("Remove this payment?") : t("Remove")}
                </Button>
              </li>
            ))}
          </ul>
        </div>
      )}
      {paying ? (
        <ExtraForm
          line={line}
          onDone={() => {
            setPaying(false);
            onChanged();
          }}
          onCancel={() => setPaying(false)}
          onError={onError}
        />
      ) : (
        !done && (
          <div className="flex flex-wrap gap-2">
            <Button variant="outline" size="sm" onClick={() => setPaying(true)}>
              <HandCoins /> {t("Extra payment")}
            </Button>
            {/* shortcut: the very last installment can't be marked once its date has
                passed (the loan shows as paid off); add it if someone needs it. */}
            {line.overdue === 0 && line.paid > 0 && (
              <Button variant="ghost" size="sm" onClick={() => mark(false)}>
                {t("I didn't pay the last installment")}
              </Button>
            )}
          </div>
        )
      )}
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
              onChanged={onChanged}
              onError={onError}
            />
          ),
        )}
      </div>
    </section>
  );
}
