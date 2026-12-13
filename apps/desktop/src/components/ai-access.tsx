import { Check, Copy } from "lucide-react";
import { useEffect, useState } from "react";

import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { api, type AiAccess as Access, type AiLevel } from "@/lib/api";
import { t } from "@/lib/i18n";

const LEVELS: [AiLevel, string, string][] = [
  ["off", t("Off"), t("Assistants can't read anything.")],
  ["summaries", t("Summaries"), t("Balances, totals per category, money flow, investments and their tax. No transaction text.")],
  ["details", t("Everything"), t("Also transactions and subscriptions. CPF/CNPJ numbers are always hidden.")],
];

/** The privacy gate for the read-only MCP server (Claude, ChatGPT, Cursor...). */
export function AiAccess() {
  const [access, setAccess] = useState<Access | null>(null);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.aiAccess().then(setAccess).catch((e) => setError(String(e)));
  }, []);
  if (!access) return error ? <p className="text-sm text-red-600">{error}</p> : null;

  const config = JSON.stringify({ mcpServers: { jabuti: { command: access.command, args: ["--mcp"] } } }, null, 2);
  const choose = (level: AiLevel) =>
    api
      .setAiAccess(level)
      .then(() => setAccess({ ...access, level }))
      .catch((e) => setError(String(e)));

  return (
    <Card>
      <CardContent className="space-y-3 text-sm">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <p className="font-medium">{t("AI assistants (MCP)")}</p>
            <p className="text-muted-foreground">
              {t(
                "Let an assistant on this computer answer questions about your money. Read-only: it can never change anything.",
              )}
            </p>
          </div>
          <div className="flex gap-1" role="group" aria-label={t("What assistants may read")}>
            {LEVELS.map(([level, label]) => (
              <Button
                key={level}
                size="sm"
                variant={access.level === level ? "default" : "ghost"}
                aria-pressed={access.level === level}
                onClick={() => choose(level)}
              >
                {label}
              </Button>
            ))}
          </div>
        </div>
        <p className="text-muted-foreground">{LEVELS.find(([l]) => l === access.level)?.[2]}</p>
        {access.level !== "off" && (
          <div className="space-y-1">
            <p className="text-muted-foreground">
              {t("Add this to your assistant's MCP settings (in Claude Desktop: Settings → Developer → Edit config):")}
            </p>
            <div className="relative">
              <pre className="bg-muted overflow-x-auto rounded-md p-3 pr-12 text-xs">{config}</pre>
              <Button
                size="icon"
                variant="ghost"
                className="absolute top-1 right-1"
                aria-label={t("Copy configuration")}
                onClick={() =>
                  navigator.clipboard.writeText(config).then(() => {
                    setCopied(true);
                    setTimeout(() => setCopied(false), 1500);
                  })
                }
              >
                {copied ? <Check /> : <Copy />}
              </Button>
            </div>
          </div>
        )}
        {error && <p className="text-red-600">{error}</p>}
      </CardContent>
    </Card>
  );
}
