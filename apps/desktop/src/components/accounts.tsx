import { CreditCard, EyeOff, Landmark, type LucideIcon, Pencil, PiggyBank, TrendingUp, Wallet } from "lucide-react";
import { type FormEvent, useState } from "react";

import { Amount } from "@/components/amount";
import { CardOutlook } from "@/components/card-outlook";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { type Account, type AccountKind, api, type CardBill, type CardOutlook as Outlook } from "@/lib/api";
import { formatDate, formatMoney } from "@/lib/format";
import { t, tName } from "@/lib/i18n";

// Radix Select can't use "" as a value.
const SHARED = "__shared";

const KIND_ICON: Record<AccountKind, LucideIcon> = {
  checking: Landmark,
  savings: PiggyBank,
  credit_card: CreditCard,
  investment: TrendingUp,
  cash: Wallet,
};

const KIND_LABEL: Record<AccountKind, string> = {
  checking: t("Checking"),
  savings: t("Savings"),
  credit_card: t("Credit card"),
  investment: t("Investments"),
  cash: t("Cash"),
};

function Balance({ a, bill }: { a: Account; bill?: CardBill }) {
  if (!bill)
    return (
      <Amount
        value={a.balance}
        currency={a.currency}
        tone="balance"
        className="text-right font-medium whitespace-nowrap max-sm:order-1 sm:w-36"
      />
    );
  // A card's bill needs the width: on the phone it gets its own line.
  return (
    <div className="text-right max-sm:order-1 max-sm:basis-full max-sm:pl-13 max-sm:text-left">
      <p className="font-medium tabular-nums">
        {t("Bill")} {formatMoney(bill.total, a.currency)}{" "}
        <span className="text-muted-foreground font-normal">
          · {t("due {date}", { date: formatDate(bill.due_date) })}
        </span>
      </p>
      <p className="text-muted-foreground text-xs tabular-nums">
        {t("{amount} limit used, incl. open cycle and future installments", {
          amount: formatMoney(a.balance.replace("-", ""), a.currency),
        })}
      </p>
    </div>
  );
}

function Row({
  a,
  bill,
  outlook,
  owner,
  people,
  onChanged,
}: {
  a: Account;
  bill?: CardBill;
  outlook?: Outlook;
  owner?: string;
  people: string[];
  onChanged: () => void;
}) {
  const [editing, setEditing] = useState(false);
  const KindIcon = KIND_ICON[a.kind];
  const [error, setError] = useState<string | null>(null);
  const save = (name: string | null, hidden: boolean) =>
    api
      .setAccountPrefs(a.id, name, hidden)
      .then(() => {
        setEditing(false);
        onChanged();
      })
      .catch((e) => setError(String(e)));

  const rename = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    save(String(new FormData(e.currentTarget).get("name") ?? ""), false);
  };

  return (
    <div>
    <div className="group flex flex-wrap items-center justify-between gap-x-4 gap-y-2 px-4 py-4 sm:flex-nowrap sm:px-6">
      <span className="bg-accent text-primary flex size-9 shrink-0 items-center justify-center rounded-full">
        <KindIcon className="size-4" aria-hidden />
      </span>
      <div className="min-w-0 flex-1">
        {editing ? (
          <form onSubmit={rename} className="flex items-center gap-2">
            <Input name="name" defaultValue={a.name} className="h-8 min-w-0 sm:w-72" autoFocus />
            <Button type="submit" size="sm">
              {t("Save")}
            </Button>
            <Button type="button" size="sm" variant="ghost" onClick={() => setEditing(false)}>
              {t("Cancel")}
            </Button>
          </form>
        ) : (
          <p className="truncate font-medium">{tName(a.name)}</p>
        )}
        <p className="text-muted-foreground text-sm">{a.institution}</p>
        {error && <p className="text-sm text-red-600 dark:text-red-400">{error}</p>}
      </div>
      <div className="flex items-center gap-3 max-sm:order-2 max-sm:basis-full max-sm:pl-13">
        <div className="flex opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100 max-sm:order-last max-sm:opacity-100">
          <Button size="icon" variant="ghost" aria-label={t("Rename {name}", { name: a.name })} onClick={() => setEditing(true)}>
            <Pencil />
          </Button>
          <Button size="icon" variant="ghost" aria-label={t("Hide {name}", { name: a.name })} onClick={() => save(a.name, true)}>
            <EyeOff />
          </Button>
        </div>
        {people.length > 0 && (
          <Select
            value={owner ?? SHARED}
            onValueChange={(v) =>
              api
                .setAccountOwner(a.id, v === SHARED ? null : v)
                .then(onChanged)
                .catch((e) => setError(String(e)))
            }
          >
            <SelectTrigger size="sm" className="w-28" aria-label={t("Whose is {name}", { name: a.name })}>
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
        )}
        <Badge variant="secondary" className="max-sm:hidden">
          {KIND_LABEL[a.kind]}
        </Badge>
      </div>
      <Balance a={a} bill={bill} />
    </div>
    {outlook && <CardOutlook outlook={outlook} currency={a.currency} onChanged={onChanged} onError={setError} />}
    </div>
  );
}

export function Accounts({
  accounts,
  hidden,
  bills,
  cards,
  owners,
  people,
  onChanged,
}: {
  accounts: Account[];
  hidden: Account[];
  bills: CardBill[];
  cards: Outlook[];
  owners: Record<string, string>;
  people: string[];
  onChanged: () => void;
}) {
  const [showHidden, setShowHidden] = useState(false);
  return (
    <Card className="gap-0 divide-y py-0">
      {accounts.map((a) => (
        <Row
          key={a.id}
          a={a}
          bill={bills.find((b) => b.account_id === a.id)}
          outlook={cards.find((c) => c.account_id === a.id)}
          owner={owners[a.id]}
          people={people}
          onChanged={onChanged}
        />
      ))}
      {hidden.length > 0 && (
        <div className="px-6 py-3 text-sm">
          <button type="button" className="text-muted-foreground hover:underline" onClick={() => setShowHidden((v) => !v)}>
            {t(showHidden ? "Hide {n} hidden (not counted in totals)" : "Show {n} hidden (not counted in totals)", {
              n: hidden.length,
            })}
          </button>
          {showHidden &&
            hidden.map((a) => (
              <div key={a.id} className="text-muted-foreground mt-2 flex items-center justify-between gap-4">
                <span>
                  {tName(a.name)} · {a.institution}
                </span>
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => api.setAccountPrefs(a.id, a.name, false).then(onChanged)}
                >
                  {t("Show again")}
                </Button>
              </div>
            ))}
        </div>
      )}
    </Card>
  );
}
