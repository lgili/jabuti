import { openUrl } from "@tauri-apps/plugin-opener";
import { PluggyConnect } from "pluggy-connect-sdk";

import { api } from "@/lib/api";
import { t } from "@/lib/i18n";
import { isPhone } from "@/lib/platform";

// Codes for "the widget could not start at all" (vs. a wrong password the person can retry).
const FATAL = new Set(["CONNECT_EMBED_ORIGIN_NOT_ALLOWED", "CONNECT_CONFIG_UNAVAILABLE"]);

/**
 * Opens Pluggy's own login widget over the app. Resolves with the item id the person
 * authorized, or null if they closed it. With `itemId`, re-authorizes that item.
 */
export async function openPluggyConnect(owner: string, itemId?: string): Promise<string | null> {
  // A phone's webview can't open windows (the Mac routes them in on_new_window). The SDK's
  // path for apps in a webview, Cordova, asks the host to open links instead: this answers it
  // with the phone's browser. OAuth logins are handled below, from the item's status.
  if (isPhone) {
    const open = (url: string) => {
      if (url.startsWith("https://")) openUrl(url).catch(() => {});
      return null;
    };
    Object.assign(window, { cordova: { InAppBrowser: { open } } });
  }
  const start = await api.pluggyConnectStart(owner, itemId ?? null);
  return new Promise((resolve, reject) => {
    let lastError: string | null = null;
    // The item Pluggy made once the login went through: kept even if the widget never finishes.
    let loggedIn: string | null = null;
    let settled = false;
    const finish = (id: string | null, error?: string) => {
      if (settled) return;
      settled = true;
      clearInterval(poll);
      cancel?.remove();
      if (error && !id) reject(new Error(error));
      else resolve(id);
    };
    // Phone only. The widget's own close asks "are you sure?", a dialog the phone's webview
    // never shows, so it can't be closed: this button can.
    const cancel = isPhone ? document.createElement("button") : null;
    let opened: string | null = null;
    // After the browser login the widget no longer follows the item (the phone paused the app
    // meanwhile), so the app asks Pluggy itself until the bank's data is in or it gives up.
    let poll: ReturnType<typeof setInterval> | undefined;
    let updatingSince = 0;
    const follow = () => {
      if (poll) return;
      poll = setInterval(() => {
        if (!loggedIn) return;
        const id = loggedIn;
        api
          .pluggyItemStatus(owner, id)
          .then((status) => {
            if (status === "WAITING_USER_INPUT" || status === null) return;
            if (status === "UPDATING") {
              updatingSince ||= Date.now();
              // Banks with a long history take minutes; the rest arrives on the next sync.
              if (Date.now() - updatingSince < 60_000) return;
            }
            connect.destroy().catch(() => {});
            finish(id);
          })
          .catch(() => {});
      }, 3000);
    };
    const connect = new PluggyConnect({
      connectToken: start.token,
      selectedConnectorId: start.connector_id ?? undefined,
      updateItem: itemId,
      language: "pt",
      // Logins happen in the system browser (see on_new_window); the widget follows the item status.
      forceOauthInBrowser: true,
      theme: document.documentElement.classList.contains("dark") ? "dark" : "light",
      onEvent: (p) => {
        const item = "item" in p ? p.item : null;
        if ((p.event === "LOGIN_SUCCESS" || p.event === "LOGIN_MFA_SUCCESS") && item) loggedIn = item.id;
        if (!isPhone || !item) return;
        if (item.status === "WAITING_USER_INPUT") {
          // An OAuth login (Meu Pluggy) waits for the person to authorize in a page the widget
          // can't open here. Pluggy puts that page's address in the item's parameter.
          const url = oauthUrl(item);
          if (url && url !== opened) {
            opened = url;
            openUrl(url).catch(() => {});
            follow();
          }
        } else if (loggedIn && opened) {
          // Authorized: the bank's data is on its way, so don't wait for the widget's last screen.
          connect.destroy().catch(() => {});
          finish(loggedIn);
        }
      },
      onSuccess: ({ item }) => {
        finish(item.id);
      },
      onError: (e) => {
        if (e.code && FATAL.has(e.code)) finish(null, e.message);
        lastError = e.message;
      },
      onClose: () => {
        finish(loggedIn, lastError ?? undefined);
      },
    });
    if (cancel) {
      cancel.textContent = t("Cancel");
      cancel.className =
        "bg-background text-foreground fixed bottom-[max(1rem,env(safe-area-inset-bottom))] left-1/2 z-[2147483647] -translate-x-1/2 rounded-full border px-5 py-2 text-sm shadow-lg";
      cancel.onclick = () => {
        connect.destroy().catch(() => {});
        finish(loggedIn, lastError ?? undefined);
      };
      document.body.append(cancel);
    }
    connect.init().catch((e) => finish(null, String(e)));
  });
}

/** The authorization page of an item waiting for an OAuth login, wherever Pluggy put it. */
function oauthUrl(item: { parameter?: unknown }): string | null {
  const p = item.parameter;
  if (!p || typeof p !== "object") return null;
  const found = Object.values(p).find((v) => typeof v === "string" && v.startsWith("https://"));
  return typeof found === "string" ? found : null;
}
