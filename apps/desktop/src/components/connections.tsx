import { openUrl } from "@tauri-apps/plugin-opener";
import { Check, Landmark } from "lucide-react";
import { type FormEvent, type ReactNode, useEffect, useState } from "react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { api, type BankConnection, type SyncOutcome } from "@/lib/api";
import { daysUntil, timeAgo } from "@/lib/format";
import { openPluggyConnect } from "@/lib/pluggy-connect";
import { t } from "@/lib/i18n";

const RENEW_WARNING_DAYS = 30;
// Pluggy item states where the bank stopped sending data until the person acts.
const STUCK = new Set(["LOGIN_ERROR", "OUTDATED", "WAITING_USER_INPUT", "WAITING_USER_ACTION"]);

/** True when this connection's data may be stale: totals that include it are incomplete. */
export function needsAttention(c: BankConnection): boolean {
  return Boolean(c.last_error) || (c.status !== null && STUCK.has(c.status));
}
// IDs and secrets are case-sensitive: stop macOS from capitalizing or "correcting" them.
const RAW = { autoCapitalize: "off", autoCorrect: "off", spellCheck: false } as const;

function Link({ href, children }: { href: string; children: string }) {
  return (
    <button type="button" className="underline underline-offset-2" onClick={() => openUrl(href)}>
      {children}
    </button>
  );
}

function ConnectionRow({
  c,
  here,
  onReauthorized,
}: {
  c: BankConnection;
  /** This device holds the person's Pluggy access, so it can sync and re-authorize. */
  here: boolean;
  onReauthorized: () => void;
}) {
  const [error, setError] = useState<string | null>(null);
  const renewIn = c.consent_expires_at ? daysUntil(c.consent_expires_at) : null;
  const renewSoon = renewIn !== null && renewIn <= RENEW_WARNING_DAYS;

  const reauthorize = () => {
    setError(null);
    openPluggyConnect(c.owner, c.item_id)
      .then((id) => id && onReauthorized())
      .catch((e) => setError(String(e)));
  };

  return (
    <div className="flex items-start justify-between gap-4 px-6 py-4">
      <div className="min-w-0">
        <p className="font-medium">
          {c.institution ?? t("Not synced yet")} <span className="text-muted-foreground font-normal">· {c.owner}</span>
        </p>
        <p className="text-muted-foreground text-sm">
          {c.last_synced_at ? t("Synced {when}", { when: timeAgo(c.last_synced_at) }) : t("Never synced")}
        </p>
        {(error ?? c.last_error) && (
          <p className="text-sm text-red-600 dark:text-red-400">{error ?? c.last_error}</p>
        )}
        {!here && (
          <p className="text-muted-foreground text-sm">
            {t("Syncs on the device that has {owner}'s Pluggy access. To sync here too, add it under Connect bank.", { owner: c.owner })}
          </p>
        )}
        {!c.last_error && needsAttention(c) && (
          <p className="text-sm text-amber-700 dark:text-amber-400">
            {t("The bank stopped sending data. Totals use what it sent last; re-authorize to resume.")}
          </p>
        )}
      </div>
      <div className="flex shrink-0 items-center gap-2">
        {renewSoon && (
          <Badge variant="destructive">{renewIn < 0 ? t("Consent expired") : t("Consent ends in {days}d", { days: renewIn })}</Badge>
        )}
        {c.status && <Badge variant="secondary">{c.status}</Badge>}
        {here && (renewSoon || needsAttention(c)) && (
          <Button size="sm" variant="outline" onClick={reauthorize}>
            {t("Re-authorize")}
          </Button>
        )}
      </div>
    </div>
  );
}

