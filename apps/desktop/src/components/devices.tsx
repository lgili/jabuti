import { listen } from "@tauri-apps/api/event";
import { Copy, Globe, QrCode, Server, Smartphone } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { api, type SyncInvite, type SyncPeer, type SyncRelay } from "@/lib/api";
import { timeAgo } from "@/lib/format";
import { t } from "@/lib/i18n";
import { isIOS, isPhone, isWeb } from "@/lib/platform";

function DeviceRow({ peer, onRemoved }: { peer: SyncPeer; onRemoved: () => void }) {
  const [confirm, setConfirm] = useState(false);
  return (
    <li className="flex flex-wrap items-center justify-between gap-3 py-3 first:pt-0 last:pb-0">
      <div className="flex items-center gap-3 text-sm">
        <Smartphone className="text-muted-foreground size-4" aria-hidden />
        <div>
          <p className="font-medium">{peer.name}</p>
          <p className="text-muted-foreground">
            {peer.last_sync ? t("Synced {when}", { when: timeAgo(peer.last_sync) }) : t("Not synced yet")}
          </p>
        </div>
      </div>
      <Button
        size="sm"
        variant={confirm ? "destructive" : "ghost"}
        onClick={() => (confirm ? api.unpairDevice(peer.device_id).then(onRemoved) : setConfirm(true))}
        onBlur={() => setConfirm(false)}
      >
        {confirm ? t("Confirm: stop syncing") : isPhone ? t("Forget this computer") : t("Unpair")}
      </Button>
    </li>
  );
}

/** The Mac's side: show a QR code to a phone, list the phones that sync. */
function MacDevices({ devices, reload }: { devices: SyncPeer[]; reload: () => void }) {
  const [invite, setInvite] = useState<SyncInvite | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    const off = listen("sync-paired", () => {
      setInvite(null);
      reload();
    });
    return () => {
      off.then((f) => f());
    };
  }, [reload]);
  // A browser gets no event from the server: while the code is up, look for the new phone.
  useEffect(() => {
    if (!isWeb || !invite) return;
    const timer = setInterval(reload, 3000);
    return () => clearInterval(timer);
  }, [invite, reload]);
  useEffect(() => {
    if (isWeb) setInvite(null);
  }, [devices.length]);

  return (
    <CardContent className="space-y-4">
      {devices.length > 0 && (
        <ul className="divide-y">
          {devices.map((d) => (
            <DeviceRow key={d.device_id} peer={d} onRemoved={reload} />
          ))}
        </ul>
      )}
      {invite ? (
        <div className="flex flex-wrap items-center gap-6">
          {/* Our own SVG, made by the Rust side from the code. */}
          <div className="rounded-lg bg-white p-2" dangerouslySetInnerHTML={{ __html: invite.svg }} />
          <div className="max-w-sm space-y-3 text-sm">
            <p className="font-medium">{t("On the phone, open Jabuti → Settings → Your computer, then scan this code or paste it.")}</p>
            {isWeb && <p>{t("On a computer, copy the code and paste it in Jabuti → Settings → Phone → Pair with a server.")}</p>}
            <p className="text-muted-foreground">
              {isWeb
                ? t("The phone must be able to reach this server. The code is a key: show it only to your own phone.")
                : t("Both need the same Wi-Fi. The code is a key: show it only to your own phone.")}
            </p>
            <div className="flex flex-wrap gap-2">
              <Button
                size="sm"
                variant="outline"
                onClick={() => navigator.clipboard.writeText(invite.code).then(() => setCopied(true))}
              >
                <Copy /> {copied ? t("Copied") : t("Copy code")}
              </Button>
              <Button size="sm" variant="ghost" onClick={() => setInvite(null)}>
                {t("Cancel")}
              </Button>
            </div>
          </div>
        </div>
      ) : (
        <div className="flex flex-wrap items-center justify-between gap-4">
          <p className="text-muted-foreground max-w-md text-sm">
            {t("Jabuti on your phone (iPhone or Android) syncs straight with this computer over your Wi-Fi: no account, no server in between. Data and Pluggy keys go both ways, so it doesn't matter which one you set up first.")}
          </p>
          <Button
            size="sm"
            onClick={() => {
              setCopied(false);
              setError(null);
              api.syncInvite().then(setInvite).catch((e) => setError(String(e)));
            }}
          >
            <Smartphone /> {devices.length ? t("Pair another phone") : t("Pair phone")}
          </Button>
        </div>
      )}
      {error && <p className="text-sm text-red-600 dark:text-red-400">{error}</p>}
      {devices.length > 0 && <RelaySetting />}
      {!isWeb && <ServerSetting devices={devices} reload={reload} />}
    </CardContent>
  );
}

