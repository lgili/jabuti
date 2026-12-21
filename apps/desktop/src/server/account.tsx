// Server build only: who's signed in, their security settings and signing out. The sign-in
// itself is login.tsx; these links lead there and to /auth/logout (apps/server).
import { LogOut, ShieldCheck } from "lucide-react";
import { useEffect, useState } from "react";

import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { t } from "@/lib/i18n";

export const isServer = import.meta.env.MODE === "server";

export function signOut() {
  // What's about this account, for whoever signs in next on this browser: the page it was on
  // and the alerts it was shown. Theme, language and hidden values are the device's.
  for (const key of ["jabuti.page", "jabuti.alerts.sent"]) localStorage.removeItem(key);
  location.assign("/auth/logout");
}

/** A newer released version than this server's, if there is one (the server checks GitHub). */
export function useServerUpdate(running: string | null) {
  const [latest, setLatest] = useState<string | null>(null);
  useEffect(() => {
    if (!isServer) return;
    fetch("/version")
      .then((r) => (r.ok ? r.json() : null))
      .then((v) => setLatest(v?.latest ?? null))
      .catch(() => {});
  }, []);
  return running && latest && newer(latest, running) ? latest : null;
}

/** `a` is a later version than `b` (numbers by dot: 0.10.0 > 0.9.2). */
function newer(a: string, b: string) {
  const n = (v: string) => v.split(/[.-]/).map((p) => parseInt(p, 10) || 0);
  const [x, y] = [n(a), n(b)];
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) > (y[i] ?? 0);
  }
  return false;
}

/** The signed-in person's email, from the sign-in service. */
function useEmail() {
  const [email, setEmail] = useState("");
  useEffect(() => {
    fetch("/.ory/sessions/whoami", { credentials: "same-origin", headers: { Accept: "application/json" } })
      .then((r) => (r.ok ? r.json() : null))
      .then((s) => setEmail(s?.identity?.traits?.email ?? ""))
      .catch(() => {});
  }, []);
  return email;
}

/** The "Your account" section of Settings. */
export function ServerAccount() {
  const email = useEmail();
  return (
    <section className="space-y-3">
      <h2 className="text-muted-foreground text-sm font-medium">{t("Your account")}</h2>
      <Card className="gap-0 py-0">
        <div className="flex flex-wrap items-center justify-between gap-4 px-6 py-5">
          <div className="min-w-0 space-y-0.5">
            <p className="truncate font-medium">{email || t("Signed in")}</p>
            <p className="text-muted-foreground text-sm">
              {t("Signed in with your password and authenticator app. Only you see this account's data.")}
            </p>
          </div>
          <div className="flex gap-2">
            <Button variant="outline" asChild>
              <a href="/login/settings">
                <ShieldCheck />
                {t("Security")}
              </a>
            </Button>
            <Button variant="outline" onClick={signOut}>
              <LogOut />
              {t("Sign out")}
            </Button>
          </div>
        </div>
      </Card>
    </section>
  );
}
