// The server's sign-in screens (login.html, server build only): Jabuti's look, Kratos behind
// (apps/server/src/kratos.rs), reached at /.ory/ through the server's attempt limits. One way
// in for everyone: email, password and a code from an authenticator app.
//   /login/            sign in; ?step=code for the app's code; ?step=refresh to confirm it's you
//   /login/recovery    an invitation link (?flow&code), or a forgotten password (email set up)
//   /login/settings    password, authenticator app and recovery codes (first time, or later)
import { Check, RefreshCw } from "lucide-react";
import React, { useEffect, useState } from "react";
import ReactDOM from "react-dom/client";

import { JabutiMark } from "@/components/shell";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { lang, t } from "@/lib/i18n";
import { initTheme } from "@/lib/theme";
import "@/index.css";

// ---- Kratos ------------------------------------------------------------------------------

type Text = { id: number; text: string; type: string; context?: Record<string, unknown> };
type Node = {
  group: string;
  type: string;
  attributes: { name?: string; id?: string; value?: unknown; src?: string; text?: Text };
  messages: Text[];
};
type Flow = { id: string; state?: string; ui: { nodes: Node[]; messages?: Text[] } };
type Answer = { status: number; body: any };

async function ory(path: string, body?: object): Promise<Answer> {
  const res = await fetch(`/.ory/${path}`, {
    method: body ? "POST" : "GET",
    credentials: "same-origin",
    headers: body ? { Accept: "application/json", "Content-Type": "application/json" } : { Accept: "application/json" },
    body: body ? JSON.stringify(body) : undefined,
  });
  return { status: res.status, body: await res.json().catch(() => null) };
}

const csrf = (f: Flow) => (f.ui.nodes.find((n) => n.attributes.name === "csrf_token")?.attributes.value as string) ?? "";
const node = (f: Flow, key: string) => f.ui.nodes.find((n) => n.attributes.name === key || n.attributes.id === key);

/** Kratos' messages by id, in Jabuti's words; anything else gets a general one. */
function says(m: Text): string {
  switch (m.id) {
    case 4000006:
      return t("That email and password don't match.");
    case 4000008:
      return t("That code isn't right. Check the app and try again.");
    case 4000016:
      return t("That recovery code isn't right, or was already used.");
    case 4000032:
      return t("Use at least 12 characters.");
    case 4000031:
      return t("Your password is too close to your email.");
    case 4000005:
    case 4000034:
      return t("Choose a stronger password.");
    case 4000002:
      return t("Fill in this field.");
    case 4060004:
    case 4060006:
      return t("This code or link doesn't work anymore. Ask for a new one.");
    case 1060003:
      return t("If that email has an account here, a code is on its way.");
    default:
      return m.type === "error" ? t("That didn't work. Try again.") : "";
  }
}

/** Everything a flow says went wrong, as one line. */
function problems(f: Flow | null): string {
  if (!f?.ui) return "";
  const all = [...(f.ui.messages ?? []), ...f.ui.nodes.flatMap((n) => n.messages)];
  return [...new Set(all.map(says).filter(Boolean))].join(" ");
}

/** Only ever to a page of this site. */
function go(to: string) {
  const url = new URL(to, location.origin);
  location.assign(url.origin === location.origin ? url.pathname + url.search : "/login/");
}

/** Answers that mean "go somewhere else" (and what to show for the rest); null to stay. */
function elsewhere(a: Answer): string | null {
  const id = a.body?.error?.id;
  if (a.status === 429) return t("Too many attempts. Wait 15 minutes and try again.");
  // Before redirect_browser_to: that one points at a plain sign-in, which a signed-in person
  // leaves at once, dropping the change they were saving.
  if (id === "session_refresh_required") {
    go("/login/?step=refresh");
    return "";
  }
  if (a.body?.redirect_browser_to) {
    go(a.body.redirect_browser_to);
    return "";
  }
  if (id === "session_already_available") {
    go("/auth/login");
    return "";
  }
  if (id === "session_aal2_required") {
    go("/login/?step=code");
    return "";
  }
  if (a.status === 401) {
    go("/login/");
    return "";
  }
  if (a.status === 410 || id === "self_service_flow_expired") return t("This took too long. Start again.");
  if (a.status >= 500 || !a.body) return t("Sign-in isn't answering. Try again in a minute.");
  return null;
}

