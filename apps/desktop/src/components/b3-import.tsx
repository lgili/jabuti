import { Upload } from "lucide-react";
import { useRef, useState } from "react";

import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { api, type B3Outcome } from "@/lib/api";
import { t } from "@/lib/i18n";

function summary(o: B3Outcome): string {
  const parts: string[] = [];
  if (o.added || !o.notes) parts.push(t("{n} new trades and events", { n: o.added }));
  if (o.known) parts.push(t("{n} already imported", { n: o.known }));
  if (o.skipped) parts.push(t("{n} unreadable rows skipped", { n: o.skipped }));
  if (o.notes) parts.push(t("{n} brokerage notes read (fees and tax withheld)", { n: o.notes }));
  const waiting = o.notes_waiting
    ? ` ${t("{n} of the notes are for days with no trades here: import the B3 statement that covers them.", { n: o.notes_waiting })}`
    : "";
  return `${parts.join(", ")}.${waiting}`;
}

const read = (o: B3Outcome) => o.added + o.known + o.notes > 0;

/** "Import from B3": the investor-area spreadsheets and the brokers' notes (PDF), for one
 * person of the household. */
export function B3Import({
  people,
  owner,
  onImported,
}: {
  people: string[];
  owner: string | null;
  /** `ok`: something in the files was read (new or already known). */
  onImported: (ok: boolean) => void;
}) {
  const input = useRef<HTMLInputElement>(null);
  const [files, setFiles] = useState<{ name: string; bytes: number[] }[] | null>(null);
  const [who, setWho] = useState(owner && people.includes(owner) ? owner : (people[0] ?? ""));
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ text: string; error: boolean } | null>(null);

  const run = (chosen: { name: string; bytes: number[] }[], person: string | null) => {
    setBusy(true);
    api
      .importB3(person, chosen)
      .then(async (o) => {
        setFiles(null);
        const rejected = o.rejected.length ? ` ${o.rejected.join(" ")}` : "";
        // A note that was refused: say which layouts are read.
        const pdf = o.rejected.length > 0 && chosen.some((f) => f.name.toLowerCase().endsWith(".pdf"));
        const layouts = pdf
          ? ` ${t("Brokerage notes read today: the usual SINACOR layout, Clear's and Inter's.")}`
          : "";
        setMessage({ text: summary(o) + rejected + layouts, error: !read(o) });
        // First import: fetch prices now so positions show their market value.
        await api.refreshQuotes(false).catch((e) => setMessage({ text: String(e), error: true }));
        onImported(read(o));
      })
      .catch((e) => setMessage({ text: String(e), error: true }))
      .finally(() => setBusy(false));
  };

  const picked = async (list: FileList | null) => {
    if (!list?.length) return;
    setMessage(null);
    const chosen = await Promise.all(
      Array.from(list).map(async (f) => ({ name: f.name, bytes: Array.from(new Uint8Array(await f.arrayBuffer())) })),
    );
    if (input.current) input.current.value = "";
    if (people.length >= 2) setFiles(chosen);
    else run(chosen, people[0] ?? null);
  };

  return (
    <div className="flex flex-col items-end gap-3">
      <input
        ref={input}
        type="file"
        accept=".xlsx,.pdf,.csv"
        multiple
        className="hidden"
        onChange={(e) => picked(e.target.files)}
      />
      <Button size="sm" disabled={busy} onClick={() => input.current?.click()}>
        <Upload /> {busy ? t("Importing…") : t("Import from B3")}
      </Button>
      {files && (
        <Card className="w-96 py-4">
          <CardContent className="space-y-3 text-sm">
            <p>{t("Whose B3 statement is this? Each person has their own (one per CPF).")}</p>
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
            <div className="flex justify-end gap-2">
              <Button variant="ghost" size="sm" onClick={() => setFiles(null)}>
                {t("Cancel")}
              </Button>
              <Button size="sm" disabled={!who || busy} onClick={() => run(files, who)}>
                {t("Import")}
              </Button>
            </div>
          </CardContent>
        </Card>
      )}
      {message && (
        <p role="status" className={`max-w-md text-right text-sm ${message.error ? "text-red-600 dark:text-red-400" : "text-muted-foreground"}`}>
          {message.text}
        </p>
      )}
    </div>
  );
}
