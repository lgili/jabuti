import { X } from "lucide-react";
import { type FormEvent, useState } from "react";

import { CategorySelect } from "@/components/category-select";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { api, type Category, type Rule } from "@/lib/api";
import { t } from "@/lib/i18n";

export function Rules({
  rules,
  categories,
  onChanged,
}: {
  rules: Rule[];
  categories: Category[];
  onChanged: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [pattern, setPattern] = useState("");
  const [categoryId, setCategoryId] = useState<string | null>(null);
  const [message, setMessage] = useState<{ text: string; error: boolean } | null>(null);

  const add = (e: FormEvent) => {
    e.preventDefault();
    if (!categoryId) return setMessage({ text: t("Pick a category"), error: true });
    api
      .addRule(pattern, categoryId)
      .then((n) => {
        setPattern("");
        setMessage({ text: t(n === 1 ? "Rule added · {n} transaction categorized" : "Rule added · {n} transactions categorized", { n }), error: false });
        onChanged();
      })
      .catch((err) => setMessage({ text: String(err), error: true }));
  };

  const remove = (id: string) =>
    api
      .deleteRule(id)
      .then(onChanged)
      .catch((err) => setMessage({ text: String(err), error: true }));

  return (
    <Card className="gap-0 py-0">
      <CardHeader className="flex flex-row items-center justify-between gap-4 py-5">
        <div>
          <CardTitle>{t("Categorization rules")}</CardTitle>
          <CardDescription>
            {t("New transactions whose description contains these words get the category automatically.")}
          </CardDescription>
        </div>
        <Button variant="outline" onClick={() => setOpen((v) => !v)}>
          {open ? t("Close") : t("Show {n}", { n: rules.length })}
        </Button>
      </CardHeader>
      {open && (
        <CardContent className="space-y-5 border-t py-5">
          <form onSubmit={add} className="flex flex-wrap items-center gap-2">
            <Input
              value={pattern}
              onChange={(e) => setPattern(e.target.value)}
              placeholder={t('Description contains… e.g. "padaria"')}
              className="h-8 w-full sm:w-72"
              autoCapitalize="off"
              autoCorrect="off"
              spellCheck={false}
            />
            <CategorySelect categories={categories} value={categoryId} onChange={setCategoryId} />
            <Button type="submit" size="sm">
              {t("Add rule")}
            </Button>
            {message && (
              <span className={message.error ? "text-sm text-red-600 dark:text-red-400" : "text-muted-foreground text-sm"}>
                {message.text}
              </span>
            )}
          </form>
          <div className="space-y-3">
            {categories.map((c) => {
              const own = rules.filter((r) => r.category_id === c.id);
              if (own.length === 0) return null;
              return (
                <div key={c.id} className="grid grid-cols-[7rem_1fr] gap-3 text-sm sm:grid-cols-[11rem_1fr]">
                  <span className="text-muted-foreground pt-0.5">{t(c.name)}</span>
                  <div className="flex flex-wrap gap-1.5">
                    {own.map((r) => (
                      <span key={r.id} className="bg-muted inline-flex items-center gap-1 rounded-md py-0.5 pr-1 pl-2">
                        {r.pattern}
                        <button
                          type="button"
                          onClick={() => remove(r.id)}
                          className="text-muted-foreground hover:text-foreground rounded-sm"
                          aria-label={t("Delete rule {pattern}", { pattern: r.pattern })}
                        >
                          <X className="size-3.5" />
                        </button>
                      </span>
                    ))}
                  </div>
                </div>
              );
            })}
          </div>
        </CardContent>
      )}
    </Card>
  );
}
