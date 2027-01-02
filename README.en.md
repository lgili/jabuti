# Jabuti Finanças 🐢

**Local-first money & investments app with your own AI — Mac, Windows, Linux, Android and iPhone.**
First-class Brazil: Open Finance bank sync, B3 investments and income tax (IR).

> Like the jabuti (a Brazilian tortoise): slow and steady wins, it carries its home on its
> back, and its shell keeps what's inside safe. Your data lives on your devices.

🇧🇷 **[Leia em português](README.md)** · [Site](https://lgili.github.io/jabuti/)

[![Latest release](https://img.shields.io/github/v/release/lgili/jabuti)](https://github.com/lgili/jabuti/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/lgili/jabuti/total)](https://github.com/lgili/jabuti/releases)
[![MIT license](https://img.shields.io/github/license/lgili/jabuti)](LICENSE)
[![GitHub stars](https://img.shields.io/github/stars/lgili/jabuti?style=social)](https://github.com/lgili/jabuti/stargazers)

⭐ If Jabuti is useful to you, [give it a star](https://github.com/lgili/jabuti/stargazers): it is how other people find the project.

▶️ **[Try it in your browser](https://lgili.github.io/jabuti/demo/)**: the real app with made-up
data, nothing to install.

[![A tour of the app: home with the accounts and the card's open bill, the month, the calendar with the bank balance day by day, budget, transactions, goals, investments, returns and the stock screener](docs/screenshots/tour.gif)](https://lgili.github.io/jabuti/demo/)

<sub>All screenshots use the built-in demo data: fake people, fake balances.</sub>

## What it does

- **Every account in one place.** Bank accounts and cards through Open Finance
  ([Meu Pluggy](https://meu.pluggy.ai), free), or OFX/CSV statements. Balances, net worth
  over time, several currencies.
- **Where the money went.** Categories that learn from your corrections, a review queue,
  budgets, a money-flow diagram, and subscriptions found in your history, with price
  rises flagged.
- **Month by month.** What came in, what went out and what was left in any of the last
  12 months, each category against its usual, and a tap from a category to its transactions.
- **Goals and what's coming.** Savings goals and an emergency fund (N months of your own
  spending), each with the pace you're saving at and when you'll get there; a calendar of
  the next 30 days of bills, repeating charges, loan installments, your salary and
  expected dividends, with the bank balance day by day and a warning when it won't cover
  what's due.
- **Loans and projects.** Car or house financing (Price or SAC) with what's still owed taken
  off your net worth, extra payments that show the interest they spare before you make
  them, and `#tags` in notes to see what a trip or a renovation cost, with a limit per tag,
  each month or in total, if you want one.
- **Investments, with returns that mean something.** Import your B3 statements: positions
  at weighted average cost, valued at the exchange's close, and a time-weighted return
  next to the CDI and the Ibovespa, so contributions don't count as profit. Tesouro Direto
  bonds at the Treasury's daily price; crypto typed in by hand.
- **What to buy this month.** Set the mix you want (e.g. BOVA11 50%, HGLG11 30%) and type
  how much you'll invest: it goes to what is furthest below target, in whole shares,
  without selling anything.
- **Stock screener (desktop).** Every liquid Brazilian stock scored on quality, value,
  balance sheet, momentum, growth and low volatility against its own sector, from the CVM's
  annual statements and B3 prices. Each score opens into the numbers behind it, with red
  flags for distress, inflated earnings (Beneish) and heavy debt, a conviction check from
  resampling, and Greenblatt's Magic Formula side by side. Real-estate funds (FIIs) get
  their own tab, compared with funds of the same kind. Public data only; numbers to
  study, not advice.
- **Income tax (IR).** Assets on 31 December at cost, exempt and taxable income, and the
  monthly tax on sales: day trades, the R$ 20,000 stock exemption, losses carried forward
  and the DARF to pay, with its due date on the calendar and a reminder five days before.
  Each asset's return fields (group, code, CNPJ, a description to paste) with copy buttons
  and a CSV export.
- **Alerts.** Optional notifications for a card bill due in 3 days, a budget at 80% or used
  up, a subscription that got pricier, or a charge far above what its category usually
  costs. Worked out on your device.
- **Couples.** Each person has their own connections; see everything together or one
  person at a time.
- **Your own AI, read-only.** A built-in [MCP](https://modelcontextprotocol.io) server
  lets Claude or another assistant answer questions about your money, at a level you
  control. Or ask right in the app, with your own Claude API key or a local Ollama.
- **Privacy mode** hides every amount with one click, for screen sharing.

![Where the money went: income on the left, categories on the right](docs/screenshots/money-flow.png)

## Install

Download the latest build from [Releases](https://github.com/lgili/jabuti/releases):

| System | File | First launch |
|---|---|---|
| macOS (Apple Silicon and Intel) | `.dmg` | While unsigned: right-click Jabuti in Applications → **Open** |
| Windows 10/11 | `-setup.exe` (or `.msi`) | While unsigned: SmartScreen → **More info** → **Run anyway** |
| Linux | `.AppImage`, `.deb` or `.rpm` | Saves secrets through the Secret Service (GNOME Keyring, KWallet) |
| Android 7+ | `_android.apk` | Open the file on the phone and allow installing from that app when Android asks |
| iPhone (iOS 15+) | built on your Mac | Not on the App Store yet: [install it yourself](#install-on-your-iphone) with a free Apple ID |

On first launch choose **Load demo data** to look around, then connect a bank or import a
statement. Real data replaces the demo.

### On your own server (Docker)

Rather open Jabuti in a browser, from any device at home? It also runs as a container,
with the data in a volume of yours and one password for the household:

```bash
docker run -d -p 127.0.0.1:8080:8080 -v jabuti-data:/data -e JABUTI_PASSWORD='a long password' ghcr.io/lgili/jabuti:latest
```

Open <http://localhost:8080>. It is the same app, one more option next to the installers,
and the phone and desktop apps sync with the server.
To reach it from outside your home, put HTTPS in front of it: the steps, what lives in
the volume and what this version leaves out are in [docs/self-hosted.md](docs/self-hosted.md).

## Your data stays yours

- Everything lives in one SQLite file on your computer
  (`~/Library/Application Support/com.lgili.jabuti/jabuti.db` on macOS,
  `%APPDATA%\com.lgili.jabuti` on Windows, `~/.local/share/com.lgili.jabuti` on Linux). No Jabuti
  account, no Jabuti server, no analytics.
- Bank credentials are stored in the system's keychain (macOS Keychain, Windows Credential
  Manager, Linux Secret Service), never in the database.
- The app only goes online for:

| What | Where | When |
|---|---|---|
| Bank sync | Pluggy, with your own Meu Pluggy credentials | only if you connect a bank |
| Stock prices | B3's public daily price file (COTAHIST) | when you have B3 investments |
| CDI | Banco Central's public API | when you have B3 investments |
| Assistant | Anthropic, with your own API key (Ollama stays on your computer) | only when you ask it something |
| Updates | GitHub Releases | at launch, to check for a new version |

The price file lists every instrument traded that day, so downloading it tells nobody what
you own.

## Phone (iPhone and Android)

<img src="docs/screenshots/phone.gif" width="260" align="right" alt="The phone app: home, the card's open bill, the month, transactions, investments and accounts">

The phone app syncs straight with your computer over Wi-Fi: no account, no server in
between. On the computer, Settings → Pair phone shows a QR code; scan it in the phone app
(Settings → Your Mac) once. From then on the phone syncs whenever it opens at home.
Away from home too, if you run a small relay on a server of your own: it passes along the
encrypted sync without being able to read it ([docs/relay.md](docs/relay.md)).

- The code holds a fresh 32-byte key, kept in the system keychain on both devices (on
  Android, in the app's private storage). Connections
  use the Noise protocol (`NNpsk0`, ChaCha20-Poly1305): without the key nothing gets
  through, and every session has its own keys.
- Every change is logged per row; each side sends what the other hasn't seen yet. When the
  same row changed on both, the later edit wins. Deletions sync too.
- Banks connect on either device, and the phone syncs them on its own when it opens (at
  most every 6 hours), so a phone alone is enough. The Pluggy keys travel inside the
  encrypted sync to a paired device that lacks them (never over one it has), so whichever
  device you set up first, the other needn't type them. A bank is synced by the devices
  that have the keys, and the result reaches the other through this sync. Statements and
  B3 imports are set up on the computer.
- Both devices need the same Jabuti version; an older one is asked to update.

### Install on your iPhone

The iPhone app isn't on the App Store yet, so it's built on your Mac and signed with your
own Apple ID. A free account works.

You need, once:

1. A Mac with [Xcode](https://apps.apple.com/app/xcode/id497799835) (open it once to finish
   installing), [Rust](https://rustup.rs), [Node.js](https://nodejs.org) and
   [pnpm](https://pnpm.io/installation).
2. Xcode → Settings → Accounts → **+** → your Apple ID. Select it → **Manage Certificates**
   → **+** → **Apple Development**.
3. The iPhone connected by cable, unlocked, with **Trust** tapped. On iOS 16 or later, turn
   on Settings → Privacy & Security → **Developer Mode** (the iPhone restarts).

Then, in a clone of this repository:

```bash
scripts/install-iphone.sh
```

It builds Jabuti, installs it on the iPhone and opens it. If iOS says "Untrusted
Developer", go to Settings → General → VPN & Device Management and trust your Apple ID.

With a free Apple ID the app stops opening after 7 days: connect the iPhone and run the
script again. Your data stays. A paid developer account lasts a year. The app is installed
under its own identifier, `jabuti.<your team>`, because an Apple ID can't sign another
team's; set `JABUTI_BUNDLE_ID` to choose one, and `JABUTI_DEVICE` when more than one iPhone
is paired.

## B3 investments and income tax

![Investments: allocation by class and positions](docs/screenshots/investments.png)

Import the spreadsheets from the B3 investor area (*Extratos → Movimentação* or
*Negociação*, downloaded in Excel). Jabuti rebuilds each position at weighted average
cost (the Brazilian rule), values it at the exchange's latest close and shows what is
listed below.

Keep your trades in a spreadsheet of your own? The same button reads a CSV (or Excel file)
with the columns `date, type, ticker, quantity, price` (`total` and `broker` are optional):

```csv
date,type,ticker,quantity,price
2024-03-10,buy,PETR4,100,35.50
2024-04-02,sell,PETR4,40,38.00
2024-06-01,dividend,PETR4,,90.00
```

Column names also work in Portuguese, dates also as `10/03/2024`, and numbers with a
decimal point or comma. An asset B3 does not trade stays at its cost.

**US stocks and other currencies.** Add a `currency` column and the rows in `USD` (or
`EUR`, …) go to a portfolio of their own, kept in that currency:

```csv
date,type,ticker,quantity,price,currency
2024-05-20,buy,AAPL,3,190.00,USD
2024-06-10,split,NVDA,9,,USD
```

Net worth and investments gain a total in reais, at the Brazilian central bank's selling
rate for the dollar (or euro). For the closing prices of US stocks and ETFs, paste your
own free [Tiingo](https://www.tiingo.com) key under *Investments*: without it, the
position stays at its cost. What is held abroad is left out of the return against the CDI,
the contribution plan and the income tax figures, which follow Brazil's exchange and
rules; a split goes in as a row with the shares received.

What the app shows:

- **Returns**: what the portfolio earned on its own, month by month (modified Dietz,
  chained), next to the CDI and the Ibovespa (via BOVA11, whose fee keeps it slightly
  below the index).
- **Income**: dividends, JCP and fund income per month.
- **What the tax return asks for**: assets on 31 December at cost, exempt and withheld
  income.
- **Monthly tax on sales**: stocks 15% (exempt when the month's ordinary stock sales stay
  under R$ 20,000), ETFs, BDRs and options 15%, day trades and real estate funds 20%. Each
  kind of loss is carried forward against its own gains; a DARF under R$ 10 waits for the
  next one; the due date is the last business day of the following month.
- **Options**: bought or written, closed, day-traded or left to expire worthless (the
  writer keeps the premium, the holder loses it).
- **Tax withheld by the broker** (0.005% of a day's sales, 1% of day-trade gains) is
  estimated from the sales and taken off the DARF.
- **Brokerage notes** (PDF, in the SINACOR layout most brokers use; checked against real
  notes in the usual layout, Clear's and Inter's), imported with the
  same button as the statements: the day's fees go into the cost of what was bought and
  come off what a sale brought, and the tax the note says was withheld replaces the
  estimate. A note whose numbers don't add up to its net amount is refused, not guessed.
  The year's notes are listed there, and each can be removed.

It is a base to check: without the notes the withholding is an estimate and fees are left
out, an exercised option is flagged for you to adjust, and futures, forwards and gold are
left out. Notes are new: compare the first ones you import with the PDF.

![Returns next to the CDI and the Ibovespa](docs/screenshots/returns.png)

![Income tax: assets on 31 December at cost](docs/screenshots/tax.png)

## Ask your AI about your money (MCP)

Jabuti ships a read-only [MCP](https://modelcontextprotocol.io) server inside the app itself.
Turn it on under **Your data → AI assistants**, choosing what assistants may read:

| Level | What an assistant sees |
|---|---|
| Off (default) | nothing |
| Summaries | balances, spending per category, money flow, investments with returns vs CDI and Ibovespa, tax on sales; no transaction text |
| Everything | also transactions and subscriptions; CPF/CNPJ numbers are always masked |

Then click **Add to Claude Desktop**: Jabuti adds itself to Claude's MCP servers, keeping the
rest of Claude's settings (the old file stays next to it as a backup), and you restart Claude.
For Claude Code, Cursor or others, the app shows the command and this snippet with the right
path and a copy button:

```json
{ "mcpServers": { "jabuti": { "command": "/Applications/Jabuti.app/Contents/MacOS/jabuti-desktop", "args": ["--mcp"] } } }
```

It opens the database read-only and checks the level on every call, so switching it off works at once.

### Or ask inside the app

The **Assistant** page chats with the same read-only tools and the same level. Pick where
it runs: **Claude** with your own API key (kept in the system keychain; your question and
what it reads go to Anthropic), or **Ollama** on your computer, where nothing leaves it
(`ollama pull qwen3`, or any model with tool calling).

## Roadmap

- iPhone app on the App Store and TestFlight

## Development

Needs Rust (stable), Node 24 and pnpm 10. On macOS, Xcode command line tools; on Linux, the
[Tauri system packages](https://v2.tauri.app/start/prerequisites/#linux) plus `libdbus-1-dev`.

```sh
pnpm install
pnpm dev      # opens the desktop app with hot reload
pnpm check    # typecheck, translations, fmt, clippy, tests (same as CI)
```

```text
crates/core      domain types and rules (pure, no I/O)
crates/storage   SQLite storage and migrations
crates/import    statements: OFX, CSV, B3 spreadsheets, B3 daily prices
crates/pluggy    Open Finance client (Pluggy)
crates/mcp       read-only MCP server (stdio)
crates/sync      Mac ↔ iPhone sync over the local network (Noise)
crates/relay     optional relay for syncing away from home (sees only ciphertext)
crates/server    self-hosted server: the same commands over HTTP, behind a password (Docker)
apps/desktop     Tauri shell (macOS, Windows, Linux, iOS) + React UI
docs/adr         architecture decisions
```

Money is never a float: amounts are `rust_decimal` in Rust and strings in the UI. The UI
is written in English and translated to Portuguese (`apps/desktop/src/lib/pt.ts`);
`pnpm check` fails on a missing translation.

Releases: bump the version in `apps/desktop/src-tauri/tauri.conf.json`, push a tag like
`v0.1.0`, and the Release workflow runs the tests on macOS, Windows and Linux, builds the
installers, installs and starts each one, and attaches them to a draft release. Run it by
hand from the Actions tab to get the installers without a release.

The app updates itself: at launch it reads `latest.json` from the latest release and offers
the new version, which it installs only if it is signed with the project's updater key
(public half in `tauri.conf.json`; private half in the `TAURI_SIGNING_PRIVATE_KEY` secret).
Lose that key and installed apps can no longer update, so keep a backup of it.

## Contributing

Bug reports, ideas and pull requests are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md)
(in Portuguese; English is fine in issues and pull requests).

## License

[MIT](LICENSE). Bank logos are trademarks of their banks, used only to identify accounts: see
[where each comes from](apps/desktop/src/assets/banks/README.md).
