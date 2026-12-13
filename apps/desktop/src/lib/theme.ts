export type ThemePref = "system" | "light" | "dark";
const KEY = "jabuti.theme";
const dark = window.matchMedia("(prefers-color-scheme: dark)");

export const getTheme = (): ThemePref => {
  const v = localStorage.getItem(KEY);
  return v === "light" || v === "dark" ? v : "system";
};

function apply() {
  const pref = getTheme();
  document.documentElement.classList.toggle("dark", pref === "dark" || (pref === "system" && dark.matches));
}

export function setTheme(pref: ThemePref) {
  localStorage.setItem(KEY, pref);
  apply();
}

/** Follows the OS light/dark setting unless the person picked one (shadcn switches on `.dark`). */
export function initTheme() {
  apply();
  dark.addEventListener("change", apply);
}
