import { Check, Copy, Download } from "lucide-react";
import { useEffect, useState } from "react";

import { Button } from "@/components/ui/button";
import { api, type TaxSheet as Sheet } from "@/lib/api";
import { formatMoney } from "@/lib/format";
import { t } from "@/lib/i18n";
import { isServer } from "@/server/account";

/** A value with a button that copies it, for pasting into the tax program. */
function Field({ label, value }: { label: string; value: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="flex min-w-0 items-start gap-1">
      <div className="min-w-0 flex-1">
        <p className="text-muted-foreground text-xs">{label}</p>
        <p className="text-sm break-words">{value}</p>
      </div>
      <Button
        size="icon"
        variant="ghost"
        className="size-7 shrink-0"
        aria-label={t("Copy {field}", { field: label })}
        onClick={() =>
          navigator.clipboard.writeText(value).then(() => {
            setCopied(true);
            setTimeout(() => setCopied(false), 1500);
          })
        }
      >
        {copied ? <Check /> : <Copy />}
      </Button>
    </div>
  );
}

/** Money as the program takes it: digits and a decimal comma, no currency sign. */
const plain = (v: string) => formatMoney(v, "BRL").replace(/[^\d.,-]/g, "");

const SECTION = {
  exempt: () => t("Exempt and non-taxable income"),
  exclusive: () => t("Income taxed exclusively at source"),
  unknown: () => t("Other income (check the form)"),
};

/** The return's own fields, ready to copy or export, for one person's B3 assets. */
export function TaxSheet({ owner, year }: { owner: string | null; year: number }) {
  const [sheet, setSheet] = useState<Sheet | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  const [exportError, setExportError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setSaved(null);
    api
      .taxSheet(owner, year)
      .then(setSheet)
      .catch((e) => setError(String(e)));
  }, [owner, year]);

  if (error) return <p className="text-sm text-red-600 dark:text-red-400">{error}</p>;
  if (!sheet || (sheet.assets.length === 0 && sheet.income.length === 0)) return null;
  // ETFs aren't in the CVM's company and FII lists: only stocks and FIIs can be found there.
  const missingCnpj = sheet.assets.some((a) => !a.cnpj && a.class !== "etf");
  return (
    <section className="space-y-3">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h3 className="font-medium">{t("For the tax program")}</h3>
          <p className="text-muted-foreground text-sm">
            {isServer
              ? t("Each asset's fields as the {next} program asks for them. Copy each one.", { next: year + 1 })
              : t("Each asset's fields as the {next} program asks for them. Copy each one, or export them all.", {
                  next: year + 1,
                })}
          </p>
        </div>
        {!isServer && (
        <Button
          variant="outline"
          size="sm"
          onClick={() =>
            api
              .exportTaxSheet(owner, year)
              .then((path) => {
                setSaved(path);
                setExportError(null);
              })
              .catch((e) => setExportError(String(e)))
          }
        >
          <Download />
          {t("Export CSV")}
        </Button>
        )}
      </div>
      {saved && (
        <p className="text-muted-foreground text-sm" role="status">
          {t("Saved to {path}", { path: saved })}
        </p>
      )}
      {exportError && (
        <p className="text-sm text-red-600 dark:text-red-400" role="alert">
          {exportError}
        </p>
      )}
      {missingCnpj && (
        <p className="text-muted-foreground text-sm">
          {t("No CNPJ for some assets: open the Screener once to download the CVM's list of companies and funds.")}
        </p>
      )}

      <div className="divide-y rounded-lg border">
        {sheet.assets.map((a) => (
          <div key={a.ticker} className="space-y-2 p-4">
            <div className="flex flex-wrap items-baseline justify-between gap-2">
              <p className="font-medium">{a.ticker}</p>
              <p className="text-muted-foreground text-xs">
                {t("Assets and rights")} ·{" "}
                {a.group && a.code
                  ? t("group {group}, code {code}", { group: a.group, code: a.code })
                  : a.group
                    ? t("group {group}, code: check the fund's report", { group: a.group })
                    : t("group and code: check the broker's report")}
              </p>
            </div>
            <div className="grid gap-2 sm:grid-cols-[1fr_auto_auto]">
              <Field label={t("Description")} value={a.description} />
              <Field label={`31/12/${year - 1}`} value={plain(a.before)} />
              <Field label={`31/12/${year}`} value={plain(a.after)} />
            </div>
            {a.cnpj && (
              <div className="max-w-xs">
                <Field label="CNPJ" value={a.cnpj} />
              </div>
            )}
          </div>
        ))}
        {sheet.income.map((i) => (
          <div key={`${i.ticker}-${i.kind}`} className="space-y-2 p-4">
            <div className="flex flex-wrap items-baseline justify-between gap-2">
              <p className="font-medium">{i.ticker}</p>
              <p className="text-muted-foreground text-xs">
                {SECTION[i.section]()}
                {i.code && ` · ${t("code {code}", { code: i.code })}`}
              </p>
            </div>
            <div className="grid gap-2 sm:grid-cols-3">
              {i.cnpj && <Field label="CNPJ" value={i.cnpj} />}
              {i.payer && <Field label={t("Paying source")} value={i.payer} />}
              <Field label={t("Amount")} value={plain(i.total)} />
            </div>
          </div>
        ))}
      </div>
    </section>
  );
}
