import {
  ArrowLeftRight,
  ChartPie,
  Eye,
  EyeOff,
  LayoutDashboard,
  Landmark,
  type LucideIcon,
  RefreshCw,
  Repeat,
  ScanSearch,
  Settings,
  Sparkles,
  TrendingUp,
  Turtle,
} from "lucide-react";
import type { ReactNode } from "react";

import { useVersion } from "@/components/update";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { timeAgo } from "@/lib/format";
import { t } from "@/lib/i18n";
import { cn } from "@/lib/utils";

export type Page = "overview" | "transactions" | "budget" | "subscriptions" | "investments" | "accounts" | "screener" | "assistant" | "settings";

export const NAV: [Page, string, LucideIcon][] = [
  ["overview", t("Home"), LayoutDashboard],
  ["transactions", t("Transactions"), ArrowLeftRight],
  ["budget", t("Budget"), ChartPie],
  ["subscriptions", t("Subscriptions"), Repeat],
  ["investments", t("Investments"), TrendingUp],
  ["screener", t("Screener"), ScanSearch],
  ["accounts", t("Accounts"), Landmark],
  ["assistant", t("Assistant"), Sparkles],
];

// Radix Select can't use "" or null as a value.
const EVERYONE = "__everyone";

function NavItem({
  icon: Icon,
  label,
  active,
  badge,
  onClick,
}: {
  icon: LucideIcon;
  label: string;
  active: boolean;
  badge?: number;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-current={active ? "page" : undefined}
      className={cn(
        "flex h-9 w-full items-center gap-3 rounded-lg px-3 text-sm transition-colors",
        "focus-visible:ring-sidebar-ring outline-none focus-visible:ring-2",
        active
          ? "bg-sidebar-accent text-sidebar-accent-foreground font-medium"
          : "text-sidebar-foreground hover:bg-sidebar-accent/60",
      )}
    >
      <Icon className={cn("size-4", active && "text-sidebar-primary")} aria-hidden />
      <span className="flex-1 text-left">{label}</span>
      {badge ? (
        <span className="bg-sidebar-primary text-sidebar-primary-foreground rounded-full px-1.5 text-xs font-medium tabular-nums">
          {badge}
        </span>
      ) : null}
    </button>
  );
}

