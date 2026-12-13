/** The phone apps run the same UI in a webview, which says which phone in its user agent. */
export const isPhone = /iPhone|iPad|iPod|Android/.test(navigator.userAgent);
export const isIOS = /iPhone|iPad|iPod/.test(navigator.userAgent);
