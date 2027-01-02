import { useEffect, useState } from "react";

import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { api, type Converted } from "@/lib/api";
import { formatDate, formatMoney } from "@/lib/format";
import { locale, t } from "@/lib/i18n";

/** One total in reais under a per-currency number, with the rate it used. */
export function AllInReais({ amount, rates }: { amount: string; rates: Converted["rates"] }) {
  return (
    <p className="text-muted-foreground text-sm tabular-nums">
      {t("All in reais: {amount}", { amount: formatMoney(amount, "BRL") })}
      {rates.map((r) => (
        <span key={r.currency}>
          {" · "}
          {/* Display only: the rate with its four decimals. */}
          {r.currency} 1 = R$ {Number(r.rate).toLocaleString(locale, { minimumFractionDigits: 4 })} ({formatDate(r.date)})
        </span>
      ))}
    </p>
  );
}

/** The person's own Tiingo key: what prices the assets held in the United States. */
export function AbroadQuotes({ onChanged }: { onChanged: () => void }) {
  const [hasKey, setHasKey] = useState<boolean | null>(null);
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api
      .abroadQuotes()
      .then((q) => setHasKey(q.has_key))
      .catch(() => setHasKey(null));
  }, []);
  if (hasKey === null) return null;
  const save = (value: string) => {
    setBusy(true);
    setError(null);
    api
      .setAbroadKey(value)
      .then(() => {
        setHasKey(value !== "");
        setKey("");
        // With the key in, fetch the prices now.
        return value ? api.refreshQuotes(true).then(onChanged) : undefined;
      })
      .catch((e) => setError(String(e)))
      .finally(() => setBusy(false));
  };

  return (
    <Card className="py-4">
      <CardContent className="space-y-3 text-sm">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <p className="font-medium">{t("Prices of US assets")}</p>
          {hasKey && (
            <Button size="sm" variant="ghost" disabled={busy} onClick={() => save("")}>
              {t("Remove key")}
            </Button>
          )}
        </div>
        {hasKey ? (
          <p className="text-muted-foreground">{t("Tiingo key saved on this device: closing prices come with each update.")}</p>
        ) : (
          <>
            <p className="text-muted-foreground max-w-2xl">
              {t("Positions in US$ stay at cost until there is a price. Paste a free Tiingo key (tiingo.com → API → Token) and Jabuti fetches the closing prices with it. The key stays on this device.")}
            </p>
            <form
              className="flex flex-wrap gap-2"
              onSubmit={(e) => {
                e.preventDefault();
                save(key.trim());
              }}
            >
              <Input
                value={key}
                onChange={(e) => setKey(e.target.value)}
                type="password"
                autoComplete="off"
                placeholder={t("Tiingo key")}
                aria-label={t("Tiingo key")}
                className="h-8 min-w-0 sm:w-80"
              />
              <Button size="sm" type="submit" disabled={busy || !key.trim()}>
                {busy ? t("Checking…") : t("Save")}
              </Button>
            </form>
          </>
        )}
        {error && <p className="text-red-600 dark:text-red-400">{error}</p>}
      </CardContent>
    </Card>
  );
}
