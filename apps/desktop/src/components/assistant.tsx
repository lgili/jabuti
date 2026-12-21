import { ArrowUp, Check, Settings2, Sparkles } from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";

import { PageHeader } from "@/components/shell";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { type AiChat, type AiMessage, type AiProposal, type AiProvider, api } from "@/lib/api";
import { formatMoney } from "@/lib/format";
import { t } from "@/lib/i18n";

const DEFAULT_MODEL: Record<AiProvider, string> = { anthropic: "claude-opus-5-5", ollama: "qwen3" };

const EXAMPLES = [
  t("How much did I spend this month?"),
  t("Where did my money go last month?"),
  t("Did my investments beat the CDI this year?"),
];

/** The assistant's visible text in a turn (tool calls and thinking are left out). */
function text(m: AiMessage): string {
  if (typeof m.content === "string") return m.content;
  return m.content
    .filter((b) => b.type === "text")
    .map((b) => b.text as string)
    .join("\n\n");
}

// The conversation and the cards' state outlive the page, so switching tabs keeps Undo around.
let savedMessages: AiMessage[] = [];
type CardState = "open" | "applied" | "dismissed";
const cardStates = new Map<string, CardState>();

type Block = { type: string } & Record<string, unknown>;
const blocks = (m: AiMessage): Block[] => (typeof m.content === "string" ? [] : m.content);

/** Proposals the assistant made in a turn, read from the checked tool results. */
function proposals(m: AiMessage, all: AiMessage[]): { id: string; proposal: AiProposal }[] {
  const results = new Map<string, Block>();
  for (const msg of all) for (const b of blocks(msg)) if (b.type === "tool_result") results.set(b.tool_use_id as string, b);
  return blocks(m)
    .filter((b) => b.type === "tool_use" && String(b.name).startsWith("propose_"))
    .flatMap((b) => {
      const r = results.get(b.id as string);
      if (!r || r.is_error) return [];
      try {
        return [{ id: b.id as string, proposal: JSON.parse(r.content as string).proposal as AiProposal }];
      } catch {
        return [];
      }
    });
}

