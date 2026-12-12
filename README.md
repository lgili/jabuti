# Jabuti 🐢

**Local-first money & investments app with your own AI — Mac, iPhone, self-hosted.**
First-class Brazil: Open Finance bank sync, B3 investments and income tax (IR).

> Like the jabuti (a Brazilian tortoise): slow and steady wins, it carries its home on its
> back, and its shell keeps what's inside safe. Your data lives on your devices.

*App de finanças e investimentos local-first, com a sua própria IA. Mac, iPhone e self-hosted.*

## Status

Early development. Not usable yet.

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
apps/desktop     Tauri shell + React UI
docs/adr         architecture decisions
```

Your data lives in one SQLite file in the app's data folder
(`~/Library/Application Support/com.lgili.jabuti/jabuti.db` on macOS).

## License

[MIT](LICENSE)
