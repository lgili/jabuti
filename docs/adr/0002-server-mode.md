# ADR 0002 — Server mode: one process, accounts loaded on demand

Status: accepted · 2026-12-20 · phase 1 built (`apps/server`)

## Context

ADR 0001 planned "a self-hosted server mode (axum + Docker) later, reusing the same crates".
The goal here: run Jabuti in Docker for many people, up to **100,000 accounts**, each with
their own login and fully separate data, changing as little of the existing code as
possible so upstream releases keep merging cleanly. Those two goals pull apart as the
count grows; "Scale" below says where.

This is bank data. Security comes first: nobody reads another account, and nobody without
an account gets in.

What the code does today that matters:

- Every command takes Tauri's `State`/`AppHandle`; ~4.7k lines of logic live in the shell
  (`apps/desktop/src-tauri`), not in the crates.
- Secrets go to the OS keychain under fixed names (`pluggy:{owner}`, the AI key, sync keys)
  through a **process-global** `keyring` builder, and Pluggy credentials are cached in a
  process-global `CREDENTIALS` map keyed by person name. As they are, two accounts in one
  process would share them: a person called "Ana" in two households would get each other's
  bank keys. This is the one thing server mode must fix before anything else.
- The screener's `screener.json` (public CVM/B3 data, tens of MB) is downloaded per data
  dir and memoised in process-global `SCORED`/`ISSUERS`.
- The web demo already swaps `@tauri-apps/api/core` for a stand-in through a Vite alias
  (`src/demo`), so the UI can talk to something other than Tauri without changes.
- The author's tests already run commands on `tauri::test::mock_app()`.

Peer apps (Actual Budget, Firefly III, Ghostfolio) all had 2026 CVEs in two places:
home-grown authentication, and one user reaching another's data inside one process
(e.g. CVE-2026-27638: any user could read other budgets).

## Options

| | **A. One process, accounts on demand** | B. A container per account | C. Move logic to a crate |
|---|---|---|---|
| 100 accounts | **memory follows who is online; idle accounts cost a file on disk** | 100 processes always up, 100 compose entries | as A |
| Isolation | in code, made structural (below) and tested | by the OS | in code |
| Changes to existing files | **~120–180 lines** | ~60–100 lines | several hundred |
| Upstream merges | **easy** | easy | hard |

B isolates best but does not scale to the target; C is cleanest but forks the project.

## Decision: A

```
 browser ─HTTPS─▶ Caddy ─▶ jabuti-server (axum) ──127.0.0.1──▶ Ory Kratos (same container)
                              │                          (password + authenticator app)
                              ├─ session → account id (server side only)
                              └─ account id → its own Tauri app instance, loaded on
                                 first request, dropped after 15 min idle
                                   /data/accounts/<uuid>/jabuti.db, secrets, backups
                                   /data/shared/screener.json  (public market data)
```

**Server (`apps/server`, new):** an axum binary serving the built UI and
`POST /api/<command>`. Each account is one `mock_app()` with the same
`generate_handler![...]`, its own `Db`, its data dir set through the app's directory
override, and its own secret store. Commands run through `tauri::test::get_ipc_response`
inside `spawn_blocking`.

**Isolation, made structural:**

- The account comes only from the server-side session; no route takes an account id,
  path or file name from the request.
- An account's instance can only open its own folder; account ids are UUIDs, never names.
- Secrets leave the global keychain: `keychain(owner)`, `ai::key_entry()` and
  `sync::entry()` take the app and read that account's store (the existing
  `secrets::FileStore`, made for Android, encrypted with the account's key). The
  `CREDENTIALS` cache moves into per-app state. On desktop and phone nothing changes.
- Only public market data is shared between accounts (`screener.json`, `SCORED`,
  `ISSUERS`), and it is downloaded once for everyone.
- A test signs in as A and calls every command trying to reach B's data; CI runs it.

**Login is not ours to write, its screens are.** Passwords (Argon2id), authenticator-app
codes (TOTP), recovery codes, recovery and invitations are [Ory Kratos](https://www.ory.sh/kratos/)'s,
in its SQLite build, run by `jabuti-server` inside the same container (one thing to set
up) and listening on 127.0.0.1 only. Kratos has no screens of its own: the sign-in pages
are Jabuti's (`login.html` in the server build), so there's one journey in one look.
Registration is off; people come in by invitation (`jabuti-server invite <email>`). Our
part: Kratos' public API only through `/.ory/`, sign-in endpoints only, with the attempt
limits Kratos leaves to whoever runs it (per address, per email, per sign-in); no way in
without the second factor (aal2); server-side sessions (`__Host-` cookie, HttpOnly, Secure,
SameSite=Strict, idle and absolute timeouts) that end the Kratos session with them; an
`Origin` check on every POST; and an audit log of logins per account.

An external OpenID Connect provider (Pocket ID) was tried first: it worked, but meant a
second site with its own look, passkeys only, and a second service to run. Kratos' data
(`/data/kratos/kratos.db`: password hashes, authenticator keys) isn't encrypted by
SQLCipher like the accounts'; it relies on the disk's encryption.

**At rest:** each account's database is encrypted with SQLCipher (`jabuti-storage`'s
`sqlcipher` feature, on for the server only) under its own key, derived (HKDF) from a server
master key kept in a Docker secret, so bank sync still runs while the person is logged out
and a stolen disk or backup shows nothing. Daily backups come out encrypted with the same
key; `server.db` has its own. The server refuses to start if its SQLite can't encrypt, and
seals plain databases left from before on the account's next load.

