import { useEffect, useState } from "react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { api, type Category, type RuleOffer as Offer } from "@/lib/api";
import { t } from "@/lib/i18n";

/** "Always file X as Y?" after a manual change, with how many past transactions it would fix. */
export function RuleOffer({
  description,
  category,
  onDone,
}: {
  description: string;
  category: Category;
  onDone: (message: string | null) => void;
}) {
  const [pattern, setPattern] = useState<string | null>(null);
  const [offer, setOffer] = useState<Offer | null>(null);

  useEffect(() => {
    let live = true;
    const t = setTimeout(
      () =>
        api
          .previewRule(description, pattern, category.id)
          .then((o) => live && setOffer(o))
          .catch(() => live && setOffer(null)),
      pattern === null ? 0 : 250,
    );
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [description, pattern, category.id]);

  if (!offer) return null;
  const create = () =>
    api
      .addRule(offer.pattern, category.id, true)
      .then((n) =>
        onDone(
          t(n === 1 ? "Rule added · {n} transaction filed as {category}" : "Rule added · {n} transactions filed as {category}", {
            n,
            category: t(category.name),
          }),
        ),
      )
      .catch((e) => onDone(String(e)));

  return (
    <div className="bg-muted/50 flex flex-wrap items-center gap-2 px-6 py-3 text-sm">
      <span>{t("Always file transactions with")}</span>
      <Input
        value={pattern ?? offer.pattern}
        onChange={(e) => setPattern(e.target.value)}
        className="h-8 w-48"
        aria-label={t("Words to match")}
      />
      <span>
        {t("as")} <strong>{t(category.name)}</strong>?
        {offer.changes > 0 && (
          <span className="text-muted-foreground">
            {" "}
            {t(offer.changes === 1 ? "Also fixes {n} past transaction." : "Also fixes {n} past transactions.", {
              n: offer.changes,
            })}
          </span>
        )}
      </span>
      <div className="ml-auto flex gap-2">
        <Button size="sm" onClick={create}>
          {t("Create rule")}
        </Button>
        <Button size="sm" variant="ghost" onClick={() => onDone(null)}>
          {t("Not now")}
        </Button>
      </div>
    </div>
  );
}
