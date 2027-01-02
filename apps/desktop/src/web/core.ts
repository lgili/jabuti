// The self-hosted web version's stand-in for Tauri's `invoke`: the same commands, asked of
// the server (crates/server) over HTTP. A session that ended goes back to the sign-in page.
type Args = Record<string, unknown> | undefined;

/** Commands that write a file on the server and answer with its path: the browser downloads it. */
const FILES = new Set(["export_data", "export_tax_sheet"]);

export async function invoke<T>(cmd: string, args?: Args): Promise<T> {
  const r = await fetch(`/api/invoke/${cmd}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(args ?? {}),
  });
  if (r.status === 401) {
    location.replace("/login");
    return new Promise<T>(() => {});
  }
  const text = await r.text();
  const value = text ? JSON.parse(text) : null;
  if (!r.ok) throw value;
  if (FILES.has(cmd) && typeof value === "string") {
    const name = value.split("/").pop() ?? value;
    location.assign(`/api/file/${encodeURIComponent(name)}`);
    return name as T;
  }
  return value as T;
}
