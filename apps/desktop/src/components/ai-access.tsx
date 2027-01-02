import { Check, Copy } from "lucide-react";
import { useEffect, useState } from "react";

import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { api, type AiAccess as Access, type AiLevel } from "@/lib/api";
import { t } from "@/lib/i18n";
import { isWeb } from "@/lib/platform";

const LEVELS: [AiLevel, string, string][] = [
  ["off", t("Off"), t("Assistants can't read anything.")],
  ["summaries", t("Summaries"), t("Balances, totals per category, money flow, investments and their tax. No transaction text.")],
  ["details", t("Everything"), t("Also transactions and subscriptions. CPF/CNPJ numbers are always hidden.")],
];

function CopyBlock({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="relative">
      <pre className="bg-muted overflow-x-auto rounded-md p-3 pr-12 text-xs">{text}</pre>
      <Button
        size="icon"
        variant="ghost"
        className="absolute top-1 right-1"
        aria-label={t("Copy configuration")}
        onClick={() =>
          navigator.clipboard.writeText(text).then(() => {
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

/** The privacy gate for the read-only MCP server (Claude, ChatGPT, Cursor...). */
export function AiAccess() {
  const [access, setAccess] = useState<Access | null>(null);
  const [adding, setAdding] = useState(false);
  const [claudeError, setClaudeError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.aiAccess().then(setAccess).catch((e) => setError(String(e)));
  }, []);
  if (!access) return error ? <p className="text-sm text-red-600">{error}</p> : null;

  const config = JSON.stringify({ mcpServers: { jabuti: { command: access.command, args: ["--mcp"] } } }, null, 2);
  const claudeCode = `claude mcp add --scope user jabuti -- '${access.command}' --mcp`;
  const addToClaude = () => {
    setAdding(true);
    setClaudeError(null);
    api
      .addToClaudeDesktop()
      .then(() => setAccess({ ...access, claude: "added" }))
      .catch((e) => setClaudeError(String(e)))
      .finally(() => setAdding(false));
  };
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
        {access.level !== "off" && !isWeb && (
          <div className="space-y-3">
            {access.claude === "added" && (
              <p className="flex items-center gap-2 text-emerald-700 dark:text-emerald-400" role="status">
                <Check className="size-4" aria-hidden />
                {t("Jabuti is in Claude Desktop. Quit Claude (⌘Q) and open it again to start using it.")}
              </p>
            )}
            {access.claude === "missing" && (
              <Button onClick={addToClaude} disabled={adding}>
                {adding ? t("Adding…") : t("Add to Claude Desktop")}
              </Button>
            )}
            {claudeError && (
              <p className="text-red-600 dark:text-red-400" role="alert">
                {t(
                  "Jabuti couldn't add itself to Claude Desktop, so its settings were left as they were. If you edited them by hand, open Claude → Settings → Developer → Edit Config, undo that change and try again.",
                )}{" "}
                <span className="text-muted-foreground">({claudeError})</span>
              </p>
            )}
            <details className="space-y-2">
              <summary className="text-muted-foreground cursor-pointer">
                {t("Other assistants (Claude Code, Cursor, ChatGPT…)")}
              </summary>
              <p className="text-muted-foreground pt-2">{t("Claude Code: run this in the Terminal.")}</p>
              <CopyBlock text={claudeCode} />
              <p className="text-muted-foreground">{t("Others: add this to the assistant's MCP settings.")}</p>
              <CopyBlock text={config} />
            </details>
          </div>
        )}
        {error && <p className="text-red-600">{error}</p>}
      </CardContent>
    </Card>
  );
}
