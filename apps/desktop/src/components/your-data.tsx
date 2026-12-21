import { Download, FolderOpen } from "lucide-react";
import { useEffect, useState } from "react";

import { AiAccess } from "@/components/ai-access";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { api, type BackupInfo } from "@/lib/api";
import { formatDate } from "@/lib/format";
import { t } from "@/lib/i18n";
import { isServer } from "@/server/account";

/** Daily backups and exports: the data is the person's, in files they can open anywhere. */
export function YourData() {
  const [info, setInfo] = useState<BackupInfo | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  useEffect(() => {
    api.backupInfo().then(setInfo).catch(() => setInfo(null));
  }, []);
  const exportAs = (format: "csv" | "json") =>
    api
      .exportData(format)
      .then((path) => setMessage(t("Saved to {path}", { path })))
      .catch((e) => setMessage(String(e)));

  return (
    <section className="space-y-3">
      <h2 className="text-muted-foreground text-sm font-medium">{t("Your data")}</h2>
      <Card>
        <CardContent className="flex flex-wrap items-center justify-between gap-4">
          <div className="text-sm">
            <p className="font-medium">
              {info?.last
                ? t("Backed up automatically · last copy {date}", { date: formatDate(info.last) })
                : t("No backup yet")}
            </p>
            <p className="text-muted-foreground">
              {isServer
                ? info?.kept === 1
                  ? t("One copy of everything per day, kept on this server, encrypted.")
                  : t("One copy of everything per day, the last {n} kept on this server, encrypted.", { n: info?.kept ?? 0 })
                : t("One copy of everything per day, the last {n} kept on this computer. Nothing leaves it.", {
                    n: info?.kept ?? 0,
                  })}
            </p>
            {message && <p className="text-muted-foreground mt-1 break-all">{message}</p>}
          </div>
          {/* Folders, files and the assistant's connection are on the computer the app runs on. */}
          {!isServer && (
          <div className="flex gap-2">
            <Button variant="outline" size="sm" onClick={() => api.openBackups().catch((e) => setMessage(String(e)))}>
              <FolderOpen /> {t("Show backups")}
            </Button>
            <Button variant="outline" size="sm" onClick={() => exportAs("csv")}>
              <Download /> {t("Export CSV")}
            </Button>
            <Button variant="outline" size="sm" onClick={() => exportAs("json")}>
              <Download /> {t("Export JSON")}
            </Button>
          </div>
          )}
        </CardContent>
      </Card>
      {!isServer && <AiAccess />}
    </section>
  );
}