/** Optional: this computer syncing with a self-hosted Jabuti server, as a phone does. */
function ServerSetting({ devices, reload }: { devices: SyncPeer[]; reload: () => void }) {
  const [server, setServer] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  useEffect(() => {
    api
      .syncServer()
      .then(setServer)
      .catch(() => setServer(null));
  }, [devices]);
  const run = (p: Promise<unknown>) => {
    setBusy(true);
    setMessage(null);
    p.then(() => {
      setOpen(false);
      setCode("");
      reload();
    })
      .catch((e) => setMessage(String(e)))
      .finally(() => setBusy(false));
  };

  return (
    <div className="space-y-3 border-t pt-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="flex items-center gap-2 text-sm font-medium">
          <Server className="text-muted-foreground size-4" aria-hidden />
          {server ? t("Syncs with your server {name}", { name: server }) : t("Your own server (optional)")}
        </p>
        {server ? (
          <Button size="sm" variant="outline" disabled={busy} onClick={() => run(api.syncWithMac())}>
            {busy ? t("Syncing…") : t("Sync now")}
          </Button>
        ) : (
          !open && (
            <Button size="sm" variant="outline" onClick={() => setOpen(true)}>
              {t("Pair with a server")}
            </Button>
          )
        )}
      </div>
      {!server && open && (
        <>
          <p className="text-muted-foreground max-w-xl text-sm">
            {t("On the server, open Settings → Phone → Pair phone, copy the code and paste it here.")}
          </p>
          <textarea
            value={code}
            onChange={(e) => setCode(e.target.value)}
            placeholder={t("Pairing code")}
            aria-label={t("Pairing code")}
            rows={3}
            className="border-input bg-background w-full rounded-md border p-2 font-mono text-xs"
          />
          <div className="flex flex-wrap gap-2">
            <Button size="sm" disabled={busy || !code.trim()} onClick={() => run(api.pairWithMac(code))}>
              {busy ? t("Pairing…") : t("Pair with the server")}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setOpen(false)}>
              {t("Cancel")}
            </Button>
          </div>
        </>
      )}
      {message && <p className="text-sm text-red-600 dark:text-red-400">{message}</p>}
    </div>
  );
}

/** Optional: a relay the person runs, so a phone away from home reaches this computer. */
function RelaySetting() {
  const [relay, setRelay] = useState<SyncRelay | null>(null);
  const [addr, setAddr] = useState("");
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(() => {
    api
      .syncRelay()
      .then((r) => {
        setRelay(r);
        setAddr((a) => a || r.addr || "");
      })
      .catch(() => {});
  }, []);
  useEffect(() => {
    load();
    // The first ping from the relay comes within half a minute.
    const timer = setInterval(load, 10_000);
    return () => clearInterval(timer);
  }, [load]);
  const save = (value: string) => {
    setError(null);
    api
      .setSyncRelay(value)
      .then(() => {
        setAddr(value.trim());
        load();
      })
      .catch((e) => setError(String(e)));
  };
  const status = !relay?.addr
    ? null
    : relay.connected
      ? t("Connected: your phone can sync away from home while Jabuti is open here.")
      : relay.error
        ? t("Can't reach the relay: {error}", { error: relay.error })
        : t("Connecting to the relay…");

  return (
    <div className="space-y-2 border-t pt-4">
      <p className="flex items-center gap-2 text-sm font-medium">
        <Globe className="text-muted-foreground size-4" aria-hidden /> {t("Sync away from home (optional)")}
      </p>
      <p className="text-muted-foreground max-w-xl text-sm">
        {t("The address of a Jabuti relay you run on your own server. It only passes along the encrypted sync, which it can't read. Your phone learns it at its next sync at home.")}
      </p>
      <form
        className="flex flex-wrap gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          save(addr);
        }}
      >
        <Input
          value={addr}
          onChange={(e) => setAddr(e.target.value)}
          placeholder="relay.example.com:47376"
          aria-label={t("Relay address")}
          className="h-8 min-w-0 sm:w-72"
        />
        <Button size="sm" type="submit" disabled={addr.trim() === (relay?.addr ?? "")}>
          {t("Save")}
        </Button>
        {relay?.addr && (
          <Button size="sm" variant="ghost" type="button" onClick={() => save("")}>
            {t("Remove")}
          </Button>
        )}
      </form>
      {status && (
        <p className={relay?.error ? "text-sm text-red-600 dark:text-red-400" : "text-muted-foreground text-sm"}>
          {status}
        </p>
      )}
      {error && <p className="text-sm text-red-600 dark:text-red-400">{error}</p>}
    </div>
  );
}

