import { ArrowRight, CreditCard } from "lucide-react";
import type { CSSProperties } from "react";

import { Button } from "@/components/ui/button";
import type { Account, CardBill, CardOutlook } from "@/lib/api";
import { formatDate, formatMoney, isNegative } from "@/lib/format";
import { t, tName } from "@/lib/i18n";
import { cn } from "@/lib/utils";

// Each logo file's address. See assets/banks/README.md for where each comes from.
const LOGOS = import.meta.glob<string>("../assets/banks/*.svg", { eager: true, query: "?url", import: "default" });

// A bank's colour and logo file by a word of its name. `symbol`: the logo's left end is its
// symbol alone (or the logo is all symbol), so it fits a small circle; a number is how wide the
// symbol is against the logo's height, when it is wider.
const BRANDS: [word: string, colour: string, logo?: string, symbol?: true | number][] = [
  ["nubank", "#820ad1", "nubank", true],
  ["nu pagamentos", "#820ad1", "nubank", true],
  ["itaú", "#ec7000", "itau", true],
  ["itau", "#ec7000", "itau", true],
  ["bradesco", "#cc092f", "bradesco", true],
  ["santander", "#d40000", "santander", true],
  ["banco do brasil", "#fcec00", "bb", true],
  ["caixa", "#005ca9", "caixa"],
  ["inter", "#ff7a00", "inter", 1.04],
  ["c6", "#242424", "c6"],
  ["btg", "#0b2859", "btg", 1.1],
  ["xp", "#1f1f1f", "xp"],
  ["picpay", "#11c76f", "picpay", true],
  ["mercado pago", "#00a5e0", "mercadopago", true],
  ["wise", "#9fe870"],
  ["pagbank", "#1bb99a", "pagseguro", true],
  ["pagseguro", "#1bb99a", "pagseguro", true],
  ["sicredi", "#2f7d0c", "sicredi", true],
  ["sicoob", "#003641"],
  ["safra", "#1a2451"],
  ["neon", "#0090d4"],
  ["banrisul", "#0a4ea0", "banrisul", 1.27],
  ["original", "#00a857", "original", 0.92],
];
const NEUTRAL = "#3f3f46";

