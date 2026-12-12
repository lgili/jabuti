# ADR 0001 — Stack: Rust core, React UI, Tauri shells

Status: accepted · 2026-12-12

## Context

Jabuti is a local-first money and investments app. It must run on Mac **and iPhone** with
the user's data on their own devices, sync bank accounts automatically (Brazil first, via
Open Finance aggregators), and be pleasant enough to attract open-source users and
contributors. One codebase, one maintainer to start.

## Decision

- **Core in Rust** (`crates/`): domain types, ledger, storage, importers, bank providers.
  Rust is the only option that runs the same code on desktop, iOS and a server, with exact
  decimal money (`rust_decimal`). Python cannot run on iOS; TypeScript is weak for the
  numerical/portfolio work Jabuti grows into.
- **UI in React 19 + TypeScript** (`apps/desktop`): Vite, Tailwind CSS v4, shadcn/ui. The
  largest contributor pool and the most polished component ecosystem.
- **Shells:** Tauri v2 for desktop and mobile. A self-hosted server mode (axum + Docker)
  later, reusing the same crates.
- **Storage:** SQLite through `rusqlite` (bundled). Synchronous and simple, runs everywhere,
  no compile-time query database. Migrations are an append-only list applied with
  `PRAGMA user_version`.

## Rules that follow

- Money is `Decimal` in Rust and a **decimal string** in JSON. The UI never does float math
  on balances; totals are computed in Rust.
- Every table: UUIDv7 `id`, `updated_at`, `deleted_at` tombstone (no hard deletes). This keeps
  multi-device sync possible without a schema rewrite.
- The Tauri shell stays thin: commands map to crate functions, nothing more.
- A Content Security Policy is always on.

## Consequences

- Two languages (Rust + TS) raise the bar for contributors compared with TS-only.
- The existing Python quant engine (Quantfólio) is not reused directly; it becomes a test
  oracle (golden fixtures) when portfolio analytics are ported to Rust.