function Step({ n, done, title, children }: { n: number; done?: boolean; title: string; children?: ReactNode }) {
  return (
    <li className="flex gap-3">
      <span
        className={`flex size-6 shrink-0 items-center justify-center rounded-full text-xs font-medium ${
          done ? "bg-emerald-600 text-white" : "bg-muted text-muted-foreground"
        }`}
      >
        {done ? <Check className="size-3.5" /> : n}
      </span>
      <div className="min-w-0 flex-1 space-y-3">
        <p className="pt-0.5 text-sm font-medium">{title}</p>
        {children}
      </div>
    </li>
  );
}

/** Once per person: Pluggy app credentials, checked against Pluggy, kept in the OS keychain. */
function CredentialsForm({ owner, onSaved }: { owner: string; onSaved: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    const f = new FormData(e.currentTarget);
    setBusy(true);
    setError(null);
    api
      .savePluggyCredentials(owner, String(f.get("clientId") ?? ""), String(f.get("clientSecret") ?? ""))
      .then(onSaved)
      .catch((err) => setError(String(err)))
      .finally(() => setBusy(false));
  };

  return (
    <form onSubmit={submit} className="space-y-3">
      <ol className="text-muted-foreground list-[lower-alpha] space-y-1 pl-5 text-sm">
        <li>
          {t("Create a free account at")} <Link href="https://meu.pluggy.ai">meu.pluggy.ai</Link>{" "}
          {t("and connect your banks there.")}
        </li>
        <li>
          {t("With the same login, open")} <Link href="https://dashboard.pluggy.ai">dashboard.pluggy.ai</Link>,{" "}
          {t("create an application and copy its Client ID and Client Secret (the secret is shown only once).")}
        </li>
      </ol>
      <div className="grid gap-3 sm:grid-cols-2">
        <div className="space-y-2">
          <Label htmlFor="clientId">Client ID</Label>
          <Input id="clientId" name="clientId" required {...RAW} />
        </div>
        <div className="space-y-2">
          <Label htmlFor="clientSecret">Client Secret</Label>
          <Input id="clientSecret" name="clientSecret" type="password" autoComplete="off" required {...RAW} />
        </div>
      </div>
      {error && <p className="text-sm text-red-600 dark:text-red-400">{error}</p>}
      <Button type="submit" size="sm" disabled={busy}>
        {busy ? t("Checking…") : t("Check and save")}
      </Button>
      <p className="text-muted-foreground text-xs">{t("Kept only on this device, never in Jabuti's database or its sync.")}</p>
    </form>
  );
}

/** Advanced fallback: paste an item id copied from the Pluggy dashboard. */
function ManualItem({ owner, onAdded }: { owner: string; onAdded: () => void }) {
  const [error, setError] = useState<string | null>(null);
  const submit = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    const itemId = String(new FormData(e.currentTarget).get("itemId") ?? "");
    api
      .addConnection(owner, itemId)
      .then(onAdded)
      .catch((err) => setError(String(err)));
  };
  return (
    <details className="text-sm">
      <summary className="text-muted-foreground cursor-pointer">{t("I already have an item ID")}</summary>
      <form onSubmit={submit} className="mt-3 flex flex-wrap items-start gap-2">
        <Input name="itemId" placeholder="00000000-0000-…" required className="w-full max-w-80" {...RAW} />
        <Button type="submit" size="sm" variant="outline">
          {t("Add")}
        </Button>
        {error && <p className="w-full text-red-600 dark:text-red-400">{error}</p>}
      </form>
    </details>
  );
}

/** A bank connected twice: offers to remove the newer link and the accounts it repeated. */
function RepeatNotice({ extra, onRemoved }: { extra: BankConnection; onRemoved: (atPluggy: boolean) => void }) {
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const remove = () => {
    setBusy(true);
    api
      .removeConnection(extra.id)
      .then(onRemoved)
      .catch((e) => setMessage(String(e)))
      .finally(() => setBusy(false));
  };
  return (
    <div className="space-y-2 bg-amber-500/10 px-6 py-4 text-sm">
      <p>
        {t(
          "{bank} ({owner}) is connected twice, probably once on each device, so its accounts and transactions show twice.",
          { bank: extra.institution ?? t("a bank"), owner: extra.owner },
        )}
      </p>
      <Button
        size="sm"
        variant={confirm ? "destructive" : "outline"}
        disabled={busy}
        onClick={() => (confirm ? remove() : setConfirm(true))}
        onBlur={() => setConfirm(false)}
      >
        {confirm ? t("Confirm: delete the repeat and its accounts") : t("Remove the repeated connection")}
      </Button>
      {message && <p className="text-muted-foreground">{message}</p>}
    </div>
  );
}

