import { Check, NotebookPen, Search, X } from "lucide-react";
import { type FormEvent, Fragment, useEffect, useState } from "react";

import { Amount } from "@/components/amount";
import { CategorySelect } from "@/components/category-select";
import { CategorySummary } from "@/components/category-summary";
import { Line } from "@/components/month";
import { RuleOffer } from "@/components/rule-offer";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import {
  type Account,
  api,
  type Category,
  type TransactionFilter,
  type TransactionPage,
  type TransactionRow,
} from "@/lib/api";
import { CategoryIcon } from "@/components/category-icon";
import { formatMoney } from "@/lib/format";
import { locale, t, t as tr, tName } from "@/lib/i18n";

// Radix Select can't use "" as a value.
const ANY = "any";

/** "Today", "Yesterday", or "wednesday, 10 december" for list headers. */
function dayLabel(iso: string): string {
  const local = (d: Date) => d.toLocaleDateString("en-CA");
  const now = new Date();
  if (iso === local(now)) return tr("Today");
  now.setDate(now.getDate() - 1);
  if (iso === local(now)) return tr("Yesterday");
  return new Intl.DateTimeFormat(locale, { weekday: "long", day: "numeric", month: "long", timeZone: "UTC" }).format(
    new Date(iso),
  );
}

function NoteEditor({ row, onSaved }: { row: TransactionRow; onSaved: () => void }) {
  const save = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    const note = String(new FormData(e.currentTarget).get("note") ?? "");
    api.setNote(row.id, note || null).then(onSaved);
  };
  return (
    <form onSubmit={save} className="bg-muted/50 flex items-center gap-2 px-6 py-3">
      <Input
        name="note"
        defaultValue={row.note ?? ""}
        placeholder={t("A note, e.g. gift for Ana #family")}
        className="h-8"
        autoFocus
      />
      <Button type="submit" size="sm">
        {t("Save")}
      </Button>
    </form>
  );
}

