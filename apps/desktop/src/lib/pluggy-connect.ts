import { openUrl } from "@tauri-apps/plugin-opener";
import { PluggyConnect } from "pluggy-connect-sdk";

import { api } from "@/lib/api";
import { isPhone } from "@/lib/platform";

// Codes for "the widget could not start at all" (vs. a wrong password the person can retry).
const FATAL = new Set(["CONNECT_EMBED_ORIGIN_NOT_ALLOWED", "CONNECT_CONFIG_UNAVAILABLE"]);

/**
 * Opens Pluggy's own login widget over the app. Resolves with the item id the person
 * authorized, or null if they closed it. With `itemId`, re-authorizes that item.
 */
export async function openPluggyConnect(owner: string, itemId?: string): Promise<string | null> {
  // A phone's webview can't open windows (the Mac routes them in on_new_window). The SDK's
  // path for apps in a webview, Cordova, asks the host to open logins instead: this answers it
  // with the phone's browser, and the widget follows the item status as on the Mac.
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
    new PluggyConnect({
      connectToken: start.token,
      selectedConnectorId: start.connector_id ?? undefined,
      updateItem: itemId,
      language: "pt",
      // Logins happen in the system browser (see on_new_window); the widget follows the item status.
      forceOauthInBrowser: true,
      theme: document.documentElement.classList.contains("dark") ? "dark" : "light",
      onSuccess: ({ item }) => resolve(item.id),
      onError: (e) => {
        if (e.code && FATAL.has(e.code)) reject(new Error(e.message));
        lastError = e.message;
      },
      onClose: () => (lastError ? reject(new Error(lastError)) : resolve(null)),
    })
      .init()
      .catch(reject);
  });
}