function ConnectWizard({
  owners,
  connections,
  onConnected,
}: {
  owners: string[];
  connections: BankConnection[];
  onConnected: () => void;
}) {
  const [name, setName] = useState(owners.length === 1 ? owners[0] : "");
  const [owner, setOwner] = useState<string | null>(null);
  const [hasCreds, setHasCreds] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const choose = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    const who = name.trim();
    if (!who) return;
    api.hasPluggyCredentials(who).then((has) => {
      setOwner(who);
      setHasCreds(has);
    });
  };

  const connect = async (who: string) => {
    setBusy(true);
    setError(null);
    try {
      const itemId = await openPluggyConnect(who);
      if (itemId) {
        await api.addConnection(who, itemId);
        await api.syncAll();
        onConnected();
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <ol className="space-y-5">
      <Step n={1} done={owner !== null} title={owner ? t("Accounts of {owner}", { owner }) : t("Whose accounts are these?")}>
        {owner === null && (
          <form onSubmit={choose} className="flex gap-2">
            <Input
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder={t("e.g. Ana")}
              list="jabuti-owners"
              className="w-full max-w-60"
              autoFocus
            />
            <datalist id="jabuti-owners">
              {owners.map((o) => (
                <option key={o} value={o} />
              ))}
            </datalist>
            <Button type="submit" size="sm">
              {t("Continue")}
            </Button>
          </form>
        )}
      </Step>
      {owner !== null && (
        <Step n={2} done={hasCreds} title={hasCreds ? t("Pluggy access saved") : t("Set up free Pluggy access (once)")}>
          {!hasCreds && <CredentialsForm owner={owner} onSaved={() => setHasCreds(true)} />}
        </Step>
      )}
      {owner !== null && hasCreds && (
        <Step n={3} title={t("Connect your banks")}>
          <p className="text-muted-foreground text-sm">
            {t(
              "Pluggy's login opens here. Sign in with your Meu Pluggy account and Jabuti imports everything you connected there.",
            )}
          </p>
          {connections.some((c) => c.owner === owner) && (
            <p className="text-sm text-amber-700 dark:text-amber-400">
              {t(
                "Already connected for {owner}: {banks}. They sync to every paired device, so connect only a bank that isn't listed.",
                {
                  owner,
                  banks: connections
                    .filter((c) => c.owner === owner)
                    .map((c) => c.institution ?? t("a bank"))
                    .join(", "),
                },
              )}
            </p>
          )}
          <Button onClick={() => connect(owner)} disabled={busy}>
            <Landmark /> {busy ? t("Connecting…") : t("Connect bank")}
          </Button>
          {error && <p className="text-sm text-red-600 dark:text-red-400">{error}</p>}
          <ManualItem owner={owner} onAdded={onConnected} />
        </Step>
      )}
    </ol>
  );
}

/** Pluggy's reason for an item without investments, in words (codes from its warnings docs). */
function investmentsIssue(code: string): string {
  if (code.includes("INV_001"))
    return t("The bank wasn't allowed to share investments: in Meu Pluggy, re-authorize it with investments ticked.");
  if (code.includes("INV_002")) return t("Investments are waiting for your authorization in the bank's app.");
  if (code.includes("INV_004")) return t("The bank's monthly limit for reading investments was reached; it resets on the 1st.");
  if (code.includes("INV_003") || code.includes("INV_005"))
    return t("This institution doesn't share investments through Open Finance yet.");
  if (code === "not_collected") return t("This connection doesn't include investments.");
  return t("Investments couldn't be read ({code}).", { code });
}

export function Connections({
  connections,
  repeats,
  onChanged,
}: {
  connections: BankConnection[];
  repeats: { keep: string; extra: string }[];
  onChanged: () => void;
}) {
  const [syncing, setSyncing] = useState(false);
  const [adding, setAdding] = useState(false);
  const [outcomes, setOutcomes] = useState<SyncOutcome[]>([]);
  const [syncError, setSyncError] = useState<string | null>(null);
  const [removed, setRemoved] = useState<string | null>(null);
  const owners = [...new Set(connections.map((c) => c.owner))];
  const ownersKey = owners.join("\n");
  // Owners whose Pluggy access is on this device; null until checked, so no hint flashes.
  const [here, setHere] = useState<Set<string> | null>(null);
  useEffect(() => {
    const list = ownersKey ? ownersKey.split("\n") : [];
    Promise.all(list.map((o) => api.hasPluggyCredentials(o).then((has) => (has ? o : null)))).then((r) =>
      setHere(new Set(r.filter((o): o is string => o !== null))),
    );
  }, [ownersKey, adding]);

  // Per-connection failures show on each row (last_error); this is for the call itself failing.
  const sync = () => {
    setSyncing(true);
    setSyncError(null);
    api
      .syncAll()
      .then(setOutcomes)
      .catch((e) => setSyncError(String(e)))
      .finally(() => {
        setSyncing(false);
        onChanged();
      });
  };

  return (
    <Card className="gap-0 py-0">
      <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-4 py-5">
        <div>
          <CardTitle>{t("Bank connections")}</CardTitle>
          <CardDescription>{t("Open Finance via Pluggy. Banks refresh about once a day.")}</CardDescription>
        </div>
        <div className="flex gap-2">
          <Button variant="outline" onClick={() => setAdding((v) => !v)}>
            {adding ? t("Close") : t("Connect bank")}
          </Button>
          {connections.length > 0 && (
            <Button onClick={sync} disabled={syncing}>
              {syncing ? t("Syncing…") : t("Sync now")}
            </Button>
          )}
        </div>
      </CardHeader>
      <div className="divide-y border-t">
        {repeats.map((r) => {
          const extra = connections.find((c) => c.id === r.extra);
          const done = (atPluggy: boolean) => {
            setRemoved(atPluggy ? null : t("Removed here. Also remove the repeated bank in Meu Pluggy."));
            onChanged();
          };
          return extra && <RepeatNotice key={r.extra} extra={extra} onRemoved={done} />;
        })}
        {removed && <p className="text-muted-foreground px-6 py-3 text-sm">{removed}</p>}
        {connections.map((c) => (
          <ConnectionRow key={c.id} c={c} here={here?.has(c.owner) ?? true} onReauthorized={sync} />
        ))}
        {syncError && <p className="px-6 py-3 text-sm text-red-600 dark:text-red-400">{syncError}</p>}
        {outcomes.some((o) => !o.error) && (
          <div className="text-muted-foreground space-y-1 px-6 py-3 text-sm">
            {outcomes
              .filter((o) => !o.error)
              .map((o, i) => (
                <p key={i}>
                  {`${o.institution ?? o.owner}: ${t("{accounts} accounts, {transactions} transactions, {investments} investments", { accounts: o.accounts, transactions: o.transactions, investments: o.investments })}`}
                  {o.investments_issue && (
                    <span className="text-amber-700 dark:text-amber-400"> {investmentsIssue(o.investments_issue)}</span>
                  )}
                </p>
              ))}
          </div>
        )}
        {adding && (
          <CardContent className="py-5">
            <ConnectWizard
              owners={owners}
              connections={connections}
              onConnected={() => {
                setAdding(false);
                onChanged();
              }}
            />
          </CardContent>
        )}
      </div>
    </Card>
  );
}
