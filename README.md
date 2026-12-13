# Jabuti 🐢

**Local-first money & investments app with your own AI — Mac, iPhone, self-hosted.**
First-class Brazil: Open Finance bank sync, B3 investments and income tax (IR).

> Like the jabuti (a Brazilian tortoise): slow and steady wins, it carries its home on its
> back, and its shell keeps what's inside safe. Your data lives on your devices.

*App de finanças e investimentos local-first, com a sua própria IA. Mac, iPhone e self-hosted.*

## Status

Early development. Not usable yet.

## B3 investments and income tax

Import the spreadsheets from the B3 investor area (*Extratos → Movimentação* or
*Negociação*, downloaded in Excel). Jabuti rebuilds each position at weighted average
cost (the Brazilian rule), values it at the exchange's latest close and shows what the
yearly tax return asks for: assets on 31 December at cost, exempt and withheld income,
and sales per month with the R$ 20,000 stock exemption. It is a base to check, not the
tax itself (day trades and carried losses are left to you).

Prices come from B3's own daily file (COTAHIST), which lists every instrument traded that
day: downloading it tells nobody what you own.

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

## Development

Needs Rust (stable), Node 24 and pnpm 10. On macOS, Xcode command line tools.

```sh
pnpm install
pnpm dev      # opens the desktop app with hot reload
pnpm check    # typecheck, fmt, clippy, tests (same as CI)
```

```text
crates/core      domain types (pure, no I/O)
crates/storage   SQLite storage and migrations
crates/import    statements: OFX, CSV, B3 spreadsheets, B3 daily prices
crates/mcp       read-only MCP server (stdio)
apps/desktop     Tauri shell + React UI
docs/adr         architecture decisions
```

Your data lives in one SQLite file in the app's data folder
(`~/Library/Application Support/com.lgili.jabuti/jabuti.db` on macOS).

## License

[MIT](LICENSE)
