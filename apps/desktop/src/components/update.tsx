import { getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { Download, PartyPopper, Star } from "lucide-react";
import { useEffect, useState, useSyncExternalStore } from "react";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { timeAgo } from "@/lib/format";
import { t } from "@/lib/i18n";
import { isPhone, isWeb } from "@/lib/platform";

const REPO = "https://github.com/lgili/jabuti";
const RELEASES = `${REPO}/releases`;
const SEEN_KEY = "jabuti:version-seen";
/** Phones install from the store or the Releases page; the in-app updater is desktop only. */
export const canSelfUpdate = !isPhone && !isWeb;

export const releaseUrl = (version: string) => `${RELEASES}/tag/v${version}`;

type Status = "idle" | "checking" | "current" | "available" | "downloading" | "installing" | "error";
interface UpdateState {
  status: Status;
  update: Update | null;
  /** 0..1 while downloading, when the size is known. */
  progress: number | null;
  error: string | null;
  checkedAt: number | null;
}

// One state for the whole app, so the banner and Settings never check or download twice.
let state: UpdateState = {
  status: "idle",
  update: null,
  progress: null,
  error: null,
  checkedAt: null,
};
const listeners = new Set<() => void>();
const set = (patch: Partial<UpdateState>) => {
  state = { ...state, ...patch };
  listeners.forEach((l) => l());
};
const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => listeners.delete(l);
};

export const useUpdate = () => useSyncExternalStore(subscribe, () => state);

export async function checkForUpdate() {
  if (!canSelfUpdate || ["checking", "downloading", "installing"].includes(state.status)) return;
  set({ status: "checking", error: null });
  try {
    const update = await check();
    set({
      update,
      status: update ? "available" : "current",
      checkedAt: Date.now(),
    });
  } catch (e) {
    set({ status: "error", error: String(e) });
  }
}

export async function installUpdate() {
  const { update } = state;
  if (!update) return;
  set({ status: "downloading", progress: 0, error: null });
  let total = 0;
  let done = 0;
  try {
    // Tauri checks the download's signature before installing.
    await update.downloadAndInstall((e) => {
      if (e.event === "Started") total = e.data.contentLength ?? 0;
      if (e.event === "Progress") {
        done += e.data.chunkLength;
        if (total) set({ progress: done / total });
      }
      if (e.event === "Finished") set({ status: "installing" });
    });
    await relaunch();
  } catch (e) {
    console.error("update failed", e);
    set({ status: "available", progress: null, error: String(e) });
  }
}

/** The running version, or null until Tauri answers. */
export function useVersion() {
  const [version, setVersion] = useState<string | null>(null);
  useEffect(() => {
    getVersion()
      .then(setVersion)
      .catch(() => {});
  }, []);
  return version;
}

/** What the update state means, in words. */
export function updateText(s: UpdateState): string {
  switch (s.status) {
    case "checking":
      return t("Checking for updates…");
    case "current":
      return t("Up to date (checked {when}).", {
        when: timeAgo(s.checkedAt ?? Date.now()),
      });
    case "available":
      return t("Jabuti {version} is available.", {
        version: s.update?.version ?? "",
      });
    case "downloading":
      return t("Downloading… {percent}%", {
        percent: Math.round((s.progress ?? 0) * 100),
      });
    case "installing":
      return t("Installing… Jabuti restarts by itself.");
    case "error":
      return t("Couldn't check for updates. Are you online?");
    default:
      return "";
  }
}

/** The button that moves the update along: check, update, or wait. */
export function UpdateButton() {
  const s = useUpdate();
  const busy = ["checking", "downloading", "installing"].includes(s.status);
  if (s.status === "available")
    return (
      <Button size="sm" onClick={installUpdate}>
        <Download /> {t("Update and restart")}
      </Button>
    );
  return (
    <Button size="sm" variant="outline" onClick={checkForUpdate} disabled={busy}>
      {busy ? updateText(s) : t("Check for updates")}
    </Button>
  );
}

let checkedOnLaunch = false;

