import { openUrl } from "@tauri-apps/plugin-opener";
import { type FormEvent, useState } from "react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { api, type BankConnection, type SyncOutcome } from "@/lib/api";
import { daysUntil, timeAgo } from "@/lib/format";

const RENEW_WARNING_DAYS = 30;
// IDs and secrets are case-sensitive: stop macOS from capitalizing or "correcting" them.
const RAW = { autoCapitalize: "off", autoCorrect: "off", spellCheck: false } as const;

function Link({ href, children }: { href: string; children: string }) {
  return (
    <button type="button" className="underline underline-offset-2" onClick={() => openUrl(href)}>
      {children}
    </button>
  );
}

function ConnectionRow({ c }: { c: BankConnection }) {
  const renewIn = c.consent_expires_at ? daysUntil(c.consent_expires_at) : null;
  return (
    <div className="flex items-start justify-between gap-4 px-6 py-4">
      <div className="min-w-0">
        <p className="font-medium">
          {c.institution ?? "Not synced yet"} <span className="text-muted-foreground font-normal">· {c.owner}</span>
        </p>
        <p className="text-muted-foreground text-sm">
          {c.last_synced_at ? `Synced ${timeAgo(c.last_synced_at)}` : "Never synced"}
        </p>
        {c.last_error && <p className="text-sm text-red-600 dark:text-red-400">{c.last_error}</p>}
      </div>
      <div className="flex shrink-0 gap-2">
        {renewIn !== null && renewIn <= RENEW_WARNING_DAYS && (
          <Badge variant="destructive">{renewIn < 0 ? "Re-authorize now" : `Re-authorize in ${renewIn}d`}</Badge>
        )}
        {c.status && <Badge variant="secondary">{c.status}</Badge>}
      </div>
    </div>
  );
}

function AddConnection({ onAdded }: { onAdded: () => void }) {
  const [error, setError] = useState<string | null>(null);

  const submit = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    const form = e.currentTarget;
    const f = new FormData(form);
    const value = (k: string) => String(f.get(k) ?? "").trim() || undefined;
    api
      .addConnection({
        owner: value("owner") ?? "",
        itemId: value("itemId") ?? "",
        clientId: value("clientId"),
        clientSecret: value("clientSecret"),
      })
      .then(() => {
        form.reset();
        setError(null);
        onAdded();
      })
      .catch((err) => setError(String(err)));
  };

  return (
    <form onSubmit={submit} className="space-y-4">
      <p className="text-muted-foreground text-sm">
        1. Connect your banks at <Link href="https://meu.pluggy.ai">meu.pluggy.ai</Link> (free). 2. At{" "}
        <Link href="https://dashboard.pluggy.ai">dashboard.pluggy.ai</Link>, create an app with the Meu Pluggy
        connector and authorize each bank. 3. Paste the item ID below. Each person uses their own Pluggy app;
        credentials go to the macOS Keychain.
      </p>
      <div className="grid gap-4 sm:grid-cols-2">
        <div className="space-y-2">
          <Label htmlFor="owner">Whose accounts</Label>
          <Input id="owner" name="owner" placeholder="e.g. Ana" required />
        </div>
        <div className="space-y-2">
          <Label htmlFor="itemId">Pluggy item ID</Label>
          <Input id="itemId" name="itemId" placeholder="00000000-0000-…" required {...RAW} />
        </div>
        <div className="space-y-2">
          <Label htmlFor="clientId">Client ID</Label>
          <Input id="clientId" name="clientId" placeholder="Only the first time per person" {...RAW} />
        </div>
        <div className="space-y-2">
          <Label htmlFor="clientSecret">Client secret</Label>
          <Input id="clientSecret" name="clientSecret" type="password" autoComplete="off" {...RAW} />
        </div>
      </div>
      {error && <p className="text-sm text-red-600 dark:text-red-400">{error}</p>}
      <Button type="submit">Add connection</Button>
    </form>
  );
}

export function Connections({ connections, onChanged }: { connections: BankConnection[]; onChanged: () => void }) {
  const [syncing, setSyncing] = useState(false);
  const [adding, setAdding] = useState(connections.length === 0);
  const [outcomes, setOutcomes] = useState<SyncOutcome[]>([]);
  const [syncError, setSyncError] = useState<string | null>(null);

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
      <CardHeader className="flex flex-row items-center justify-between gap-4 py-5">
        <div>
          <CardTitle>Bank connections</CardTitle>
          <CardDescription>Open Finance via Pluggy. Banks refresh about once a day.</CardDescription>
        </div>
        <div className="flex gap-2">
          <Button variant="outline" onClick={() => setAdding((v) => !v)}>
            {adding ? "Close" : "Add"}
          </Button>
          {connections.length > 0 && (
            <Button onClick={sync} disabled={syncing}>
              {syncing ? "Syncing…" : "Sync now"}
            </Button>
          )}
        </div>
      </CardHeader>
      <div className="divide-y border-t">
        {connections.map((c) => (
          <ConnectionRow key={c.id} c={c} />
        ))}
        {syncError && <p className="px-6 py-3 text-sm text-red-600 dark:text-red-400">{syncError}</p>}
        {outcomes.some((o) => !o.error) && (
          <p className="text-muted-foreground px-6 py-3 text-sm">
            {outcomes
              .filter((o) => !o.error)
              .map((o) => `${o.institution ?? o.owner}: ${o.accounts} accounts, ${o.transactions} transactions`)
              .join(" · ")}
          </p>
        )}
        {adding && (
          <CardContent className="py-5">
            <AddConnection
              onAdded={() => {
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