// ---- Look --------------------------------------------------------------------------------

function Screen({ title, text, children }: { title: string; text?: React.ReactNode; children: React.ReactNode }) {
  useEffect(() => {
    document.title = `${title} · Jabuti`;
  }, [title]);
  return (
    <main className="bg-background text-foreground flex min-h-svh items-center justify-center p-4 sm:p-6">
      <section className="bg-card w-full max-w-sm rounded-xl border p-6 shadow-sm sm:p-8">
        <div className="mb-8 flex items-center gap-2.5">
          <span className="bg-primary text-primary-foreground flex size-8 items-center justify-center rounded-lg">
            <JabutiMark className="size-6" />
          </span>
          <p className="text-lg font-semibold tracking-tight">Jabuti</p>
        </div>
        <h1 className="mb-2 text-xl font-semibold tracking-tight text-balance">{title}</h1>
        {text && <p className="text-muted-foreground text-sm text-pretty">{text}</p>}
        <div className="mt-6">{children}</div>
      </section>
    </main>
  );
}

function Field({ label, ...props }: { label: string } & React.ComponentProps<typeof Input>) {
  return (
    <div className="grid gap-2">
      <Label htmlFor={props.id}>{label}</Label>
      <Input {...props} />
    </div>
  );
}

function Form({ onSubmit, error, busy, action, className, children }: {
  onSubmit: () => void;
  className?: string;
  error: string;
  busy: boolean;
  action: string;
  children?: React.ReactNode;
}) {
  return (
    <form
      noValidate
      className={`grid gap-4 ${className ?? ""}`}
      onSubmit={(e) => {
        e.preventDefault();
        if (!busy) onSubmit();
      }}
    >
      {children}
      {error && (
        <p role="alert" className="text-destructive text-sm text-pretty">
          {error}
        </p>
      )}
      <Button type="submit" disabled={busy} aria-busy={busy} className="w-full">
        {busy && <RefreshCw className="animate-spin" aria-hidden />}
        {action}
      </Button>
    </form>
  );
}

function Loading() {
  return (
    <main className="bg-background flex min-h-svh items-center justify-center">
      <span className="sr-only">{t("Loading…")}</span>
    </main>
  );
}

/** Runs a flow step: shows what Kratos says, goes where it says; true when it went through. */
function useStep() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function run(send: () => Promise<Answer>, onFlow?: (f: Flow) => void): Promise<Answer | null> {
    setBusy(true);
    setError("");
    try {
      const a = await send();
      const away = elsewhere(a);
      if (away !== null) {
        setError(away);
        return null;
      }
      if (a.body?.ui) onFlow?.(a.body);
      if (a.status >= 400) {
        setError(problems(a.body) || t("That didn't work. Try again."));
        return null;
      }
      return a;
    } catch {
      setError(t("No connection. Check your internet and try again."));
      return null;
    } finally {
      setBusy(false);
    }
  }
  return { busy, error, setError, run };
}

