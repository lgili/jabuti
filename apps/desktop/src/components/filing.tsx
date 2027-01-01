import { ArrowLeft } from "lucide-react";
import { useCallback, useEffect, useState } from "react";

import { CategoryIcon } from "@/components/category-icon";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { api, type Category, type CategoryKind, type Unfiled } from "@/lib/api";
import { formatFullDate, formatMoney } from "@/lib/format";
import { t } from "@/lib/i18n";

const key = (g: Unfiled) => g.pattern ?? g.ids[0];

/**
 * Files what has no category, one payee at a time: a tap files everything of theirs and teaches
 * the rule for the next ones. Closed, it is a line saying how much is left.
 */
export function Filing({
  owner,
  categories,
  open,
  onOpen,
  onChanged,
  onError,
}: {
  owner: string | null;
  categories: Category[];
  open: boolean;
  onOpen: (open: boolean) => void;
  onChanged: () => void;
  onError: (e: string) => void;
}) {
  const [groups, setGroups] = useState<Unfiled[] | null>(null);
  const [skipped, setSkipped] = useState<string[]>([]);
  const [last, setLast] = useState<{ pattern: string | null; category: Category; n: number } | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(
    () =>
      api
        .unfiled(owner)
        .then(setGroups)
        .catch((e) => onError(String(e))),
    [owner, onError],
  );
  // `categories` changes on every dashboard refresh, so a category set in the list shows here too.
  useEffect(() => {
    load();
  }, [load, categories]);

  if (!groups) return null;
  const left = groups.filter((g) => !skipped.includes(key(g)));
  const current = left[0];

  if (!open) {
    const n = groups.reduce((sum, g) => sum + g.ids.length, 0);
    if (n === 0) return null;
    return (
      <Card className="flex-row items-center gap-3 px-4 py-3">
        <div className="min-w-0 flex-1">
          <p className="text-sm font-medium">{t("Without a category: {n}", { n })}</p>
          <p className="text-muted-foreground text-xs">
            {t("File them by who was paid: one tap files everything of theirs.")}
          </p>
        </div>
        <Button size="sm" className="max-md:h-11" onClick={() => onOpen(true)}>
          {t("File")}
        </Button>
      </Card>
    );
  }

  const file = (g: Unfiled, category: Category) => {
    setBusy(true);
    (g.pattern ? api.addRule(g.pattern, category.id) : api.setCategory(g.ids[0], category.id).then(() => 1))
      .then((n) => {
        setLast({ pattern: g.pattern, category, n });
        // Moves on even if the rule filed nothing, so the same one never comes back.
        setSkipped((s) => [...s, key(g)]);
        onChanged();
        return load();
      })
      .catch((e) => onError(String(e)))
      .finally(() => setBusy(false));
  };
  const undo = (pattern: string, category: Category) =>
    api
      .undoRule(pattern, category.id)
      .then(() => {
        setLast(null);
        setSkipped((s) => s.filter((k) => k !== pattern));
        onChanged();
        return load();
      })
      .catch((e) => onError(String(e)));

  const labels: Record<CategoryKind, string> = {
    expense: t("Expenses"),
    income: t("Income"),
    transfer: t("Transfers"),
  };
  // Money that only came in is rarely an expense: offer income first.
  const kinds: CategoryKind[] =
    current && Number(current.spent) === 0 ? ["income", "transfer", "expense"] : ["expense", "transfer", "income"];

  return (
    <section className="space-y-4">
      <div className="flex items-center justify-between gap-3">
        <Button variant="ghost" size="sm" className="max-md:h-11" onClick={() => onOpen(false)}>
          <ArrowLeft aria-hidden />
          {t("Transactions")}
        </Button>
        {current && <span className="text-muted-foreground text-sm tabular-nums">{t("{n} to go", { n: left.length })}</span>}
      </div>
      {last && (
        <p role="status" className="text-muted-foreground flex flex-wrap items-center gap-x-3 text-sm">
          {t("Filed under {category} ({n})", { category: t(last.category.name), n: last.n })}
          {last.pattern && (
            <Button variant="link" size="sm" className="h-auto p-0" onClick={() => undo(last.pattern!, last.category)}>
              {t("Undo")}
            </Button>
          )}
        </p>
      )}
      {!current ? (
        <Card className="items-start gap-3 p-5">
          <p className="text-sm">{t("Nothing left to file. All caught up.")}</p>
          {groups.length > 0 && (
            <Button variant="outline" size="sm" className="max-md:h-11" onClick={() => setSkipped([])}>
              {t("See the ones you skipped ({n})", { n: groups.length })}
            </Button>
          )}
        </Card>
      ) : (
        <Card className="gap-5 p-5">
          <div className="space-y-1">
            <h2 className="font-semibold break-words">{current.description.replace("|", " · ")}</h2>
            <p className="text-muted-foreground text-sm tabular-nums">
              {current.ids.length > 1 && `${t("{n} transactions", { n: current.ids.length })} · `}
              {current.first === current.last
                ? formatFullDate(current.last)
                : `${formatFullDate(current.first)} – ${formatFullDate(current.last)}`}
            </p>
            <p className="text-sm tabular-nums">
              {[
                Number(current.spent) > 0 && t("{amount} out", { amount: formatMoney(current.spent, current.currency) }),
                Number(current.received) > 0 && t("{amount} in", { amount: formatMoney(current.received, current.currency) }),
              ]
                .filter(Boolean)
                .join(" · ")}
            </p>
            {current.pattern && (
              <p className="text-muted-foreground text-xs">
                {t("Everything with “{pattern}” goes to the category you tap, now and from here on.", {
                  pattern: current.pattern,
                })}
              </p>
            )}
          </div>
          {kinds.map((kind) => (
            <div key={kind} className="space-y-2">
              <h3 className="text-muted-foreground text-xs font-medium">{labels[kind]}</h3>
              <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
                {categories
                  .filter((c) => c.kind === kind)
                  .map((c) => (
                    <Button
                      key={c.id}
                      variant="outline"
                      disabled={busy}
                      className="h-auto min-h-11 min-w-0 justify-start gap-2 px-2 py-1.5 text-left leading-tight whitespace-normal"
                      onClick={() => file(current, c)}
                    >
                      <CategoryIcon category={c} className="size-7" />
                      <span className="min-w-0 break-words">{t(c.name)}</span>
                    </Button>
                  ))}
              </div>
            </div>
          ))}
          <Button variant="ghost" className="h-11" disabled={busy} onClick={() => setSkipped((s) => [...s, key(current)])}>
            {t("Skip")}
          </Button>
        </Card>
      )}
    </section>
  );
}
