/** The phone apps run the same UI in a webview, which says which phone in its user agent. */
export const isPhone = /iPhone|iPad|iPod|Android/.test(navigator.userAgent);
/** The self-hosted version, opened in a browser (`vite build --mode web`). */
export const isWeb = import.meta.env.MODE === "web";
export const isIOS = /iPhone|iPad|iPod/.test(navigator.userAgent);