**Outbound calls:** the server only calls addresses its operator chose. The assistant's
Ollama address is a setting in the apps, but on the server it must be one of
`JABUTI_OLLAMA_URLS`, or one person could make the server reach its private network
(SSRF). No redirects are followed. The one call of the server's own is to the desktop
app's release feed on GitHub, every 6 hours, for the newest version number shown in
Settings → About (`JABUTI_UPDATE_CHECK=off` skips it).

**Updates:** the server never replaces itself (that takes control of Docker, i.e. of the
host). Whoever runs it runs `apps/server/update.sh`: build the new version while the old one
runs, back up the data volume, restart. Proposed for releases: a workflow that publishes the
image to GitHub's registry, signed with Sigstore, so servers pull and verify instead of
building (`.github/workflows/server-image.yml`).

**Image:** distroless (no shell, no package manager): the server, Kratos, the UI, and the
shared libraries the server links, picked by `ldd`; about 55 MB to download.

**UI:** `vite build --mode server` aliases `@tauri-apps/api/core` to a `fetch` stand-in,
the way the demo does. No page changes.

**Shell changes:** commands that take `AppHandle` become generic over `R: Runtime`
(mechanical); phone pairing, the updater, "add to Claude Desktop" and "show in folder" are
off in server mode (phones open the site; updates come with the image; exports download
through the browser). The desktop and phone apps stay as they are.

**Deployment:** non-root, read-only container, `cap_drop: ALL`, `no-new-privileges`, one
`/data` volume; HTTPS through Caddy; outbound traffic only to Pluggy, B3, CVM, Banco
Central, Tesouro and Anthropic.

## Scale: from one node to 100,000 accounts

One SQLite file per account is a known pattern at this size (database-per-tenant): an
account at rest is a file, and only people using the app cost memory. What changes is
around it, in phases. Each phase starts only when measurements of the previous one say so.

1. **One node** (first release). Everything above. Measure: memory and start time per
   loaded account, requests per second, Pluggy sync time. Target before moving on: a load
   test with thousands of accounts and hundreds online.
2. **Several nodes.** Accounts are spread across nodes by id; a small router (or Caddy with
   a lookup) sends each session to the node that holds the account's folder. Each database
   is copied continuously to object storage (S3-compatible), encrypted, so a lost node is
   restored elsewhere. The master key moves to a KMS. Sessions live in a shared store.
   SQLite is never put on a network file system.
3. **Leave the Tauri test runtime.** At thousands of loaded accounts per node, a whole
   Tauri app per account and a blocking call per request are the likely limits. Then the
   command logic moves into a plain crate (option C), command by command, with the server
   calling it directly. This is where the code stops being a thin layer on upstream and
   becomes a fork, so it is postponed until measurements demand it.

Bank sync today runs when the app opens (`syncAll(true)` in `App.tsx`), so it already
spreads with usage; a background queue with per-node concurrency limits comes in phase 2.

Not code, but required before real users at this size:

- **Pluggy:** each person currently brings their own *Meu Pluggy* keys, made for personal
  use. A service for 100,000 people needs Pluggy's terms checked, and most likely a
  commercial agreement with one account for the service.
- **LGPD:** the operator becomes the controller of other people's financial data: privacy
  policy, a data protection officer (encarregado), breach notification to the ANPD, a way
  to export and delete an account.
- **Operations:** monitoring and alerts, an independent security review (pentest) before
  launch, an incident plan, restore drills.
- **The project's promise:** Jabuti's README says "no Jabuti server". A hosted service is a
  different product built on the same code; the MIT license allows it, but it should say
  so plainly and not use the author's name as if it were theirs.

## Consequences

- Isolation now depends on code, not the OS: the global secrets above must change first,
  and the cross-account test must stay in CI. Any new `static` in the shell is reviewed for
  per-account data.
- Relies on `tauri::test`, public behind the `test` feature but meant for tests: pin tauri
  to an exact version and build the server in CI so an upstream change shows up at once.
  `get_ipc_response` panics if a command panics; `spawn_blocking` turns that into a 500.
- The image still needs GTK 3 libraries (Tauri depends on them on Linux), not WebKit.
- Whoever runs the server can read the data while it runs; encryption protects disks and
  backups, not a compromised host. Hosting other people's bank data makes the operator
  responsible for it under the LGPD.
- Unverified until built: compiling Tauri without `wry` on Linux, memory per loaded account.
