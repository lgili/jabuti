import { Download, FolderOpen } from "lucide-react";
import { useEffect, useState } from "react";

import { AiAccess } from "@/components/ai-access";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { api, type BackupInfo } from "@/lib/api";
import { formatDate } from "@/lib/format";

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
      .then((path) => setMessage(`Saved to ${path}`))
      .catch((e) => setMessage(String(e)));

  return (
    <section className="space-y-3">
      <h2 className="text-muted-foreground text-sm font-medium">Your data</h2>
      <Card>
        <CardContent className="flex flex-wrap items-center justify-between gap-4">
          <div className="text-sm">
            <p className="font-medium">
              {info?.last ? `Backed up automatically · last copy ${formatDate(info.last)}` : "No backup yet"}
            </p>
            <p className="text-muted-foreground">
              One copy of everything per day, the last {info?.kept ?? 0} kept on this computer. Nothing leaves it.
            </p>
            {message && <p className="text-muted-foreground mt-1 break-all">{message}</p>}
          </div>
          <div className="flex gap-2">
            <Button variant="outline" size="sm" onClick={() => api.openBackups().catch((e) => setMessage(String(e)))}>
              <FolderOpen /> Show backups
            </Button>
            <Button variant="outline" size="sm" onClick={() => exportAs("csv")}>
              <Download /> Export CSV
            </Button>
            <Button variant="outline" size="sm" onClick={() => exportAs("json")}>
              <Download /> Export JSON
            </Button>
          </div>
        </CardContent>
      </Card>
      <AiAccess />
    </section>
  );
}