/** The brand colour, the text colour that reads on it (white or near-black, by contrast), and the logo. */
export function brand(institution: string): { bg: string; fg: string; logo?: string; symbol?: CSSProperties } {
  // Whole words only: "xp" is not in "express".
  const name = ` ${institution.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ")} `;
  const [, bg, file, square] = BRANDS.find(([word]) => name.includes(` ${word} `)) ?? ["", NEUTRAL];
  // WCAG relative luminance; above 0.18 near-black has the better contrast.
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(bg.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  const logo = file && LOGOS[`../assets/banks/${file}.svg`];
  // As a mask on a box of the symbol's own shape (1rem on its longer side): the logo's left end.
  const wide = square === true ? 1 : (square ?? 1);
  const mask = `url("${logo}") left center / auto 100% no-repeat`;
  const symbol = logo && square ? { mask, WebkitMask: mask, width: `${wide / Math.max(wide, 1)}rem`, height: `${1 / Math.max(wide, 1)}rem` } : undefined;
  return { bg, fg: 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.18 ? "#111111" : "#ffffff", logo, symbol };
}

const unsigned = (amount: string) => amount.replace("-", "");

function Row({ label, value }: { label: string; value: string }) {
  return (
    <span className="flex items-baseline justify-between gap-3 text-xs">
      <span className="min-w-0 opacity-90">{label}</span>
      <span className="shrink-0 font-medium tabular-nums">{value}</span>
    </span>
  );
}

/** A credit card drawn as a card: the bill adding up, the one to pay, and the limit in use. */
function CardArt({ a, bill, outlook, owner, today, onOpen }: { a: Account; bill?: CardBill; outlook?: CardOutlook; owner?: string; today: string; onOpen: () => void }) {
  const { bg, fg, logo } = brand(a.institution);
  // The logo as a mask: its shape in the card's text colour, like the print on a card.
  const mask = logo && `url("${logo}") left center / contain no-repeat`;
  const money = (v: string) => formatMoney(v, a.currency);
  const used = unsigned(a.balance);
  // Number() only for the bar's proportion.
  const share = a.credit_limit ? Math.min(Number(used) / Number(a.credit_limit), 1) : null;
  const open = outlook?.open_cycle;
  // Whole days from today to the day the bill closes; the count only when the card pins the day.
  const days = outlook?.closes ? Math.round((Date.parse(outlook.closes) - Date.parse(today)) / 86_400_000) : null;
  const closing =
    days === null || !outlook?.closes
      ? null
      : !outlook.closes_exact
        ? t("Open bill · closes around {date}", { date: formatDate(outlook.closes) })
        : days <= 0
          ? t("Open bill · closes today")
          : days === 1
            ? t("Open bill · closes tomorrow")
            : t("Open bill · closes in {n} days", { n: days });
  const head =
    open != null
      ? { label: closing ?? (outlook?.next_due ? t("Open bill · around {date}", { date: formatDate(outlook.next_due) }) : t("Open bill")), value: money(open) }
      : bill
        ? { label: t("Closed bill · due {date}", { date: formatDate(bill.due_date) }), value: money(bill.total) }
        : { label: t("No open bill"), value: null };
  return (
    <button
      type="button"
      onClick={onOpen}
      className="focus-visible:ring-ring/50 relative flex min-h-40 flex-col justify-between gap-4 overflow-hidden rounded-2xl p-4 text-left shadow-sm outline-none focus-visible:ring-2"
      style={{ background: `linear-gradient(135deg, ${bg}, color-mix(in oklab, ${bg}, black 35%))`, color: fg }}
    >
      {/* Two soft circles, like the print on a card. */}
      <span className="pointer-events-none absolute -top-10 -right-8 size-36 rounded-full bg-current opacity-[0.07]" aria-hidden />
      <span className="pointer-events-none absolute -right-16 -bottom-16 size-44 rounded-full bg-current opacity-[0.05]" aria-hidden />
      <span className="flex items-start justify-between gap-3">
        <span className="min-w-0">
          {mask ? (
            <span role="img" aria-label={a.institution} className="mb-1 block h-8 w-28 bg-current" style={{ mask, WebkitMask: mask }} />
          ) : (
            <span className="block truncate font-semibold">{a.institution}</span>
          )}
          <span className="block truncate text-xs opacity-80">{[tName(a.name), owner].filter(Boolean).join(" · ")}</span>
        </span>
        <CreditCard className="size-5 shrink-0 opacity-80" aria-hidden />
      </span>
      <span className="space-y-1.5">
        {/* The bill is the headline: it is the number the bank's app shows. */}
        <span className="block">
          <span className="block text-xs opacity-80">{head.label}</span>
          {head.value && <span className="block text-xl font-semibold tabular-nums">{head.value}</span>}
        </span>
        {open != null && closing && outlook?.next_due && <Row label={t("Due around")} value={formatDate(outlook.next_due)} />}
        {open != null && bill && <Row label={t("Closed bill · due {date}", { date: formatDate(bill.due_date) })} value={money(bill.total)} />}
        {share !== null && (
          <span className="block h-1.5 overflow-hidden rounded-full bg-current/20" aria-hidden>
            <span className="block h-full rounded-full bg-current" style={{ width: `${Math.max(share * 100, 2)}%` }} />
          </span>
        )}
        {/* Everything owed on the card: the bills and the installments still to come. */}
        <Row label={t("Limit in use")} value={a.credit_limit ? t("{used} of {limit}", { used: money(used), limit: money(a.credit_limit) }) : money(used)} />
      </span>
    </button>
  );
}

/**
 * What the Home page opens with: each bank account's balance as a small tile, and each credit
 * card as a card. Investments have their own page, so they are left out.
 */
export function Wallet({
  accounts,
  bills,
  cards: outlooks,
  owners,
  onOpen,
  onCard,
}: {
  accounts: Account[];
  bills: CardBill[];
  cards: CardOutlook[];
  /** Account id -> owner; shown when the household has more than one person. */
  owners?: Record<string, string>;
  onOpen: () => void;
  /** A tap on a card: `open` says whether its open bill is known. */
  onCard: (card: Account, open: boolean) => void;
}) {
  const banks = accounts.filter((a) => a.kind === "checking" || a.kind === "savings" || a.kind === "cash");
  const cards = accounts.filter((a) => a.kind === "credit_card");
  if (banks.length + cards.length === 0) return null;
  const today = new Date().toLocaleDateString("en-CA");
  const heading = "text-muted-foreground text-sm font-medium";

  return (
    <section className="space-y-3">
      {banks.length > 0 && (
        <>
          <div className="flex items-center justify-between">
            <h2 className={heading}>{t("Accounts")}</h2>
            <Button variant="ghost" size="sm" className="text-muted-foreground -mr-2 max-md:h-11" onClick={onOpen}>
              {t("See all")} <ArrowRight />
            </Button>
          </div>
          <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-4">
            {banks.map((a) => {
              const { bg, fg, symbol } = brand(a.institution);
              return (
                <button
                  key={a.id}
                  type="button"
                  onClick={onOpen}
                  className="bg-card hover:border-primary/40 focus-visible:ring-ring/50 min-w-0 space-y-2 rounded-xl border p-3 text-left shadow-xs transition-colors outline-none focus-visible:ring-2"
                >
                  <span className="flex items-center gap-2">
                    <span className="flex size-7 shrink-0 items-center justify-center rounded-full text-xs font-semibold" style={{ background: bg, color: fg }} aria-hidden>
                      {symbol ? <span className="block bg-current" style={symbol} /> : a.institution.trim().charAt(0).toUpperCase()}
                    </span>
                    <span className="min-w-0">
                      <span className="block truncate text-sm font-medium">{a.institution}</span>
                      <span className="text-muted-foreground block truncate text-xs">
                        {[tName(a.name), owners?.[a.id]].filter(Boolean).join(" · ")}
                      </span>
                    </span>
                  </span>
                  <span className={cn("block truncate font-semibold tabular-nums", isNegative(a.balance) && "text-red-600 dark:text-red-400")}>
                    {formatMoney(a.balance, a.currency)}
                  </span>
                </button>
              );
            })}
          </div>
        </>
      )}
      {cards.length > 0 && (
        <>
          <h2 className={cn(heading, banks.length > 0 && "pt-2")}>{t("Cards")}</h2>
          {/* As many as fit at a width where the lines under the bill do not wrap. */}
          <div className="grid grid-cols-[repeat(auto-fill,minmax(min(100%,18rem),1fr))] gap-3">
            {cards.map((a) => {
              const outlook = outlooks.find((o) => o.account_id === a.id);
              return (
                <CardArt
                  key={a.id}
                  a={a}
                  bill={bills.find((b) => b.account_id === a.id && b.due_date >= today)}
                  outlook={outlook}
                  owner={owners?.[a.id]}
                  today={today}
                  onOpen={() => onCard(a, outlook?.open_cycle != null)}
                />
              );
            })}
          </div>
        </>
      )}
    </section>
  );
}
