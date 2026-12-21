// The server mode's stand-in for Tauri's `invoke` (see apps/server): each command is a POST
// to /api/<command> for the signed-in account. The other Tauri modules are the web demo's
// no-ops (src/demo/tauri-stubs.ts).
import { t } from "@/lib/i18n";

export async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const res = await fetch(`/api/${cmd}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(args ?? {}),
    credentials: "same-origin",
  });
  if (res.status === 401) {
    // Signed out or the session ended: sign in again, then come back here.
    window.location.assign("/auth/login");
    return new Promise<T>(() => {});
  }
  // Like Tauri: the command's error is its message, thrown as is.
  if (res.status === 422) throw await res.json();
  if (res.status === 404) throw t("This only works in the Jabuti app on your computer.");
  if (!res.ok) throw t("The server couldn't do that. Try again in a moment.");
  return (await res.json()) as T;
}