/** The camera fills the screen behind a frame; the page underneath is hidden meanwhile. */
function Scanner({ onCode, onClose }: { onCode: (code: string) => void; onClose: (error?: string) => void }) {
  // One scan per opening, whatever the parent re-renders.
  const done = useRef({ onCode, onClose });
  done.current = { onCode, onClose };
  useEffect(() => {
    let live = true;
    const html = document.documentElement;
    (async () => {
      const scanner = await import("@tauri-apps/plugin-barcode-scanner");
      let allowed = await scanner.checkPermissions();
      if (allowed !== "granted") allowed = await scanner.requestPermissions();
      if (allowed !== "granted") return done.current.onClose(t("Jabuti can't use the camera: allow it in the phone's settings, or paste the code."));
      html.classList.add("scanning");
      const result = await scanner.scan({ windowed: true, formats: [scanner.Format.QRCode] });
      if (live) done.current.onCode(result.content);
    })()
      .catch((e) => live && done.current.onClose(String(e) === "cancelled" ? undefined : String(e)))
      .finally(() => html.classList.remove("scanning"));
    return () => {
      live = false;
      html.classList.remove("scanning");
      import("@tauri-apps/plugin-barcode-scanner").then((s) => s.cancel()).catch(() => {});
    };
  }, []);

  return createPortal(
    <div className="fixed inset-0 z-50 flex flex-col items-center justify-center gap-8 bg-black/40 p-8 text-white">
      <p className="text-center text-sm font-medium">{t("Point at the code on the computer's screen")}</p>
      <div className="aspect-square w-64 rounded-3xl border-4 border-white/90" aria-hidden />
      <Button variant="secondary" onClick={() => onClose()}>
        {t("Cancel")}
      </Button>
    </div>,
    document.body,
  );
}

/** The phone's side: scan (or paste) the Mac's code once, then sync. */
function PhoneDevices({ devices, reload }: { devices: SyncPeer[]; reload: () => void }) {
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [scanning, setScanning] = useState(false);
  const run = (p: Promise<unknown>) => {
    setBusy(true);
    setMessage(null);
    p.then(reload)
      .catch((e) => setMessage(String(e)))
      .finally(() => setBusy(false));
  };

  if (devices.length === 0)
    return (
      <CardContent className="space-y-3">
        {scanning && (
          <Scanner
            onCode={(code) => {
              setScanning(false);
              run(api.pairWithMac(code));
            }}
            onClose={(error) => {
              setScanning(false);
              if (error) setMessage(error);
            }}
          />
        )}
        <p className="text-muted-foreground text-sm">
          {t("On the computer, open Jabuti → Settings → Pair phone, then scan the code it shows. Your data and Pluggy keys go to the computer too, so there's nothing to type again.")}
        </p>
        <Button size="sm" disabled={busy} onClick={() => setScanning(true)}>
          <QrCode /> {busy ? t("Pairing…") : t("Scan the computer's code")}
        </Button>
        <p className="text-muted-foreground pt-2 text-xs">
          {isIOS
            ? t("Or paste it: copied on a Mac, it reaches this iPhone's clipboard when both use the same Apple ID.")
            : t("Or paste it here.")}
        </p>
        <textarea
          value={code}
          onChange={(e) => setCode(e.target.value)}
          placeholder={t("Pairing code")}
          aria-label={t("Pairing code")}
          rows={3}
          className="border-input bg-background w-full rounded-md border p-2 font-mono text-xs"
        />
        <Button size="sm" disabled={busy || !code.trim()} onClick={() => run(api.pairWithMac(code))}>
          {busy ? t("Pairing…") : t("Pair with the computer")}
        </Button>
        {message && <p className="text-sm text-red-600 dark:text-red-400">{message}</p>}
      </CardContent>
    );
  return (
    <CardContent className="space-y-3">
      <ul className="divide-y">
        {devices.map((d) => (
          <DeviceRow key={d.device_id} peer={d} onRemoved={reload} />
        ))}
      </ul>
      <Button size="sm" disabled={busy} onClick={() => run(api.syncWithMac())}>
        {busy ? t("Syncing…") : t("Sync now")}
      </Button>
      {message && <p className="text-sm text-red-600 dark:text-red-400">{message}</p>}
    </CardContent>
  );
}

export function Devices() {
  const [devices, setDevices] = useState<SyncPeer[]>([]);
  const reload = useCallback(() => {
    api.syncDevices().then(setDevices).catch(() => setDevices([]));
  }, []);
  useEffect(reload, [reload]);
  useEffect(() => {
    const off = listen("synced", reload);
    return () => {
      off.then((f) => f());
    };
  }, [reload]);

  return (
    <section className="space-y-3">
      <h2 className="text-muted-foreground text-sm font-medium">{isPhone ? t("Your computer") : t("Phone")}</h2>
      <Card>{isPhone ? <PhoneDevices devices={devices} reload={reload} /> : <MacDevices devices={devices} reload={reload} />}</Card>
    </section>
  );
}
