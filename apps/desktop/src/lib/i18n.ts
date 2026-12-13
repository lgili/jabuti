import { PT } from "@/lib/pt";

export type Lang = "pt" | "en";
const KEY = "jabuti.lang";

// Portuguese for any Portuguese language, Brazilian region (en-BR) or Brazilian time zone; the
// webview may report only "en-US" for an English system set to Brazil, hence the time zone.
function detect(): Lang {
  const saved = localStorage.getItem(KEY);
  if (saved === "pt" || saved === "en") return saved;
  const langs = (navigator.languages?.length ? navigator.languages : [navigator.language]).map((l) => l.toLowerCase());
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  const brazil = /^America\/(Sao_Paulo|Fortaleza|Recife|Bahia|Belem|Maceio|Araguaina|Santarem|Manaus|Cuiaba|Campo_Grande|Porto_Velho|Boa_Vista|Rio_Branco|Eirunepe|Noronha)$/;
  return langs.some((l) => l.startsWith("pt") || l.endsWith("-br")) || brazil.test(zone) ? "pt" : "en";
}

export const lang: Lang = detect();
/** Locale for Intl: "pt-BR", or the system's own for English. */
export const locale: string | undefined = lang === "pt" ? "pt-BR" : undefined;

export function setLang(l: Lang) {
  localStorage.setItem(KEY, l);
  location.reload();
}

/** The English text is the key; missing translations fall back to it. `{name}` takes `vars.name`. */
export function t(en: string, vars?: Record<string, string | number>): string {
  let s = lang === "pt" ? (PT[en] ?? en) : en;
  if (vars) for (const [k, v] of Object.entries(vars)) s = s.replaceAll(`{${k}}`, String(v));
  return s;
}

/** Names built from parts like "Nubank · Prepaid account": translates each known part. */
export const tName = (name: string) => name.split(" · ").map((p) => t(p)).join(" · ");
