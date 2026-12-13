# Jabuti 🐢

**Local-first money & investments app with your own AI — Mac today, iPhone and self-hosted next.**
First-class Brazil: Open Finance bank sync, B3 investments and income tax (IR).

> Like the jabuti (a Brazilian tortoise): slow and steady wins, it carries its home on its
> back, and its shell keeps what's inside safe. Your data lives on your devices.

*App de finanças e investimentos local-first, com a sua própria IA. Sincroniza bancos pelo
Open Finance, importa a B3 e monta a base do Imposto de Renda — tudo no seu computador.*

![Overview: net worth, spending, next card bill and subscriptions](docs/screenshots/overview.png)

<sub>All screenshots use the built-in demo data: fake people, fake balances.</sub>

## What it does

- **Every account in one place.** Bank accounts and cards through Open Finance
  ([Meu Pluggy](https://meu.pluggy.ai), free), or OFX/CSV statements. Balances, net worth
  over time, several currencies.
- **Where the money went.** Categories that learn from your corrections, a review queue,
  budgets, a money-flow diagram, and subscriptions found in your history, with price
  rises flagged.
- **Investments, with returns that mean something.** Import your B3 statements: positions
  at weighted average cost, valued at the exchange's close, and a time-weighted return
  next to the CDI and the Ibovespa, so contributions don't count as profit.
- **Income tax base (IR).** Assets on 31 December at cost, exempt and taxable income, and
  sales per month with the R$ 20,000 stock exemption.
- **Couples.** Each person has their own connections; see everything together or one
  person at a time.
- **Your own AI, read-only.** A built-in [MCP](https://modelcontextprotocol.io) server
  lets Claude or another assistant answer questions about your money, at a level you
  control.
- **Privacy mode** hides every amount with one click, for screen sharing.

![Where the money went: income on the left, categories on the right](docs/screenshots/money-flow.png)

## Install

Download the latest `.dmg` from [Releases](https://github.com/lgili/jabuti/releases)
(macOS, Apple Silicon and Intel). While the app is unsigned, macOS asks you to confirm the
first launch: right-click Jabuti in Applications → **Open**.

On first launch choose **Load demo data** to look around, then connect a bank or import a
statement. Real data replaces the demo.

## Your data stays yours

- Everything lives in one SQLite file on your computer
  (`~/Library/Application Support/com.lgili.jabuti/jabuti.db` on macOS). No Jabuti
  account, no Jabuti server, no analytics.
- Bank credentials are stored in the macOS Keychain, never in the database.
- The app only goes online for:

| What | Where | When |
|---|---|---|
| Bank sync | Pluggy, with your own Meu Pluggy credentials | only if you connect a bank |
| Stock prices | B3's public daily price file (COTAHIST) | when you have B3 investments |
| CDI | Banco Central's public API | when you have B3 investments |

The price file lists every instrument traded that day, so downloading it tells nobody what
you own.

## B3 investments and income tax

![Investments: allocation by class and positions](docs/screenshots/investments.png)

Import the spreadsheets from the B3 investor area (*Extratos → Movimentação* or
*Negociação*, downloaded in Excel). Jabuti rebuilds each position at weighted average
cost (the Brazilian rule), values it at the exchange's latest close and shows:

- **Returns**: what the portfolio earned on its own, month by month (modified Dietz,
  chained), next to the CDI and the Ibovespa (via BOVA11, whose fee keeps it slightly
  below the index).
- **Income**: dividends, JCP and fund income per month.
- **What the tax return asks for**: assets on 31 December at cost, exempt and withheld
  income, sales per month with the R$ 20,000 stock exemption.

It is a base to check, not the tax itself: day trades and carried losses are left to you.

![Returns next to the CDI and the Ibovespa](docs/screenshots/returns.png)

![Income tax: assets on 31 December at cost](docs/screenshots/tax.png)

## Ask your AI about your money (MCP)

Jabuti ships a read-only [MCP](https://modelcontextprotocol.io) server inside the app itself.
Turn it on under **Your data → AI assistants**, choosing what assistants may read:

| Level | What an assistant sees |
|---|---|
| Off (default) | nothing |
| Summaries | balances, spending per category, money flow; no transaction text |
| Everything | also transactions and subscriptions; CPF/CNPJ numbers are always masked |

Then add it to your assistant (the app shows this snippet with the right path and a copy button):

```json
{ "mcpServers": { "jabuti": { "command": "/Applications/Jabuti.app/Contents/MacOS/jabuti-desktop", "args": ["--mcp"] } } }
```

It opens the database read-only and checks the level on every call, so switching it off works at once.

## Roadmap

- iPhone app, syncing with the Mac without a central server
- Self-hosted web version
- Day trades and carried losses in the tax report

## Development

Needs Rust (stable), Node 24 and pnpm 10. On macOS, Xcode command line tools.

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
apps/desktop     Tauri shell + React UI
docs/adr         architecture decisions
```

Money is never a float: amounts are `rust_decimal` in Rust and strings in the UI. The UI
is written in English and translated to Portuguese (`apps/desktop/src/lib/pt.ts`);
`pnpm check` fails on a missing translation.

Releases: bump the version in `apps/desktop/src-tauri/tauri.conf.json`, push a tag like
`v0.1.0`, and the Release workflow attaches a universal macOS build to a draft release.

## License

[MIT](LICENSE)