export function Sidebar({
  page,
  onNavigate,
  toReview,
  people,
  owner,
  onOwner,
  hidden,
  onHidden,
  lastSync,
  syncing,
  onSync,
}: {
  page: Page;
  onNavigate: (p: Page) => void;
  toReview: number;
  people: string[];
  owner: string | null;
  onOwner: (o: string | null) => void;
  hidden: boolean;
  onHidden: () => void;
  /** Newest sync across connections (ms), or null when nothing is connected. */
  lastSync: number | null;
  syncing: boolean;
  onSync: () => void;
}) {
  const version = useVersion();
  return (
    <aside className="bg-sidebar border-sidebar-border hidden w-60 shrink-0 flex-col border-r md:flex">
      {/* Room for the macOS traffic lights; dragging here moves the window. */}
      <div data-tauri-drag-region className="h-11 shrink-0" />
      <div className="flex items-center gap-2.5 px-5 pb-5">
        <span className="bg-sidebar-primary text-sidebar-primary-foreground flex size-8 items-center justify-center rounded-lg">
          <Turtle className="size-5" aria-hidden />
        </span>
        <div className="leading-tight">
          <p className="text-lg font-semibold tracking-tight">Jabuti</p>
          <p className="text-muted-foreground text-xs">
            {t("Finances")}
            {version && <span className="tabular-nums"> · {version}</span>}
          </p>
        </div>
      </div>

      {people.length >= 2 && (
        <div className="px-3 pb-4">
          <Select value={owner ?? EVERYONE} onValueChange={(v) => onOwner(v === EVERYONE ? null : v)}>
            <SelectTrigger className="bg-card w-full" aria-label={t("Whose money")}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={EVERYONE}>{t("Everyone")}</SelectItem>
              {people.map((p) => (
                <SelectItem key={p} value={p}>
                  {p}
                </SelectItem>
              ))}
              <SelectItem value="shared">{t("Shared")}</SelectItem>
            </SelectContent>
          </Select>
        </div>
      )}

      <nav className="flex flex-1 flex-col gap-0.5 px-3" aria-label={t("Main")}>
        {NAV.map(([id, label, icon]) => (
          <NavItem
            key={id}
            icon={icon}
            label={label}
            active={page === id}
            badge={id === "transactions" ? toReview : undefined}
            onClick={() => onNavigate(id)}
          />
        ))}
      </nav>

      <div className="flex flex-col gap-0.5 px-3 pb-3">
        {lastSync !== null && (
          <button
            type="button"
            onClick={onSync}
            disabled={syncing}
            className="text-sidebar-foreground hover:bg-sidebar-accent/60 focus-visible:ring-sidebar-ring flex h-9 items-center gap-3 rounded-lg px-3 text-left text-xs outline-none focus-visible:ring-2 disabled:opacity-70"
            title={t("Sync now")}
          >
            <RefreshCw className={cn("size-4", syncing && "animate-spin")} aria-hidden />
            <span>{syncing ? t("Syncing…") : t("Synced {when}", { when: timeAgo(lastSync) })}</span>
          </button>
        )}
        <NavItem
          icon={hidden ? EyeOff : Eye}
          label={hidden ? t("Show amounts") : t("Hide amounts")}
          active={false}
          onClick={onHidden}
        />
        <NavItem
          icon={Settings}
          label={t("Settings")}
          active={page === "settings"}
          onClick={() => onNavigate("settings")}
        />
      </div>
    </aside>
  );
}

const TABS: Page[] = ["overview", "transactions", "investments", "accounts", "settings"];

/** The phone's navigation: five tabs at the bottom (budget and subscriptions open from Home). */
export function TabBar({ page, onNavigate, toReview }: { page: Page; onNavigate: (p: Page) => void; toReview: number }) {
  const items: [Page, string, LucideIcon][] = [...NAV, ["settings", t("Settings"), Settings]];
  return (
    <nav
      aria-label={t("Main")}
      // Out of the way while typing: above the keyboard it would cover the field being filled.
      className="bg-sidebar/95 border-sidebar-border fixed inset-x-0 bottom-0 z-20 flex border-t pb-[env(safe-area-inset-bottom)] backdrop-blur md:hidden [body:has(input:focus)_&]:hidden [body:has(textarea:focus)_&]:hidden"
    >
      {items
        .filter(([id]) => TABS.includes(id))
        .map(([id, label, Icon]) => (
          <button
            key={id}
            type="button"
            onClick={() => onNavigate(id)}
            aria-current={page === id ? "page" : undefined}
            className={cn(
              "flex min-h-12 flex-1 flex-col items-center justify-center gap-1 pt-2 pb-1 text-[11px] outline-none",
              page === id ? "text-sidebar-primary font-medium" : "text-muted-foreground",
            )}
          >
            <span className="relative">
              <Icon className="size-5" aria-hidden />
              {id === "transactions" && toReview > 0 && (
                <span className="bg-sidebar-primary text-sidebar-primary-foreground absolute -top-1.5 -right-3 rounded-full px-1 text-[10px] tabular-nums">
                  {toReview}
                </span>
              )}
            </span>
            {label}
          </button>
        ))}
    </nav>
  );
}

/** Title, one line of context and the page's own actions. */
export function PageHeader({ title, description, actions }: { title: string; description?: ReactNode; actions?: ReactNode }) {
  return (
    <header className="flex flex-wrap items-end justify-between gap-4">
      <div className="space-y-1">
        <h1 className="text-2xl font-semibold tracking-tight">{title}</h1>
        {description && <p className="text-muted-foreground text-sm">{description}</p>}
      </div>
      {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
    </header>
  );
}