export function Transactions({
  accounts,
  categories,
  owner,
  currency,
  onChanged,
  onError,
  initial,
}: {
  accounts: Account[];
  categories: Category[];
  owner: string | null;
  /** The main currency, the one the Month page adds up. */
  currency: string;
  onChanged: () => void;
  onError: (e: string) => void;
  /** The filter to open with (a category of one month, from the Month page). */
  initial?: TransactionFilter;
}) {
  const [filter, setFilter] = useState<TransactionFilter>(initial ?? {});
  const [query, setQuery] = useState("");
  const [page, setPage] = useState<TransactionPage | null>(null);
  const [allLines, setAllLines] = useState(false);
  const [offer, setOffer] = useState<{ id: string; categoryId: string } | null>(null);
  const [noteFor, setNoteFor] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [tick, setTick] = useState(0);

  // Typing waits a moment; `categories` changes on every dashboard refresh, so this refetches too.
  useEffect(() => {
    let live = true;
    const t = setTimeout(
      () =>
        api
          .searchTransactions({ ...filter, query: query || undefined, owner: owner ?? undefined })
          .then((p) => live && setPage(p))
          .catch((e) => onError(String(e))),
      query ? 200 : 0,
    );
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [filter, query, owner, categories, tick, onError]);

  if (!page) return null;
  const categoryById = new Map(categories.map((c) => [c.id, c]));
  const accountName = new Map(accounts.map((a) => [a.id, `${a.institution} · ${tName(a.name)}`]));
  const changed = () => {
    setTick((n) => n + 1);
    onChanged();
  };

  const setCategory = (t: TransactionRow, categoryId: string | null) =>
    api
      .setCategory(t.id, categoryId)
      .then(() => {
        setNotice(null);
        setOffer(categoryId ? { id: t.id, categoryId } : null);
        changed();
      })
      .catch((e) => onError(String(e)));

  const filtering = Boolean(query || filter.account_id || filter.category || filter.review || filter.month);
  const billed = filter.open_bill ? accounts.find((a) => a.id === filter.account_id) : undefined;
  const lines = page.bill ? (allLines ? page.bill.categories : page.bill.categories.slice(0, 6)) : [];
  const most = Math.max(...lines.map((c) => Number(c.amount)), 1); // proportions only
  // A category of one month (from the Month page) opens with its summary.
  const summarized = filter.month && filter.category ? categoryById.get(filter.category) : undefined;

  return (
    <section className="space-y-3">
      {summarized && filter.month && (
        <CategorySummary
          owner={owner}
          category={summarized}
          month={filter.month}
          currency={currency}
          refresh={categories}
          onMonth={(month) => setFilter((f) => ({ ...f, month }))}
          onPayee={setQuery}
        />
      )}
      {/* A card's open bill (from Home): what it adds up to and where it went, then its purchases. */}
      {billed && page.bill && (
        <Card className="gap-0 py-0">
          <div className="flex items-baseline justify-between gap-3 px-5 py-4">
            <div className="min-w-0">
              <h2 className="truncate font-semibold">{t("Open bill")}</h2>
              <p className="text-muted-foreground truncate text-xs">
                {billed.institution} · {tName(billed.name)}
              </p>
            </div>
            <span className="shrink-0 text-lg font-semibold tabular-nums">{formatMoney(page.bill.total, billed.currency)}</span>
          </div>
          <div className="divide-y border-t">
            {lines.map((c) => {
              const id = c.category_id ?? "none";
              const category = c.category_id ? categoryById.get(c.category_id) : undefined;
              return (
                <Line
                  key={id}
                  category={category}
                  name={category ? t(category.name) : t("Uncategorized")}
                  amount={formatMoney(c.amount, billed.currency)}
                  share={Number(c.amount) / most}
                  bar={filter.category === id ? "bg-primary" : "bg-chart-2"}
                  onOpen={() => setFilter((f) => ({ ...f, category: f.category === id ? undefined : id }))}
                />
              );
            })}
            {page.bill.categories.length > 6 && !allLines && (
              <div className="px-5 py-2">
                <Button variant="ghost" size="sm" className="max-md:h-11" onClick={() => setAllLines(true)}>
                  {t("Show all ({n})", { n: page.bill.categories.length })}
                </Button>
              </div>
            )}
          </div>
        </Card>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <div className="relative max-sm:w-full sm:mr-auto">
          <Search className="text-muted-foreground absolute top-2 left-2.5 size-4" />
          <Input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t("Search description or note")}
            className="bg-card h-8 w-full pl-8 sm:w-72"
            aria-label={t("Search transactions")}
          />
        </div>
        <Select
          value={filter.account_id ?? ANY}
          onValueChange={(v) => setFilter((f) => ({ ...f, account_id: v === ANY ? undefined : v }))}
        >
          <SelectTrigger size="sm" className="w-[calc(50%-0.25rem)] sm:w-44" aria-label={t("Account")}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={ANY}>{t("All accounts")}</SelectItem>
            {accounts.map((a) => (
              <SelectItem key={a.id} value={a.id}>
                {tName(a.name)}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Select
          value={filter.category ?? ANY}
          onValueChange={(v) => setFilter((f) => ({ ...f, category: v === ANY ? undefined : v }))}
        >
          <SelectTrigger size="sm" className="w-[calc(50%-0.25rem)] sm:w-44" aria-label={t("Category")}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={ANY}>{t("All categories")}</SelectItem>
            <SelectItem value="none">{t("Uncategorized")}</SelectItem>
            {categories.map((c) => (
              <SelectItem key={c.id} value={c.id}>
                {t(c.name)}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Button
          size="sm"
          variant={filter.review ? "default" : "outline"}
          aria-pressed={Boolean(filter.review)}
          onClick={() => setFilter((f) => ({ ...f, review: !f.review }))}
        >
          {t("To review")}
          {page.to_review > 0 && ` (${page.to_review})`}
        </Button>
        {filter.open_bill && (
          <Button size="sm" aria-label={t("Show all the card's transactions")} onClick={() => setFilter((f) => ({ ...f, open_bill: undefined }))}>
            {t("Open bill")}
            <X className="size-3.5" aria-hidden />
          </Button>
        )}
        {filter.month && (
          <Button size="sm" aria-label={t("Show every month")} onClick={() => setFilter((f) => ({ ...f, month: undefined }))}>
            <span className="first-letter:uppercase">
              {new Intl.DateTimeFormat(locale, { month: "long", year: "numeric", timeZone: "UTC" }).format(new Date(`${filter.month}-01`))}
            </span>
            <X className="size-3.5" aria-hidden />
          </Button>
        )}
      </div>
      {page.tags.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label={t("Tags")}>
          {page.tags.slice(0, 12).map(({ tag, count }) => {
            const on = query.trim().toLowerCase() === `#${tag}`;
            return (
              <Button
                key={tag}
                size="sm"
                variant={on ? "default" : "outline"}
                aria-pressed={on}
                className="h-7 rounded-full px-2.5 text-xs"
                onClick={() => setQuery(on ? "" : `#${tag}`)}
              >
                #{tag}
                <span className={on ? "opacity-80" : "text-muted-foreground"}>{count}</span>
              </Button>
            );
          })}
        </div>
      )}
      {filtering && page.total > 0 && (
        <p className="text-muted-foreground text-sm tabular-nums">
          {t("{n} transactions", { n: page.total })}
          {page.sums.map((s) => (
            <span key={s.currency}>
              {Number(s.spent) > 0 && <> · {t("{amount} out", { amount: formatMoney(s.spent, s.currency) })}</>}
              {Number(s.received) > 0 && <> · {t("{amount} in", { amount: formatMoney(s.received, s.currency) })}</>}
            </span>
          ))}
        </p>
      )}
      {filter.review && (
        <p className="text-muted-foreground text-sm">
          {t("Spending with no category, or filed only by the bank's guess. Fix the category, or press ✓ if it is right.")}
        </p>
      )}
      {notice && <p className="text-muted-foreground text-sm">{notice}</p>}
      <Card className="gap-0 divide-y py-0">
        {page.rows.length === 0 && (
          <p className="text-muted-foreground px-6 py-6 text-sm">
            {filter.review ? t("Nothing to review. All caught up.") : t("No transactions match.")}
          </p>
        )}
        {page.rows.map((t, i) => {
          const offered = offer?.id === t.id ? categories.find((c) => c.id === offer.categoryId) : undefined;
          const newDay = i === 0 || page.rows[i - 1].date !== t.date;
          return (
            <Fragment key={t.id}>
              {newDay && (
                <h3 className="bg-muted/40 text-muted-foreground px-6 py-2 text-xs font-medium first-letter:uppercase">
                  {dayLabel(t.date)}
                </h3>
              )}
              {/* Phone: description and amount on one line, the controls under them. */}
              <div className="group flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3 sm:flex-nowrap sm:px-6">
                <CategoryIcon category={t.category_id ? categoryById.get(t.category_id) : undefined} />
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-medium">{t.description}</p>
                  <p className="text-muted-foreground truncate text-xs">
                    {accountName.get(t.account_id)}
                    {t.note && <span className="text-foreground"> · {t.note}</span>}
                  </p>
                </div>
                {/* On the phone the badges and the category share a line; the category takes what is left. */}
                <div className="flex items-center gap-2 max-sm:order-2 max-sm:basis-full max-sm:flex-wrap max-sm:pl-12 sm:contents">
                {t.installment && <Badge variant="outline">{t.installment}</Badge>}
                {t.pending && <Badge variant="outline">{tr("Pending")}</Badge>}
                <Button
                  size="icon"
                  variant="ghost"
                  aria-label={t.note ? tr("Edit note") : tr("Add note")}
                  className="opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 max-sm:order-last max-sm:opacity-100"
                  onClick={() => setNoteFor(noteFor === t.id ? null : t.id)}
                >
                  <NotebookPen />
                </Button>
                {t.needs_review && t.category_id && (
                  <Button
                    size="icon"
                    variant="ghost"
                    aria-label={tr("This category is right")}
                    onClick={() => api.confirmCategory(t.id).then(changed)}
                  >
                    <Check />
                  </Button>
                )}
                <CategorySelect
                  categories={categories}
                  value={t.category_id}
                  onChange={(id) => setCategory(t, id)}
                  allowNone
                  className="max-sm:w-auto max-sm:min-w-0 max-sm:flex-1"
                />
                </div>
                <Amount
                  value={t.amount}
                  currency={t.currency}
                  className="text-right text-sm font-medium whitespace-nowrap max-sm:order-1 sm:w-32"
                />
              </div>
              {noteFor === t.id && (
                <NoteEditor
                  row={t}
                  onSaved={() => {
                    setNoteFor(null);
                    changed();
                  }}
                />
              )}
              {offered && (
                <RuleOffer
                  description={t.description}
                  category={offered}
                  onDone={(message) => {
                    setOffer(null);
                    setNotice(message);
                    if (message) changed();
                  }}
                />
              )}
            </Fragment>
          );
        })}
        {page.total > page.rows.length && (
          <p className="text-muted-foreground px-6 py-3 text-sm">
            {t("Showing the newest {shown} of {total}", { shown: page.rows.length, total: page.total })}
            {filtering ? "" : ` · ${t("search or filter to find older ones")}`}.
          </p>
        )}
      </Card>
    </section>
  );
}
