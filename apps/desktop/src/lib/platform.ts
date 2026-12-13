/** The iOS app runs the same UI in a WKWebView, which says so in its user agent. */
export const isPhone = /iPhone|iPad|iPod/.test(navigator.userAgent);
