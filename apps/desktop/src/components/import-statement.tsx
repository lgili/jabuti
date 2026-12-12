import { Upload } from "lucide-react";
import { useRef, useState } from "react";

import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { type Account, api, type ImportOutcome } from "@/lib/api";

const NEW = "new";

function summary(o: ImportOutcome): string {
  const extra = [o.categorized && `${o.categorized} categorized`, o.skipped && `${o.skipped} unreadable rows skipped`]
    .filter(Boolean)
    .join(", ");
  return `Imported ${o.transactions} transactions into ${o.accounts.join(", ")}${extra ? ` (${extra})` : ""}.`;
}

/** "Import statement" button: OFX imports straight away, CSV asks where it goes. */
export function ImportStatement({ accounts, onImported }: { accounts: Account[]; onImported: () => void }) {
  const input = useRef<HTMLInputElement>(null);
  const [csv, setCsv] = useState<{ name: string; bytes: number[] } | null>(null);
  const [target, setTarget] = useState(NEW);
  const [positiveIsSpending, setPositiveIsSpending] = useState(false);
  const [message, setMessage] = useState<{ text: string; error: boolean } | null>(null);

  const run = (name: string, bytes: number[], options: Parameters<typeof api.importFile>[2]) =>
    api
      .importFile(name, bytes, options)
      .then((o) => {
        setCsv(null);
        setMessage({ text: summary(o), error: false });
        onImported();
      })
      .catch((e) => setMessage({ text: String(e), error: true }));

  const picked = async (file: File | undefined) => {
    if (!file) return;
    setMessage(null);
    const bytes = Array.from(new Uint8Array(await file.arrayBuffer()));
    if (/\.(ofx|qfx)$/i.test(file.name)) {
      run(file.name, bytes, null);
    } else {
      setCsv({ name: file.name, bytes });
    }
    if (input.current) input.current.value = ""; // picking the same file again still fires
  };

  return (
    <div className="space-y-3">
      <input
        ref={input}
        type="file"
        accept=".ofx,.qfx,.csv,.txt"
        className="hidden"
        onChange={(e) => picked(e.target.files?.[0])}
      />
      <Button variant="outline" size="sm" onClick={() => input.current?.click()}>
        <Upload /> Import statement
      </Button>
      {csv && (
        <div className="bg-muted/40 space-y-3 rounded-lg border p-4 text-sm">
          <p>
            <span className="font-medium">{csv.name}</span> — which account is this statement from?
          </p>
          <div className="flex flex-wrap items-center gap-3">
            <Select value={target} onValueChange={setTarget}>
              <SelectTrigger size="sm" className="w-72">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={NEW}>New account “{csv.name.replace(/\.[^.]+$/, "")}”</SelectItem>
                {accounts.map((a) => (
                  <SelectItem key={a.id} value={a.id}>
                    {a.institution} · {a.name}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            <Label className="font-normal">
              <input
                type="checkbox"
                checked={positiveIsSpending}
                onChange={(e) => setPositiveIsSpending(e.target.checked)}
                className="accent-primary size-4"
              />
              Purchases are positive numbers (credit card export)
            </Label>
          </div>
          <div className="flex gap-2">
            <Button
              size="sm"
              onClick={() =>
                run(csv.name, csv.bytes, {
                  account_id: target === NEW ? null : target,
                  positive_is_spending: positiveIsSpending,
                })
              }
            >
              Import
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setCsv(null)}>
              Cancel
            </Button>
          </div>
        </div>
      )}
      {message && (
        <p className={message.error ? "text-sm text-red-600 dark:text-red-400" : "text-muted-foreground text-sm"}>
          {message.text}
        </p>
      )}
    </div>
  );
}
