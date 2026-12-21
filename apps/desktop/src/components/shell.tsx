import {
  ArrowLeftRight,
  CalendarDays,
  ChartPie,
  Eye,
  EyeOff,
  LayoutDashboard,
  Landmark,
  LogOut,
  type LucideIcon,
  RefreshCw,
  Repeat,
  ScanSearch,
  Settings,
  Sparkles,
  Target,
  TrendingUp,
} from "lucide-react";
import type { ReactNode } from "react";

import { useVersion } from "@/components/update";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { timeAgo } from "@/lib/format";
import { t } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { isServer, signOut } from "@/server/account";

/** The app icon's turtle (seen from above), in the current text color. */
export function JabutiMark({ className }: { className?: string }) {
  return (
    <svg viewBox="212 206 600 600" className={className} aria-hidden>
      <mask id="jml" maskUnits="userSpaceOnUse" x="0" y="0" width="1024" height="1024">
        <rect width="1024" height="1024" fill="#fff" />
        <polygon
          points="735,522 624,716 400,716 289,522 400,328 624,328"
          stroke="#000"
          strokeWidth="40"
          strokeLinejoin="round"
        />
      </mask>
      <mask id="jms" maskUnits="userSpaceOnUse" x="0" y="0" width="1024" height="1024">
        <rect width="1024" height="1024" fill="#fff" />
        <g stroke="#000" strokeWidth="20" strokeLinecap="round">
          <line x1="590" y1="522" x2="701" y2="522" />
          <line x1="551" y1="590" x2="606" y2="686" />
          <line x1="473" y1="590" x2="418" y2="686" />
          <line x1="434" y1="522" x2="323" y2="522" />
          <line x1="473" y1="454" x2="417" y2="358" />
          <line x1="551" y1="454" x2="606" y2="358" />
        </g>
        <polygon
          points="590,522 551,590 473,590 434,522 473,454 551,454"
          stroke="#000"
          strokeWidth="20"
          strokeLinejoin="round"
        />
      </mask>
      <g fill="currentColor" stroke="currentColor">
        <g mask="url(#jml)" stroke="none">
          <ellipse cx="719" cy="642" rx="50" ry="38" transform="rotate(30 719 642)" />
          <ellipse cx="305" cy="642" rx="50" ry="38" transform="rotate(150 305 642)" />
          <ellipse cx="305" cy="402" rx="50" ry="38" transform="rotate(210 305 402)" />
          <ellipse cx="719" cy="402" rx="50" ry="38" transform="rotate(330 719 402)" />
          <circle cx="512" cy="274" r="56" />
        </g>
        <g mask="url(#jml)">
          <path d="M482 720 L512 786 L542 720 Z" strokeWidth="16" strokeLinejoin="round" />
        </g>
        <polygon
          points="717,522 614,700 410,700 307,522 409,344 614,344"
          strokeWidth="40"
          strokeLinejoin="round"
          mask="url(#jms)"
        />
      </g>
    </svg>
  );
}

export type Page = "overview" | "transactions" | "budget" | "goals" | "calendar" | "subscriptions" | "investments" | "accounts" | "screener" | "assistant" | "settings";

export const NAV: [Page, string, LucideIcon][] = [
  ["overview", t("Home"), LayoutDashboard],
  ["transactions", t("Transactions"), ArrowLeftRight],
  ["budget", t("Budget"), ChartPie],
  ["goals", t("Goals"), Target],
  ["calendar", t("Calendar"), CalendarDays],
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
          <JabutiMark className="size-6" />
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
        {isServer && <NavItem icon={LogOut} label={t("Sign out")} active={false} onClick={signOut} />}
      </div>
    </aside>
  );
}

const TABS: Page[] = ["overview", "transactions", "investments", "accounts", "settings"];

/** The phone's navigation: five tabs at the bottom (budget, goals, calendar and subscriptions open from Home). */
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
export function PageHeader({
  title,
  description,
  actions,
}: {
  title: string;
  description?: ReactNode;
  actions?: ReactNode;
}) {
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
