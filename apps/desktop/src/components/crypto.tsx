import { Bitcoin, Pencil, Plus } from "lucide-react";
import { type FormEvent, useState } from "react";

import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { type Account, api, type Holding } from "@/lib/api";
import { formatMoney } from "@/lib/format";
import { locale, t } from "@/lib/i18n";

const RAW = { autoCapitalize: "off", autoCorrect: "off", spellCheck: false } as const;

/** Typed quantities back the way the person writes them ("0,05"). */
const qty = (q: string | null) =>
  q ? new Intl.NumberFormat(locale, { maximumFractionDigits: 10 }).format(Number(q)) : "";

function CoinForm({
  coin,
  people,
  owner,
  onDone,
}: {
  coin: Holding | null;
  people: string[];
  owner: string | null;
  onDone: () => void;
}) {
  const [name, setName] = useState(coin?.name ?? "");
  const [quantity, setQuantity] = useState(qty(coin?.quantity ?? null));
  const [value, setValue] = useState(coin ? coin.value.replace(".", ",") : "");
  // A new coin goes to someone: the person in view, or the one picked here.
  const [who, setWho] = useState(owner ?? people[0] ?? "");
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const ask = !coin && !owner && people.length >= 2;

  const submit = (e: FormEvent) => {
    e.preventDefault();
    api
      .setCoin(owner ?? (who || null), { id: coin?.id ?? null, name, quantity, value })
      .then(onDone)
      .catch((e) => setError(String(e)));
  };

  return (
    <form onSubmit={submit} className="bg-muted/40 space-y-3 rounded-lg p-4">
      <div className="grid gap-3 sm:grid-cols-3">
        <div className="space-y-1.5">
          <Label htmlFor="coin-name">{t("Coin")}</Label>
          <Input id="coin-name" value={name} onChange={(e) => setName(e.target.value)} placeholder="BTC" {...RAW} />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="coin-quantity">{t("Quantity")}</Label>
          <Input
            id="coin-quantity"
            inputMode="decimal"
            value={quantity}
            onChange={(e) => setQuantity(e.target.value)}
            placeholder="0,05"
            {...RAW}
          />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="coin-value">{t("Worth now (R$)")}</Label>
          <Input
            id="coin-value"
            inputMode="decimal"
            value={value}
            onChange={(e) => setValue(e.target.value)}
            placeholder="25.000,00"
            {...RAW}
          />
        </div>
      </div>
      {ask && (
        <div className="max-w-xs space-y-1.5">
          <Label>{t("Owner")}</Label>
          <Select value={who} onValueChange={setWho}>
            <SelectTrigger className="w-full" aria-label={t("Owner")}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {people.map((p) => (
                <SelectItem key={p} value={p}>
                  {p}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
      )}
      {error && (
        <p className="text-sm text-red-600 dark:text-red-400" role="alert">
          {error}
        </p>
      )}
      <div className="flex flex-wrap justify-between gap-2">
        {coin ? (
          <Button
            type="button"
            variant={confirmDelete ? "destructive" : "ghost"}
            size="sm"
            onClick={() =>
              confirmDelete
                ? api
                    .deleteCoin(coin.id)
                    .then(onDone)
                    .catch((e) => setError(String(e)))
                : setConfirmDelete(true)
            }
          >
            {confirmDelete ? t("Delete {name}?", { name: coin.name }) : t("Delete")}
          </Button>
        ) : (
          <span />
        )}
        <div className="flex gap-2">
          <Button type="button" variant="ghost" size="sm" onClick={onDone}>
            {t("Cancel")}
          </Button>
          <Button type="submit" size="sm">
            {t("Save")}
          </Button>
        </div>
      </div>
    </form>
  );
}

/** Coins typed by hand: Jabuti doesn't fetch crypto prices, so the value is what you type. */
export function Crypto({
  holdings,
  accounts,
  people,
  owner,
  onChanged,
}: {
  holdings: Holding[];
  accounts: Account[];
  people: string[];
  owner: string | null;
  onChanged: () => void;
}) {
  const [editing, setEditing] = useState<Holding | "new" | null>(null);
  const mine = new Set(accounts.filter((a) => a.institution === "Jabuti").map((a) => a.id));
  const coins = holdings.filter((h) => h.class === "crypto" && mine.has(h.account_id));
  const done = () => {
    setEditing(null);
    onChanged();
  };
  return (
    <Card>
      <CardHeader className="flex flex-row flex-wrap items-start justify-between gap-4">
        <div className="space-y-1">
          <CardTitle className="flex items-center gap-2">
            <Bitcoin className="size-4" aria-hidden />
            {t("Crypto")}
          </CardTitle>
          <CardDescription>
            {t(
              "Type what you hold and what it's worth; update the value when you want. Crypto ETFs on B3 get prices on their own.",
            )}
          </CardDescription>
        </div>
        {editing === null && (
          <Button variant="outline" size="sm" onClick={() => setEditing("new")}>
            <Plus />
            {t("Add coin")}
          </Button>
        )}
      </CardHeader>
      {(coins.length > 0 || editing !== null) && (
        <CardContent className="space-y-3">
          {editing === "new" && <CoinForm coin={null} people={people} owner={owner} onDone={done} />}
          {coins.map((c) =>
            editing !== "new" && editing?.id === c.id ? (
              <CoinForm key={c.id} coin={c} people={people} owner={owner} onDone={done} />
            ) : (
              <div key={c.id} className="flex items-center gap-3 text-sm">
                <span className="font-medium">{c.name}</span>
                <span className="text-muted-foreground flex-1 tabular-nums">{qty(c.quantity)}</span>
                <span className="font-medium tabular-nums">{formatMoney(c.value, c.currency)}</span>
                <Button
                  size="icon"
                  variant="ghost"
                  className="size-7"
                  aria-label={t("Edit {name}", { name: c.name })}
                  onClick={() => setEditing(c)}
                >
                  <Pencil />
                </Button>
              </div>
            ),
          )}
        </CardContent>
      )}
    </Card>
  );
}
