import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";

import { AssistantPage } from "@/components/assistant";
import { ScreenerPage } from "@/components/screener";
import { type Page, Sidebar, TabBar } from "@/components/shell";
import { Card, CardContent } from "@/components/ui/card";
import { alertsOn, notifyNew } from "@/lib/alerts";
import { notifyScreener } from "@/components/screener";
import { api, type Dashboard, type TransactionFilter } from "@/lib/api";
import { privacy } from "@/lib/format";
import { UpdateBanner } from "@/components/update";
import { t } from "@/lib/i18n";
import { isPhone, isWeb } from "@/lib/platform";
import { Overview } from "@/pages/overview";
import {
  AccountsPage,
  BudgetPage,
  GoalsPage,
  CalendarPage,
  InvestmentsPage,
  MonthPage,
  SettingsPage,
  SubscriptionsPage,
  TransactionsPage,
} from "@/pages/pages";

const PAGE_KEY = "jabuti.page";
const PAGES: Page[] = ["overview", "month", "transactions", "budget", "goals", "calendar", "subscriptions", "investments", "accounts", "screener", "assistant", "settings"];

export default function App() {
  const [data, setData] = useState<Dashboard | null>(null);
  const [toReview, setToReview] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [owner, setOwner] = useState<string | null>(null);
  const [page, setPage] = useState<Page>(() => {
    const saved = localStorage.getItem(PAGE_KEY) as Page | null;
    return saved && PAGES.includes(saved) ? saved : "overview";
  });
  // What Transactions opens filtered by, when reached from a category on the Month page.
  const [opened, setOpened] = useState<TransactionFilter>({});
  // Re-renders everything when toggled; formatMoney reads the flag.
  const [hidden, setHidden] = useState(privacy.get());
  const [syncing, setSyncing] = useState(false);
  const main = useRef<HTMLElement>(null);

  // Only the newest request may paint: switching people quickly must not show stale totals.
  const latest = useRef(0);
  const refresh = useCallback(() => {
    const n = ++latest.current;
    api
      .dashboard(owner)
      .then((d) => n === latest.current && setData(d))
      .catch((e) => setError(String(e)));
    api
      .searchTransactions({ owner: owner ?? undefined, review: true })
      .then((p) => n === latest.current && setToReview(p.to_review))
      .catch(() => {});
  }, [owner]);

  useEffect(refresh, [refresh]);
  // Held stocks and funds that got a red flag or fell in the screener since the download
  // before (the screener's data stays on the computer).
  useEffect(() => {
    if (!isPhone && alertsOn()) notifyScreener().catch(() => {});
  }, []);
  // New alerts become notifications, once each (see lib/alerts).
  useEffect(() => {
    if (data) notifyNew(data).catch(() => {});
  }, [data]);
  // Prices for B3 positions: at most every few hours, and quietly (offline is fine). The
  // phone gets them from the Mac.
  useEffect(() => {
    if (isPhone) return;
    api
      .refreshQuotes(false)
      .then((date) => date && refresh())
      .catch(() => {});
  }, [refresh]);
  // Another device synced with this one.
  useEffect(() => {
    const off = listen("synced", refresh);
    return () => {
      off.then((f) => f());
    };
  }, [refresh]);
  // The phone syncs with its Mac when it opens and whenever it comes back to the front;
  // away from home that fails quietly. Then banks set up on the phone itself, if the Mac
  // hasn't just brought them fresh.
  useEffect(() => {
    if (!isPhone) return;
    const run = () => {
      api
        .syncWithMac()
        .catch(() => {})
        .then(() => api.syncAll(true))
        .catch(() => {});
    };
    run();
    const onVisible = () => document.visibilityState === "visible" && run();
    document.addEventListener("visibilitychange", onVisible);
    return () => document.removeEventListener("visibilitychange", onVisible);
  }, []);

  // A computer paired with a self-hosted server syncs with it when it opens and when its
  // window comes back to the front, at most once a minute; unpaired, that is a no-op.
  useEffect(() => {
    if (isPhone || isWeb) return;
    let last = 0;
    const run = () => {
      if (Date.now() - last < 60_000) return;
      last = Date.now();
      api.syncWithMac().catch(() => {});
    };
    run();
    window.addEventListener("focus", run);
    return () => window.removeEventListener("focus", run);
  }, []);

  const navigate = (p: Page) => {
    setOpened({});
    setPage(p);
    localStorage.setItem(PAGE_KEY, p);
    main.current?.scrollTo({ top: 0 });
  };
  const open = (filter: TransactionFilter) => {
    navigate("transactions");
    setOpened(filter);
  };
  const sync = () => {
    setSyncing(true);
    api
      .syncAll()
      .then(() => api.refreshQuotes(false))
      .catch((e) => setError(String(e)))
      .finally(() => {
        setSyncing(false);
        refresh();
      });
  };
  const loadDemo = () =>
    api
      .loadDemoData()
      .then(refresh)
      .catch((e) => setError(String(e)));

  const synced = data?.connections.map((c) => c.last_synced_at).filter((v): v is number => v !== null) ?? [];
  const props = data && { data, owner, onChanged: refresh, onError: setError, onNavigate: navigate };

  return (
    <div className="flex h-screen overflow-hidden">
      <Sidebar
        page={page}
        onNavigate={navigate}
        toReview={toReview}
        people={data?.people ?? []}
        owner={owner}
        onOwner={setOwner}
        hidden={hidden}
        onHidden={() => {
          privacy.set(!hidden);
          setHidden(!hidden);
        }}
        lastSync={synced.length ? Math.max(...synced) : null}
        syncing={syncing}
        onSync={sync}
      />
      <main ref={main} className="min-w-0 flex-1 overflow-x-hidden overflow-y-auto overscroll-y-contain">
        {/* The top strip drags the window, like a native title bar; on the phone it clears the notch. */}
        <div
          data-tauri-drag-region
          className="bg-background/80 sticky top-0 z-10 h-[max(env(safe-area-inset-top),0.75rem)] backdrop-blur md:h-8"
        />
        <div className="mx-auto max-w-6xl space-y-6 px-4 pb-28 md:px-8 md:pb-12">
          {error && (
            <Card className="border-red-500/50 py-4" role="alert">
              <CardContent className="text-sm text-red-600 dark:text-red-400">{error}</CardContent>
            </Card>
          )}
          {import.meta.env.MODE === "demo" && (
            <Card className="border-primary/40 py-3" role="note">
              <CardContent className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
                <p className="min-w-0 flex-1">
                  {t("Web demo with made-up data: look around, nothing you do is saved.")}
                </p>
                <a
                  className="text-primary font-medium underline-offset-4 hover:underline"
                  href="https://github.com/lgili/jabuti/releases/latest"
                >
                  {t("Download Jabuti")}
                </a>
              </CardContent>
            </Card>
          )}
          <UpdateBanner />
          {props && page === "overview" && <Overview {...props} onDemo={loadDemo} onOpen={open} />}
          {props && page === "month" && (
            <MonthPage {...props} onOpen={open} />
          )}
          {props && page === "transactions" && <TransactionsPage {...props} initial={opened} />}
          {props && page === "budget" && <BudgetPage {...props} />}
          {props && page === "goals" && <GoalsPage {...props} />}
          {props && page === "calendar" && <CalendarPage {...props} />}
          {props && page === "subscriptions" && <SubscriptionsPage {...props} />}
          {props && page === "investments" && <InvestmentsPage {...props} />}
          {props && page === "accounts" && <AccountsPage {...props} />}
          {props && page === "screener" && <ScreenerPage holdings={props.data.holdings} />}
          {page === "assistant" && <AssistantPage onChanged={refresh} />}
          {props && page === "settings" && <SettingsPage {...props} />}
        </div>
      </main>
      <TabBar page={page} onNavigate={navigate} toReview={toReview} />
    </div>
  );
}
