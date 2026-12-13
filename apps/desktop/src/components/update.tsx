import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { Download } from "lucide-react";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { t } from "@/lib/i18n";
import { isPhone } from "@/lib/platform";

/** Offers a newer release once per launch. Tauri checks the download's signature before installing. */
export function UpdateBanner() {
  const [update, setUpdate] = useState<Update | null>(null);
  const [progress, setProgress] = useState<number | null>(null);
  const [failed, setFailed] = useState<string | null>(null);

  useEffect(() => {
    if (isPhone || import.meta.env.DEV) return;
    // Offline, or no release published yet: nothing to offer, and nothing worth an error.
    check()
      .then(setUpdate)
      .catch((e) => console.warn("update check failed", e));
  }, []);

  if (!update) return null;

  const install = async () => {
    setFailed(null);
    setProgress(0);
    let total = 0;
    let done = 0;
    try {
      await update.downloadAndInstall((e) => {
        if (e.event === "Started") total = e.data.contentLength ?? 0;
        if (e.event === "Progress") {
          done += e.data.chunkLength;
          if (total) setProgress(done / total);
        }
      });
      await relaunch();
    } catch (e) {
      console.error("update failed", e);
      setFailed(String(e));
      setProgress(null);
    }
  };

  return (
    <Card className="py-4" role="status">
      <CardContent className="flex flex-wrap items-center gap-3 text-sm">
        <Download className="text-primary size-4" aria-hidden />
        <p className="min-w-0 flex-1">
          {t("Jabuti {version} is available.", { version: update.version })}
          {failed && (
            <span className="text-red-600 dark:text-red-400" title={failed}>
              {" "}
              {t("The update failed ({reason}). Try again.", { reason: failed })}
            </span>
          )}
        </p>
        <Button size="sm" variant="ghost" onClick={() => setUpdate(null)} disabled={progress !== null}>
          {t("Later")}
        </Button>
        <Button size="sm" onClick={install} disabled={progress !== null}>
          {progress === null
            ? t("Update and restart")
            : t("Downloading… {percent}%", { percent: Math.round(progress * 100) })}
        </Button>
      </CardContent>
    </Card>
  );
}