/** One suggestion: Apply or Dismiss, then Undo. */
function ProposalCard({ id, proposal: p, onChanged }: { id: string; proposal: AiProposal; onChanged: () => void }) {
  const [state, setStateLocal] = useState<CardState>(cardStates.get(id) ?? "open");
  const setState = (s: CardState) => {
    cardStates.set(id, s);
    setStateLocal(s);
  };
  const [error, setError] = useState<string | null>(null);
  const run = (action: Promise<unknown>, next: typeof state) =>
    action
      .then(() => {
        setState(next);
        setError(null);
        onChanged();
      })
      .catch((e) => setError(t(String(e))));
  const category = t(p.category);
  const title =
    p.kind === "budget"
      ? t("Budget for {category}: {amount} a month", { category, amount: formatMoney(p.amount, p.currency) })
      : t("Rule: descriptions with “{pattern}” go to {category}", { pattern: p.pattern, category });
  const detail =
    p.kind === "budget"
      ? p.previous
        ? t("Replaces the current {amount}.", { amount: formatMoney(p.previous, p.currency) })
        : null
      : t("Also files the uncategorized transactions that match.");
  const apply = () => run(p.kind === "budget" ? api.setBudget(p.category_id, p.currency, p.amount) : api.addRule(p.pattern, p.category_id), "applied");
  const undo = () =>
    run(
      p.kind === "rule"
        ? api.undoRule(p.pattern, p.category_id)
        : p.previous
          ? api.setBudget(p.category_id, p.currency, p.previous)
          : api.deleteBudget(p.category_id, p.currency),
      "open",
    );
  if (state === "dismissed") return null;
  return (
    <div className="w-full max-w-[85%] space-y-2 rounded-2xl border p-4 text-sm">
      <p className="font-medium">{title}</p>
      {detail && <p className="text-muted-foreground">{detail}</p>}
      <div className="flex flex-wrap items-center gap-2">
        {state === "open" ? (
          <>
            <Button size="sm" onClick={apply}>
              {t("Apply")}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setState("dismissed")}>
              {t("Dismiss")}
            </Button>
          </>
        ) : (
          <>
            <span className="text-primary flex items-center gap-1 font-medium">
              <Check className="size-4" aria-hidden />
              {t("Applied")}
            </span>
            <Button size="sm" variant="ghost" onClick={undo}>
              {t("Undo")}
            </Button>
          </>
        )}
      </div>
      {error && (
        <p className="text-red-600 dark:text-red-400" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

/** Chat about your money with your own Claude key or a local Ollama. */
export function AssistantPage({ onChanged }: { onChanged: () => void }) {
  const [chat, setChat] = useState<AiChat | null>(null);
  const [editing, setEditing] = useState(false);
  const [messages, setMessagesLocal] = useState<AiMessage[]>(savedMessages);
  const setMessages = (m: AiMessage[]) => {
    savedMessages = m;
    setMessagesLocal(m);
  };
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = () =>
    api
      .aiChat()
      .then((c) => {
        setChat(c);
        setEditing(c.provider === "anthropic" && !c.has_key);
      })
      .catch((e) => setError(t(String(e))));
  useEffect(() => {
    load();
  }, []);

  const ask = (question: string) => {
    const q = question.trim();
    if (!q || busy) return;
    const before = messages;
    const next: AiMessage[] = [...before, { role: "user", content: q }];
    setMessages(next);
    setInput("");
    setBusy(true);
    setError(null);
    api
      .aiAsk(next)
      .then(setMessages)
      .catch((e) => {
        setMessages(before);
        setInput(q);
        setError(t(String(e)));
      })
      .finally(() => setBusy(false));
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    ask(input);
  };

  if (!chat) return error ? <p className="text-sm text-red-600">{error}</p> : null;
  // The user's words, the assistant's text and its proposals; tool results stay out of sight.
  const shown = messages.filter((m) => text(m).trim() || (m.role === "assistant" && proposals(m, messages).length));

  return (
    <div className="space-y-6">
      <PageHeader
        title={t("Assistant")}
        description={
          chat.provider === "ollama"
            ? t("Runs on your own Ollama: nothing goes to an AI company.")
            : t("Uses your Claude API key: your question and what the assistant reads go to Anthropic.")
        }
        actions={
          <Button variant="ghost" size="sm" onClick={() => setEditing(!editing)} aria-expanded={editing}>
            <Settings2 />
            {t("Settings")}
          </Button>
        }
      />
      {editing && (
        <ChatSettings
          chat={chat}
          onSaved={() => {
            setEditing(false);
            load();
          }}
        />
      )}
      {chat.access === "off" ? (
        <Card>
          <CardContent className="text-muted-foreground text-sm">
            {t("The assistant can't read anything yet. Choose what it may read in Settings → Your data.")}
          </CardContent>
        </Card>
      ) : (
        <Card className="gap-0 py-0">
          <div className="space-y-4 p-6" aria-live="polite">
            {shown.length === 0 && (
              <div className="space-y-3 py-6 text-center">
                <Sparkles className="text-primary mx-auto size-6" aria-hidden />
                <p className="text-muted-foreground text-sm">{t("Ask about your money. The assistant can suggest budgets and rules, but nothing changes until you tap Apply.")}</p>
                <div className="flex flex-wrap justify-center gap-2">
                  {EXAMPLES.map((q) => (
                    <Button key={q} variant="outline" size="sm" disabled={busy} onClick={() => ask(q)}>
                      {q}
                    </Button>
                  ))}
                </div>
              </div>
            )}
            {shown.map((m, i) =>
              m.role === "user" ? (
                <p key={i} className="bg-primary text-primary-foreground ml-auto w-fit max-w-[85%] rounded-2xl px-4 py-2 text-sm whitespace-pre-wrap">
                  {text(m)}
                </p>
              ) : (
                <div key={i} className="space-y-2">
                  {text(m).trim() && <p className="bg-muted w-fit max-w-[85%] rounded-2xl px-4 py-2 text-sm whitespace-pre-wrap">{text(m)}</p>}
                  {proposals(m, messages).map(({ id, proposal }) => (
                    <ProposalCard key={id} id={id} proposal={proposal} onChanged={onChanged} />
                  ))}
                </div>
              ),
            )}
            {busy && <p className="text-muted-foreground animate-pulse text-sm motion-reduce:animate-none">{t("Reading your data…")}</p>}
            {error && (
              <p className="text-sm text-red-600 dark:text-red-400" role="alert">
                {error}
              </p>
            )}
          </div>
          <form onSubmit={submit} className="flex gap-2 border-t p-4">
            <Input
              value={input}
              onChange={(e) => setInput(e.target.value)}
              placeholder={t("Ask something…")}
              aria-label={t("Your question")}
              disabled={busy}
            />
            <Button type="submit" size="icon" disabled={busy || !input.trim()} aria-label={t("Send")}>
              <ArrowUp />
            </Button>
          </form>
        </Card>
      )}
    </div>
  );
}

function ChatSettings({ chat, onSaved }: { chat: AiChat; onSaved: () => void }) {
  const [provider, setProvider] = useState<AiProvider>(chat.provider);
  const [model, setModel] = useState(chat.model === DEFAULT_MODEL[chat.provider] ? "" : chat.model);
  const [key, setKey] = useState("");
  const [url, setUrl] = useState(chat.ollama_url ?? "");
  const [error, setError] = useState<string | null>(null);

  const save = (newKey: string | null) =>
    api
      .setAiChat(provider, model, newKey, provider === "ollama" ? url : null)
      .then(onSaved)
      .catch((e) => setError(t(String(e))));

  return (
    <Card>
      <CardContent className="space-y-4 text-sm">
        <div className="flex gap-1" role="group" aria-label={t("Where the assistant runs")}>
          {(
            [
              ["anthropic", t("Claude (your API key)")],
              ["ollama", t("Ollama (your own)")],
            ] as [AiProvider, string][]
          ).map(([p, label]) => (
            <Button
              key={p}
              size="sm"
              variant={provider === p ? "default" : "ghost"}
              aria-pressed={provider === p}
              onClick={() => {
                setProvider(p);
                setModel("");
              }}
            >
              {label}
            </Button>
          ))}
        </div>
        <label className="block space-y-1">
          <span className="font-medium">{t("Model")}</span>
          <Input value={model} onChange={(e) => setModel(e.target.value)} placeholder={DEFAULT_MODEL[provider]} />
        </label>
        {provider === "anthropic" ? (
          <label className="block space-y-1">
            <span className="font-medium">{t("Claude API key")}</span>
            <Input
              type="password"
              autoComplete="off"
              value={key}
              onChange={(e) => setKey(e.target.value)}
              placeholder={chat.has_key ? t("Saved. Type a new one to replace it.") : "sk-ant-…"}
            />
            <span className="text-muted-foreground block">
              {t("Create one at console.anthropic.com. It's kept in the system keychain, never in Jabuti's database.")}
            </span>
          </label>
        ) : (
          <>
            <label className="block space-y-1">
              <span className="font-medium">{t("Ollama address")}</span>
              <Input value={url} onChange={(e) => setUrl(e.target.value)} placeholder="http://localhost:11434" />
            </label>
            <p className="text-muted-foreground">{t("Install Ollama from ollama.com, then run: ollama pull {model}", { model: model || DEFAULT_MODEL.ollama })}</p>
          </>
        )}
        <div className="flex flex-wrap gap-2">
          <Button size="sm" onClick={() => save(key.trim() ? key : null)} disabled={provider === "anthropic" && !chat.has_key && !key.trim()}>
            {t("Save")}
          </Button>
          {provider === "anthropic" && chat.has_key && (
            <Button size="sm" variant="ghost" onClick={() => save("")}>
              {t("Remove key")}
            </Button>
          )}
        </div>
        {error && <p className="text-red-600">{error}</p>}
      </CardContent>
    </Card>
  );
}