/** Starts (or picks up) a flow; null while loading. */
function useFlow(start: () => Promise<Answer>) {
  const [flow, setFlow] = useState<Flow | null>(null);
  const [failed, setFailed] = useState("");
  useEffect(() => {
    start()
      .then((a) => {
        const away = elsewhere(a);
        if (away !== null) setFailed(away);
        else if (a.body?.ui) setFlow(a.body);
        else setFailed(t("That didn't work. Try again."));
      })
      .catch(() => setFailed(t("No connection. Check your internet and try again.")));
    // Once per page.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  return { flow, setFlow, failed };
}

function Failed({ text }: { text: string }) {
  if (!text) return <Loading />;
  return (
    <Screen title={t("Something went wrong")} text={text}>
      <Button className="w-full" onClick={() => go("/login/")}>
        {t("Start again")}
      </Button>
    </Screen>
  );
}

// ---- Sign in -----------------------------------------------------------------------------

function SignIn({ email }: { email: boolean }) {
  const step = new URLSearchParams(location.search).get("step");
  const { flow, setFlow, failed } = useFlow(() =>
    ory(
      step === "code"
        ? "self-service/login/browser?aal=aal2"
        : step === "refresh"
          ? "self-service/login/browser?refresh=true"
          : "self-service/login/browser",
    ),
  );
  const { busy, error, run } = useStep();
  const [who, setWho] = useState("");
  const [password, setPassword] = useState("");
  const [code, setCode] = useState("");
  const [backup, setBackup] = useState(false);

  if (!flow) return <Failed text={failed} />;
  const after = step === "refresh" ? "/login/settings" : "/auth/login";

  if (step === "code") {
    const send = () =>
      run(
        () =>
          ory(
            `self-service/login?flow=${flow.id}`,
            backup
              ? { method: "lookup_secret", lookup_secret: code.trim(), csrf_token: csrf(flow) }
              : { method: "totp", totp_code: code.replace(/\s/g, ""), csrf_token: csrf(flow) },
          ),
        setFlow,
      ).then((a) => a && go(after));
    return (
      <Screen
        title={backup ? t("Use a recovery code") : t("Code from your authenticator app")}
        text={
          backup
            ? t("One of the codes you saved when you set up the app. Each works once.")
            : t("Open the authenticator app on your phone and type the 6-digit code for Jabuti.")
        }
      >
        <Form onSubmit={send} error={error} busy={busy} action={t("Continue")}>
          <Field
            id="code"
            label={backup ? t("Recovery code") : t("Code")}
            value={code}
            onChange={(e) => setCode(e.target.value)}
            autoComplete="one-time-code"
            inputMode={backup ? "text" : "numeric"}
            autoFocus
            required
            className="tracking-widest tabular-nums"
          />
        </Form>
        <Button
          variant="link"
          className="text-muted-foreground mt-3 h-auto w-full p-0 text-sm font-normal"
          onClick={() => {
            setBackup(!backup);
            setCode("");
          }}
        >
          {backup ? t("Use the authenticator app instead") : t("Lost your phone? Use a recovery code")}
        </Button>
      </Screen>
    );
  }

  // Confirming it's you: Kratos already knows the email (after a wrong password it echoes the
  // typed one too, which mustn't hide the field).
  const known = step === "refresh" ? (node(flow, "identifier")?.attributes.value as string | undefined) : undefined;
  const send = () =>
    run(
      () =>
        ory(`self-service/login?flow=${flow.id}`, {
          method: "password",
          identifier: (known || who).trim(),
          password,
          csrf_token: csrf(flow),
        }),
      setFlow,
    ).then((a) => a && go(after));
  return (
    <Screen
      title={step === "refresh" ? t("Confirm it's you") : t("Sign in")}
      text={step === "refresh" ? t("Type your password again to change your security settings.") : undefined}
    >
      <Form onSubmit={send} error={error} busy={busy} action={step === "refresh" ? t("Confirm") : t("Sign in")}>
        {!known && (
          <Field
            id="email"
            label={t("Email")}
            type="email"
            value={who}
            onChange={(e) => setWho(e.target.value)}
            autoComplete="username"
            autoFocus
            required
          />
        )}
        <Field
          id="password"
          label={t("Password")}
          type="password"
          value={password}
          onChange={(e) => setPassword(e.target.value)}
          autoComplete="current-password"
          autoFocus={!!known}
          required
        />
      </Form>
      {step !== "refresh" &&
        (email ? (
          <Button
            variant="link"
            className="text-muted-foreground mt-3 h-auto w-full p-0 text-sm font-normal"
            onClick={() => go("/login/recovery")}
          >
            {t("Forgot your password?")}
          </Button>
        ) : (
          <p className="text-muted-foreground mt-4 text-center text-xs text-pretty">
            {t("Forgot your password? Ask whoever runs this Jabuti for a new link.")}
          </p>
        ))}
    </Screen>
  );
}

// ---- Invitation, forgotten password ------------------------------------------------------

function Recovery({ email }: { email: boolean }) {
  const params = new URLSearchParams(location.search);
  const id = params.get("flow");
  const given = params.get("code");
  const { flow, setFlow, failed } = useFlow(() =>
    id ? ory(`self-service/recovery/flows?id=${encodeURIComponent(id)}`) : ory("self-service/recovery/browser"),
  );
  const { busy, error, run } = useStep();
  const [address, setAddress] = useState("");
  const [code, setCode] = useState("");
  const [sent, setSent] = useState(false);

  if (!flow) return <Failed text={failed} />;
  const submit = (body: object) =>
    run(() => ory(`self-service/recovery?flow=${flow.id}`, { ...body, csrf_token: csrf(flow) }), setFlow);

  // From an invitation (or a new link from the administrator): the code is in the link.
  if (given && flow.state === "passed_challenge") {
    return <Failed text={t("This code or link doesn't work anymore. Ask for a new one.")} />;
  }
  if (given) {
    return (
      <Screen
        title={t("Welcome to Jabuti")}
        text={t("Your invitation is ready. Next: create your password and link an authenticator app on your phone.")}
      >
        <Form onSubmit={() => submit({ method: "code", code: given })} error={error} busy={busy} action={t("Get started")} />
      </Screen>
    );
  }
  if (!email) {
    return (
      <Screen
        title={t("Forgot your password?")}
        text={t("Ask whoever runs this Jabuti for a new link: it lets you choose a new password.")}
      >
        <Button className="w-full" onClick={() => go("/login/")}>
          {t("Back to sign in")}
        </Button>
      </Screen>
    );
  }
  if (!sent) {
    return (
      <Screen title={t("Forgot your password?")} text={t("We'll email you a code to choose a new one.")}>
        <Form
          onSubmit={() => submit({ method: "code", email: address.trim() }).then((a) => a && setSent(true))}
          error={error}
          busy={busy}
          action={t("Send code")}
        >
          <Field
            id="email"
            label={t("Email")}
            type="email"
            value={address}
            onChange={(e) => setAddress(e.target.value)}
            autoComplete="username"
            autoFocus
            required
          />
        </Form>
      </Screen>
    );
  }
  return (
    <Screen title={t("Check your email")} text={t("If that email has an account here, a code is on its way.")}>
      <Form onSubmit={() => submit({ method: "code", code: code.trim() })} error={error} busy={busy} action={t("Continue")}>
        <Field
          id="code"
          label={t("Code")}
          value={code}
          onChange={(e) => setCode(e.target.value)}
          autoComplete="one-time-code"
          inputMode="numeric"
          autoFocus
          required
          className="tracking-widest tabular-nums"
        />
      </Form>
    </Screen>
  );
}

// ---- Password, authenticator app, recovery codes -----------------------------------------

type Part = "password" | "app" | "codes";

function Steps({ now, parts }: { now: Part; parts: Part[] }) {
  const names: Record<Part, string> = {
    password: t("Password"),
    app: t("Authenticator app"),
    codes: t("Recovery codes"),
  };
  const at = parts.indexOf(now);
  return (
    <ol className="text-muted-foreground mb-6 flex gap-1.5 text-xs" aria-label={t("Steps")}>
      {parts.map((p, i) => (
        <li key={p} className="flex-1" aria-current={i === at ? "step" : undefined}>
          <span className={`mb-1.5 block h-1 rounded-full ${i <= at ? "bg-primary" : "bg-border"}`} />
          <span className={i === at ? "text-foreground font-medium" : undefined}>{names[p]}</span>
        </li>
      ))}
    </ol>
  );
}

function Settings() {
  const id = new URLSearchParams(location.search).get("flow");
  const { flow, setFlow, failed } = useFlow(() =>
    id ? ory(`self-service/settings/flows?id=${encodeURIComponent(id)}`) : ory("self-service/settings/browser"),
  );
  const [recovered, setRecovered] = useState<boolean | null>(null);
  const [me, setMe] = useState("");
  useEffect(() => {
    ory("sessions/whoami").then((a) => {
      setMe(a.body?.identity?.traits?.email ?? "");
      setRecovered(
        (a.body?.authentication_methods ?? []).some((m: { method: string }) => m.method !== "password" && m.method !== "totp"),
      );
    });
  }, []);
  const { busy, error, setError, run } = useStep();
  const [part, setPart] = useState<Part | null>(null);
  const [password, setPassword] = useState("");
  const [code, setCode] = useState("");
  const [codes, setCodes] = useState<string[]>([]);
  const [copied, setCopied] = useState(false);
  const [changed, setChanged] = useState(false);
  // First time (no authenticator app yet, as the page opened): every step, in order.
  const [setup, setSetup] = useState<boolean | null>(null);
  useEffect(() => {
    if (flow && setup === null) setSetup(!node(flow, "totp_unlink"));
  }, [flow, setup]);

  if (!flow || recovered === null || setup === null) return <Failed text={failed} />;
  // Signed in with a password already: it's set. Later: change any of them.
  const parts: Part[] = recovered ? ["password", "app", "codes"] : ["app", "codes"];
  const now: Part | null = part ?? (setup ? parts[0] : null);
  const submit = (body: object) =>
    run(() => ory(`self-service/settings?flow=${flow.id}`, { ...body, csrf_token: csrf(flow) }), setFlow);

  async function newCodes() {
    const a = await submit({ method: "lookup_secret", lookup_secret_regenerate: true });
    const shown = a?.body?.ui ? node(a.body, "lookup_secret_codes")?.attributes.text : undefined;
    const list = (shown?.context?.secrets as { text: string }[] | undefined)?.map((s) => s.text) ??
      (shown?.text ?? "").split(/[\s,]+/).filter(Boolean);
    setCodes(list);
    setPart("codes");
  }

  if (now === "password") {
    return (
      <Screen
        title={setup ? t("Create your password") : t("Change your password")}
        text={t("At least 12 characters. A short sentence is easy to remember and hard to guess.")}
      >
        {setup && <Steps now="password" parts={parts} />}
        <Form
          onSubmit={() =>
            submit({ method: "password", password }).then((a) => {
              if (!a) return;
              setPassword("");
              setChanged(!setup);
              setPart(setup ? "app" : null);
            })
          }
          error={error}
          busy={busy}
          action={setup ? t("Continue") : t("Save")}
        >
          {/* Lets a password manager save the new password under the right email. */}
          <input type="email" autoComplete="username" value={me} readOnly hidden />
          <Field
            id="password"
            label={t("New password")}
            type="password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            autoComplete="new-password"
            autoFocus
            required
          />
        </Form>
      </Screen>
    );
  }

  if (now === "app") {
    const qr = node(flow, "totp_qr")?.attributes.src;
    const key = node(flow, "totp_secret_key")?.attributes.text?.text;
    return (
      <Screen
        title={t("Link an authenticator app")}
        text={t(
          "Your bank data deserves a second lock. Scan this with an authenticator app (Google Authenticator, Microsoft Authenticator, 1Password...), then type the code it shows.",
        )}
      >
        <Steps now="app" parts={parts} />
        {qr && (
          <div className="mb-4 flex justify-center">
            <img src={qr} alt={t("QR code for the authenticator app")} className="size-44 rounded-lg bg-white p-2" />
          </div>
        )}
        {key && (
          // On the phone itself there's nothing to scan: open the app with the key instead.
          <Button asChild variant="outline" className="mb-4 w-full sm:hidden">
            <a href={`otpauth://totp/Jabuti:${encodeURIComponent(me)}?secret=${key}&issuer=Jabuti`}>
              {t("Open in the authenticator app")}
            </a>
          </Button>
        )}
        {key && (
          <p className="text-muted-foreground mb-4 text-center text-xs">
            {t("Can't scan? Type this key in the app:")}
            <code className="text-foreground mt-1 block font-mono text-xs break-all select-all">{key}</code>
          </p>
        )}
        <Form
          onSubmit={() =>
            submit({ method: "totp", totp_code: code.replace(/\s/g, "") }).then((a) => {
              if (!a) return;
              setCode("");
              newCodes();
            })
          }
          error={error}
          busy={busy}
          action={t("Continue")}
        >
          <Field
            id="code"
            label={t("Code from the app")}
            value={code}
            onChange={(e) => setCode(e.target.value)}
            autoComplete="one-time-code"
            inputMode="numeric"
            autoFocus
            required
            className="tracking-widest tabular-nums"
          />
        </Form>
      </Screen>
    );
  }

  if (now === "codes") {
    return (
      <Screen
        title={t("Save your recovery codes")}
        text={t(
          "If you lose your phone, each of these lets you in once. Keep them somewhere safe, away from the phone: a password manager, or printed.",
        )}
      >
        {setup && (
          <div className="print:hidden">
            <Steps now="codes" parts={parts} />
          </div>
        )}
        <ul className="bg-muted mb-4 grid grid-cols-2 gap-x-4 gap-y-1 rounded-lg p-4 font-mono text-sm tabular-nums">
          {codes.map((c) => (
            <li key={c}>{c}</li>
          ))}
        </ul>
        <div className="mb-4 flex gap-2 print:hidden">
          <Button
            variant="outline"
            size="sm"
            className="flex-1"
            onClick={() =>
              navigator.clipboard.writeText(codes.join("\n")).then(
                () => {
                  setError("");
                  setCopied(true);
                },
                () => setError(t("Couldn't copy. Select the codes and copy them.")),
              )
            }
          >
            {copied ? <Check aria-hidden /> : null}
            {copied ? t("Copied") : t("Copy")}
          </Button>
          <Button variant="outline" size="sm" className="flex-1" onClick={() => window.print()}>
            {t("Print")}
          </Button>
        </div>
        <Form
          onSubmit={() =>
            submit({ method: "lookup_secret", lookup_secret_confirm: true }).then((a) => {
              if (!a) return;
              if (setup) go("/auth/login");
              else setPart(null);
            })
          }
          error={error}
          busy={busy}
          action={t("I saved them")}
          className="print:hidden"
        />
      </Screen>
    );
  }

  // Later: what can be changed.
  return (
    <Screen title={t("Security")} text={t("Your password and the second lock on your account.")}>
      <div className="grid gap-2">
        {changed && (
          <p role="status" className="text-muted-foreground mb-2 text-sm">
            {t("Password changed.")}
          </p>
        )}
        <Button variant="outline" className="w-full" onClick={() => setPart("password")}>
          {t("Change your password")}
        </Button>
        <Button variant="outline" className="w-full" disabled={busy} onClick={newCodes}>
          {t("New recovery codes")}
        </Button>
        {error && (
          <p role="alert" className="text-destructive text-sm">
            {error}
          </p>
        )}
        <Button className="mt-2 w-full" onClick={() => go("/")}>
          {t("Back to Jabuti")}
        </Button>
      </div>
    </Screen>
  );
}

// ---- Page --------------------------------------------------------------------------------

function Login() {
  const [email, setEmail] = useState<boolean | null>(null);
  useEffect(() => {
    document.documentElement.lang = lang === "pt" ? "pt-BR" : "en";
    fetch("/auth/options")
      .then((r) => r.json())
      .then((o) => setEmail(!!o.email))
      .catch(() => setEmail(false));
  }, []);
  if (email === null) return <Loading />;
  const page = location.pathname.replace(/^\/login\/?/, "").replace(/\/$/, "");
  if (page === "recovery") return <Recovery email={email} />;
  if (page === "settings") return <Settings />;
  return <SignIn email={email} />;
}

initTheme();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Login />
  </React.StrictMode>,
);