/** Offers a newer release once per launch, and says so once after Jabuti was updated. */
export function UpdateBanner() {
  const s = useUpdate();
  const version = useVersion();
  const [hidden, setHidden] = useState(false);
  const [updatedTo, setUpdatedTo] = useState<string | null>(null);

  useEffect(() => {
    if (checkedOnLaunch || import.meta.env.DEV) return;
    checkedOnLaunch = true;
    // Offline, or no release published yet: nothing to offer, and nothing worth an error.
    void checkForUpdate();
  }, []);

  useEffect(() => {
    if (!version) return;
    const seen = localStorage.getItem(SEEN_KEY);
    localStorage.setItem(SEEN_KEY, version);
    // The first launch ever has nothing to compare with: no banner.
    if (seen && seen !== version) setUpdatedTo(version);
  }, [version]);

  if (updatedTo)
    return (
      <Card className="py-4" role="status">
        <CardContent className="flex flex-wrap items-center gap-3 text-sm">
          <PartyPopper className="text-primary size-4" aria-hidden />
          <p className="min-w-0 flex-1">{t("Jabuti was updated to {version}.", { version: updatedTo })}</p>
          <Button size="sm" variant="ghost" onClick={() => setUpdatedTo(null)}>
            {t("Close")}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => openUrl(REPO)}>
            <Star /> {t("Star on GitHub")}
          </Button>
          <Button size="sm" variant="outline" onClick={() => openUrl(releaseUrl(updatedTo))}>
            {t("What's new")}
          </Button>
        </CardContent>
      </Card>
    );

  const shown = ["available", "downloading", "installing"].includes(s.status);
  if (!shown || hidden) return null;
  return (
    <Card className="py-4" role="status">
      <CardContent className="flex flex-wrap items-center gap-3 text-sm">
        <Download className="text-primary size-4" aria-hidden />
        <p className="min-w-0 flex-1">
          {t("Jabuti {version} is available.", {
            version: s.update?.version ?? "",
          })}
          {s.error && (
            <span className="text-red-600 dark:text-red-400" title={s.error}>
              {" "}
              {t("The update failed ({reason}). Try again.", {
                reason: s.error,
              })}
            </span>
          )}
        </p>
        {s.update && (
          <Button size="sm" variant="ghost" onClick={() => openUrl(releaseUrl(s.update!.version))}>
            {t("What's new")}
          </Button>
        )}
        {s.status === "available" && (
          <Button size="sm" variant="ghost" onClick={() => setHidden(true)}>
            {t("Later")}
          </Button>
        )}
        <UpdateButton />
      </CardContent>
    </Card>
  );
}

/** Settings: the running version and its update state. */
export function About() {
  const s = useUpdate();
  const version = useVersion();
  const description = canSelfUpdate
    ? updateText(s) || t("Updates are checked when Jabuti opens.")
    : isWeb
      ? t("On your server, update by pulling the new image.")
      : t("On the phone, install new versions from the Releases page.");
  return (
    <section className="space-y-3">
      <h2 className="text-muted-foreground text-sm font-medium">{t("About")}</h2>
      <Card className="py-0">
        <div className="flex flex-wrap items-center justify-between gap-4 px-6 py-5">
          <div className="space-y-0.5">
            <p className="font-medium">{t("Jabuti Finances")}
              {version && ` ${version}`}</p>
            <p className="text-muted-foreground text-sm" role="status">
              {description}
            </p>
          </div>
          <div className="flex flex-wrap gap-2">
            <Button size="sm" variant="ghost" onClick={() => openUrl(REPO)}>
              <Star /> {t("Star on GitHub")}
            </Button>
            {version && (
              <Button size="sm" variant="ghost" onClick={() => openUrl(releaseUrl(version))}>
                {t("What's new")}
              </Button>
            )}
            {isWeb && (
              <Button
                size="sm"
                variant="outline"
                onClick={() => fetch("/logout", { method: "POST" }).finally(() => location.replace("/login"))}
              >
                {t("Sign out")}
              </Button>
            )}
            {canSelfUpdate ? (
              <UpdateButton />
            ) : (
              <Button size="sm" variant="outline" onClick={() => openUrl(RELEASES)}>
                {t("All versions")}
              </Button>
            )}
          </div>
        </div>
      </Card>
    </section>
  );
}
