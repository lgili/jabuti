# Jabuti as a server, for many people

`jabuti-server` runs the same app in a browser, for several people at once, each with their
own sign-in and their own data. It's a separate way to run Jabuti: the desktop and phone
apps keep working as before. Why it's built this way: [ADR 0002](adr/0002-server-mode.md).

Unlike the desktop app, **the server holds other people's bank data**. Whoever runs it is
responsible for it (in Brazil, under the LGPD) and can read it while it runs.

## What people see

An invitation link opens the first access: a password, an authenticator app, recovery
codes, and then their own empty Jabuti.

![First access: invitation, password, authenticator app, recovery codes, Jabuti](screenshots/server/first-access.gif)

Signing in again: email and password, then the 6-digit code from the app (or a recovery
code, for a lost phone). Mistakes are said in the same card.

![Signing in: password, then the authenticator app's code](screenshots/server/sign-in.gif)

A lost phone: one of the recovery codes, each good once. Too many wrong tries for one email
(10 in 15 minutes) or from one address (30) wait 15 minutes; an invitation works once.

<p>
<img src="screenshots/server/recovery-code.png" width="32%" alt="Signing in with a recovery code">
<img src="screenshots/server/too-many-attempts.png" width="32%" alt="Too many attempts: wait 15 minutes">
<img src="screenshots/server/invitation-used.png" width="32%" alt="An invitation that was already used">
</p>

Inside, Jabuti is the same app. Settings gains **Your account** (the email, Security and Sign
out), and Sign out is also in the sidebar. What only works on the computer the app runs on
(pairing a phone over Wi-Fi, opening the backups folder, exporting files, the assistant on
this computer) isn't shown.

![Settings: your account, with Security and Sign out](screenshots/server/settings-account.png)

Security changes the password or makes new recovery codes. Signed in for more than 15
minutes, it asks for the password again first.

<p>
<img src="screenshots/server/security.png" width="48%" alt="Security: change the password, new recovery codes">
<img src="screenshots/server/confirm-its-you.png" width="48%" alt="Confirm it's you: the password again">
</p>

About says who updates it: whoever runs the server. When a newer release is out, it says so.

![Settings: your data, kept on the server, and About](screenshots/server/settings-about.png)

In dark mode and on a phone's browser, with the same look as the app:

<p>
<img src="screenshots/server/dark-authenticator.png" width="40%" alt="Linking the authenticator app, in dark mode">
<img src="screenshots/server/phone-authenticator.png" width="27%" alt="On a phone: open the authenticator app with one tap">
<img src="screenshots/server/phone-home.png" width="27%" alt="Jabuti on a phone's browser">
</p>

## How it keeps accounts apart

- **Email, password and an authenticator app** for everyone: nobody gets in without the
  code from their phone. The checking is done by [Ory Kratos](https://www.ory.sh/kratos/),
  inside the same container; the screens are Jabuti's. Sign-in attempts are limited (per
  address, per email, per sign-in). Sessions live on the server, in a cookie scripts can't
  read, sent to this site only (`SameSite=Strict`), and end after 30 minutes unused or 8
  hours in all.
- **One folder per account**, `accounts/<id>/` in the data volume, with its own SQLite
  database and backups. The account is taken from the session, never from the request, and
  each account's commands only ever open their own folder.
- **The database and its backups are encrypted** (SQLCipher), each account with its own
  key derived from the server's master key: a copied disk or backup shows nothing.
- **Bank and AI keys** go to the account's folder too, each sealed (XChaCha20-Poly1305)
  with a key derived for that account from the server's master key. The master key is a
  Docker secret, outside the data volume and its backups.
- Commands that act on the computer the app runs on (export to Downloads, show backups,
  add to Claude Desktop, pairing a phone) don't exist on the server.
- Accounts load on their first request and leave memory after 15 minutes unused.
- Every sign-in, sign-out, failed sign-in and new account is logged in `server.db`.

## Run it

You need a Linux server with Docker, and a name in your DNS pointing to it, for example
`jabuti.example.com`.

```bash
git clone https://github.com/lgili/jabuti && cd jabuti
docker build -f apps/server/Dockerfile -t jabuti-server .
cd apps/server
cp .env.example .env            # set JABUTI_HOST
openssl rand -hex 32 > master_key
sudo chown 10001 master_key && sudo chmod 400 master_key   # only Jabuti's user (in the container) reads it
```

**Keep a copy of `master_key` offline** (printed, or in a password manager). Without it,
nothing can be opened: not the saved bank and AI keys, **not the accounts' data**.

1. `docker compose up -d`.
2. Invite yourself: `docker compose exec jabuti jabuti-server invite you@example.com`. It
   prints a link (valid 48 hours, once). Until someone has signed in, the `jabuti` log
   reminds you of this.
3. Open the link: create your password, link an authenticator app on your phone (Google
   Authenticator, Microsoft Authenticator, 1Password...) and save the recovery codes.

Signing out, password and recovery codes: Settings → Your account (and Sign out in the
sidebar).

## Who gets in: invites only

Nobody can create an account by themselves. To let someone in:

1. **Invite**: `docker compose exec jabuti jabuti-server invite their@email.com [hours]`
   (48 hours unless you say otherwise; at most a week).
2. **Send the link** however you like: message, email. Anyone holding it can use it, so
   send it only to that person.
3. **They open it**, create their password and link their authenticator app, and land in
   their own empty Jabuti.

**Forgot the password, lost the phone?** Run the same `invite` for their email: the new link
lets them choose a new password. Someone who lost their phone signs in with a recovery
code instead of the app's code.

**Email is optional.** Without it, you send links by hand, as above. With it, people can
reset a forgotten password themselves ("Forgot your password?" on the sign-in page): put the
SMTP address in a file (`echo 'smtps://user:password@smtp.example.com:465/' > smtp_url`, then the same
`chown`/`chmod` as `master_key`) and
turn on the lines marked in `compose.yaml`. The second factor still applies: an email alone
never opens an account.

## Update

The server doesn't update itself: it would need control of Docker, which is control of the
whole machine. Settings → About tells everyone when a newer version is out (the server
reads the version number from GitHub every 6 hours; `JABUTI_UPDATE_CHECK=off` in the
`jabuti` service turns that off). To install it:

```bash
cd apps/server && ./update.sh
```

It gets the new version, builds it while Jabuti keeps running, stops Jabuti for a moment
to copy its data to `backups/`, and starts the new version. A change rebuilds in about a
minute; the first build takes a few. People see "Jabuti was updated" on their next visit.

**Going back:** `docker image tag jabuti-server:previous jabuti-server && docker compose up -d`.
If the new version already changed the data, restore the backup into the volume too.

## Keep it safe

- **Don't expose more than you need.** For a family, keep it private: no router ports,
  reach it through [Tailscale](https://tailscale.com) and its HTTPS. Exposed to the
  internet, put a second gate in front (Cloudflare Tunnel + Access, for example).
- **Back up the `jabuti` volume** to another disk, encrypted (restic, age), and test a
  restore. The master key stays out of that backup.
- The databases are encrypted, but logs, memory and swap aren't: an encrypted disk
  still helps.
- Update regularly: `./update.sh` (above), and `docker compose pull` for Caddy.
- To let someone go, delete their sign-in in Kratos (from inside the container, with its
  admin API on 127.0.0.1:4434); their data stays in `accounts/` until you remove it.
  Restart `jabuti` to end their session at once.

## Limits today

- One server process. The ADR's later phases cover more servers and a lighter runtime;
  they start when measurements call for them.
- The image (about 55 MB to download) still carries GTK libraries, which Tauri links on
  Linux though the server never opens a window; it has no shell or package manager.
- The stock screener's data (tens of MB) is downloaded per account that uses it.
- The assistant's Ollama option works only with Ollama servers you list in
  `JABUTI_OLLAMA_URLS` in `.env` (e.g. `http://ollama:11434`, one you run next to it);
  people pick from those and can't type another. Leave it empty and only the Claude API
  key option works.
