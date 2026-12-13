# Changelog

## [0.4.0]

**Alerts**
- Optional notifications (Settings → Alerts): a card bill due in 3 days, a budget at 80% or
  used up, a subscription that got pricier, a charge far above what its category usually
  costs. Worked out on the device after each sync, each one shown once.

**Assistant**
- The in-app assistant can suggest a monthly budget or a categorization rule. Each shows
  up as a card with Apply and Dismiss; nothing changes until you tap Apply, and Undo takes
  it back. The MCP server for outside assistants stays read-only.
- The conversation, and each card's Undo, stay when you switch pages.
- The assistant page opens without a system keychain (Ollama on Linux without a secret
  service).

## [0.3.0]

**Phone without a computer**
- The phone connects banks and syncs them by itself: the Meu Pluggy authorization opens in
  the phone's browser, and the app syncs when it opens (at most every 6 hours). Tested on a
  real iPhone.
- A bank set up on another device no longer shows a "no credentials" error; it says which
  device syncs it.
- The tab bar no longer covers the field being typed in.

**iPhone**
- `scripts/install-iphone.sh` builds Jabuti on your Mac and installs it on your iPhone with
  your own Apple ID (free accounts work). See "Install on your iPhone" in the README.

**Releases**
- The Android emulator check fails only when Jabuti itself crashes.

## [0.2.0]

First public release.

**Money**
- Bank accounts and cards through Open Finance ([Meu Pluggy](https://meu.pluggy.ai)), or OFX/CSV statements.
- Categories that learn from your corrections, a review queue, budgets, a money-flow diagram,
  and subscriptions found in your history, with price rises flagged.
- Couples: each person has their own connections; see everything together or one at a time.

**Investments**
- B3 statements: positions at weighted average cost, valued at the exchange's close, and a
  time-weighted return next to the CDI and the Ibovespa.
- What to buy this month: split a contribution towards your target mix, in whole shares.
- Income tax (IR): assets on 31 December, exempt and taxable income, and the monthly tax on
  sales with day trades, the R$ 20,000 exemption, losses carried forward and the DARF.
- Bank connections say why they bring no investments.

**AI**
- Read-only MCP server for Claude Desktop and other assistants, behind a privacy level you choose.
- In-app assistant with your own Claude API key or a local Ollama; it reads balances,
  spending, investments, returns and tax through the same tools and level.

**Apps**
- macOS, Windows and Linux, with automatic updates.
- Android (APK) and iPhone (build it yourself), syncing with the computer over Wi-Fi.
