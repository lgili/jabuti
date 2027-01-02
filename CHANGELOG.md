# Changelog

## [Unreleased]

**Investments**
- Trades kept in a spreadsheet of your own are imported from a CSV (or Excel file) with the
  columns date, type, ticker, quantity and price, in English or Portuguese, with a decimal
  point or comma. An asset B3 does not trade stays at its cost.
- Stocks held abroad: rows with a `currency` column (USD, EUR, …) go to a portfolio of
  their own in that currency. Net worth and investments show a total in reais at the
  central bank's selling rate, and US stocks and ETFs get their closing prices with your
  own free Tiingo key (Investments → Prices of US assets). They stay out of Brazil's tax
  figures, the return against the CDI and the contribution plan.

**Self-hosted**
- The desktop app syncs with a self-hosted server: paste the server's pairing code in
  Settings → Phone → Pair with a server. It syncs when the app opens and when its window
  comes back to the front.

## [0.14.0]

**Investments**
- How much in stocks can still be sold this month with the gain staying exempt: the
  R$ 20,000 limit, what the month's ordinary stock sales already used and what is left,
  for one person who holds stocks.

**Self-hosted**
- Jabuti also runs on your own server, as a Docker container: the same app opened in a
  browser, with the data in a volume and one password for the household
  (`docs/self-hosted.md`). The desktop and phone apps are unchanged. Left out for now:
  notifications and the MCP server.
- The phone app pairs and syncs with the server as it does with a computer, at the address
  set in `JABUTI_SYNC_HOST`.
- The image is published for amd64 and arm64.

## [0.13.0]

**Notifications**
- On the phone, what the coming days bring is left scheduled with the system: a card bill
  about to fall due or to close, and a DARF, are told at 9 in the morning of their day with
  the app closed. The amounts are the ones known when the app was last opened.
- Settings says how many alerts the phone has scheduled and the day of the next one.

**Cards**
- With your closing day said, the last closed bill tells whether a purchase made on the
  closing day itself goes on the bill that closes or on the next one, and the open bill is
  cut the same way.

**Brokerage notes**
- Clear's notes are read: their amounts come glued before each label with the C/D after it,
  and a note over several pages repeats the labels on every page. Found by running the
  reader on real sample notes for the first time.
- Inter's notes are read too: the net amount comes first and the summary after it, in
  blocks of labels, marks and amounts. Each block has to add up to its own total.
- A PDF whose text can't be read says so, instead of "not a brokerage note". Órama's
  layout is still refused (never read wrong).
- When a note is refused, the message names the layouts that are read.

**Demo**
- The demo card's bill dates line up on any day of the month, and the web demo lives on the
  day its data is from.

**Project**
- The README is in Portuguese first (English in `README.en.md`), and there is a
  contributing guide. Settings → About links to the repository for a star.

## [0.12.0]

**Home**
- An account's circle carries its bank's symbol instead of the initial, for the banks whose
  logo has one: Nubank, Itaú, Bradesco, Santander, Banco do Brasil, Inter, BTG, Sicredi,
  Banrisul, Original, PicPay, Mercado Pago and PagBank.
- The month card splits what is still expected to go out: the fixed bills to come (charges
  that repeat and loan installments, from the calendar) and what is left for everything else
  until the month ends.
- Next to what is free until the month ends, what that is a day.

**Month**
- Per person: with accounts of two or more people in view, what went out and came in for each
  of them (and for the shared accounts) in the month picked.
- The last 12 months added up: what came in, went out and was left, and each category's total
  with what it takes a month. A tap opens the category's transactions.

**Cards**
- You can say which day a card's bill closes on (Accounts, under the card). The bank does not
  send it, and a card used rarely only lets the app estimate it; with your day, "closes in N
  days" and the open bill's total are exact. It syncs to your other devices.
- With the closing day said, a card whose bank marks no purchase as pending also gets its
  open bill: everything bought from the day the bill opened to the day before it closes.
- A notification the day before a card's open bill closes (and on the day), with what is on
  it so far. Only when the day is known for sure: yours, or pinned by the card's purchases.
- Devices sync only on the same version, and this one changes the database: update the
  computer and the phone together.

## [0.11.0]

**Month**
- A new page: what came in, what went out and what was left, for any of the last 12 months.
  A chart of the year picks the month; each total shows the change from the month before.
- Where the money went, per category, with how far each is above or below its usual (the
  average of the three months before), and where it came from. Tapping a category opens its
  transactions of that month.
- On the phone it is a tab of its own; Settings moved to a gear at the top of Home.
- The running month says how it compares so far: what had usually gone out by today's day
  (the average of the three months before) and how much more or less went out this time, and
  where the month ends if the rest of it goes as usual.
- A category opens with its summary before its transactions: the year month by month (a tap
  on a bar changes the month) and who the money went to in that month, how many times and
  how much. A tap on a payee searches for them in the list below.

**Home**
- Home opens with what you have: each bank account as a tile with its balance (red when
  negative) and each credit card drawn as a card in its bank's colour, with how much of the
  limit is in use and the bill to pay. The limit comes from the bank on the next sync.
- The card's headline is the open bill, the number the bank's app shows: the purchases the
  bank still marks as pending, whatever their category, with the installments that still
  land on it before it closes. The closed bill, with its due date, and the limit in use
  come under it.
- The card carries its bank's logo, in the card's own colour like the print on a real one:
  Nubank, Itaú, Bradesco, Santander, Banco do Brasil, Caixa, Inter, C6, BTG, XP, Sicredi,
  Banrisul, Original, PicPay, Mercado Pago and PagBank. Other banks keep their name. The
  logos are trademarks of their banks; `apps/desktop/src/assets/banks/README.md` says where
  each file comes from.
- The card says when its open bill closes ("closes in 4 days") and when it should be due.
  Open Finance sends no closing date, so it is read from the card: the day of its past due
  dates, and the line the bank draws between purchases on a closed bill and pending ones. A
  card used every day pins the day; one used rarely gets "closes around", assuming the usual
  week before the due date.
- A tap on the card opens its open bill: the total, each category's share (a tap narrows the
  list to it) and the purchases, to check against the bank's app.
- Then the running month in numbers: what went out and came in so far against what the whole
  month is expected to reach (from the three months before), how much is expected to be left
  over, and the four categories that weighed most (a tap opens each). What has no category
  shows right under it, with the button to file it.
- The spending-by-category card, the spending stat and the next-bill stat are gone: the cards
  above say the same.
- Devices sync only on the same version, and this one changes the database: update the
  computer and the phone together.

**Filing**
- Transactions with no category are filed one payee at a time: Transactions shows how many
  are left, and each step names who was paid, how many times and how much. A tap on a
  category files everything of theirs and teaches the rule for the next ones; Undo takes it
  back. "Uncategorized" on the Month page opens it.
- A learned name keeps its "da" or "de" ("maria da silva", not every Maria) and may be a
  short name with a digit ("c6").

**Fixed**
- A card or an investments account connected through Meu Pluggy showed "MeuPluggy" as its
  bank when it had no bank code of its own. It takes the bank of the accounts in the same
  connection now, on the next sync.
- On the phone, a pending transaction's line was wider than the screen and its category
  picker was cut off.
- Salary moved by portability (a TED from your own document, "TedSalary") was filed as a
  transfer between your accounts, so it never showed as income. It is Salary now, also for
  the months already imported.
- Interest on equity ("JUROS S/ CAPITAL") was filed as a fee, or as fuel or a utility bill
  when the company's name matched one. It is investment income. New default rules now also
  re-file what older ones got wrong, except choices made by hand.
- Return of capital and buying or selling crypto at the broker count as investing, and
  payments to the Ministério da Fazenda as taxes.
- Shares counted twice: with a B3 statement imported and the same broker connected by Open
  Finance, each ticker showed in both and the investments total nearly doubled. A ticker the
  connected broker reports now counts there only, for that person; the B3 portfolio keeps
  what the connection doesn't show. Taxes and returns still come from the statement.
- On the phone the screen no longer slides sideways or bounces like a web page: the page
  stays put and only the content scrolls, up and down. Home, Investments and Assistant had
  content wider than the screen; a field no longer zooms the page when tapped.
- Goals and Calendar reopen after the app restarts, like the other pages.

## [0.10.0]

**Budget**
- A tag's limit can be for the total instead of each month: everything ever spent under
  `#trip` against what the trip may cost. Pick "in total" when setting the limit.

**Calendar**
- Money in the bank over the next 30 days: today's balance in checking, savings and cash,
  less what's due and plus the income expected into those accounts. The calendar shows
  where it stands today, the lowest it gets and where it ends, and the balance left at the
  end of each day.
- A warning, on the page and as a notification, when what's due won't be covered: the
  first day the balance falls below zero and how much is missing.
- Dividends paid by the quarter are expected too: a stock still held whose last three
  payments came some three months apart shows the next one, at what the last payment day
  brought. Twice-a-year and yearly payers aren't guessed.
- A loan's installment that leaves the bank by automatic debit is no longer due twice (once
  as the installment, once as a charge that repeats).

**Loans and financing**
- An installment you didn't pay can be said so: it stays owed (in what's still owed and in
  the net worth) and due today on the calendar, the following ones pile up while you're
  behind, and "I paid one" catches up. The bank's fine and late interest aren't guessed.

## [0.9.0]

**Budget**
- A monthly limit for a `#tag`: what the month's spending carrying that tag in its note
  adds up to, whatever the category, against the limit you set. On the Budget page, under
  the categories.
- The same alerts as a category's budget, at 80% and when it is used up.
- Tag budgets sync to the paired devices, which need this version too.

**Calendar**
- Income that repeats is expected again: a salary, a pension or rent received that came in
  monthly at a steady amount shows on the calendar and in the 30 days' expected income, at
  the amount paid last. An advance and the rest of the month are two paydays.
- Found only in money filed as income (not transfers), and dropped once it stops coming.

**Loans and financing**
- Extra payments on a loan: type the amount and the day, choose what it shortens (the term
  or the installments, as the bank asks) and see what it changes before recording it: the
  interest it spares, when the loan ends, the next installment.
- Recorded extra payments redo the schedule, so what is owed, the net worth history and the
  calendar's installments follow. Each can be removed.
- An extra payment counts from the installment date before it, so that month's interest
  can be a few reais off the bank's.
- Extra payments sync to the paired devices, which need this version too.

## [0.8.0]

**Loans and financing**
- On the Accounts page: type a loan from its contract (amount, rate per month or per year,
  installments, first due date, Price or SAC) and see what is still owed, the next
  installment, when it ends and the interest still to pay.
- What is owed comes off the net worth and its history; installments show on the calendar.
  It assumes installments are paid on time (no extra payments yet).
- Loans sync to the paired devices, which need this version too.

**Income tax**
- Options are worked out: bought or written, closed, day-traded or left to expire worthless
  (the writer keeps the premium, the holder loses it). 15% on ordinary trades, 20% on day
  trades, never exempt. An exercised option is flagged: its premium belongs in the price of
  the shares, which you adjust by hand.
- The tax brokers withhold (0.005% of a day's sales over R$ 20,000, 1% of day-trade gains)
  is estimated from the sales and taken off the DARF; what a month doesn't use carries to
  the next ones of the year. B3 statements don't show it, so check it against the notes.
- A DARF to pay shows on the calendar on its due date and, with notifications on, you are
  told five days before. Mark it as paid (on the Investments page or in the year's table)
  and it stops being asked for; the mark syncs to the paired devices.
- Brokerage notes in PDF (the SINACOR layout most brokers use) are imported with the same
  button as the B3 statements. A day's fees go into the cost of what was bought and come
  off what a sale brought, and the tax the note says was withheld replaces the estimate
  (R$ 1 or less is printed but not collected, so it doesn't count). A note whose numbers
  don't add up to its net amount is refused instead of guessed; password-protected PDFs
  and futures (BM&F) notes aren't read. Notes sync to the paired devices. The year's notes
  are listed in the income tax section, each with a remove button; importing the PDF again
  brings a removed note back.
- Still out: futures, forwards and gold.

**Starting with investments**
- The welcome screen has a fourth way in: import the B3 statements with no bank connected,
  and land on Investments.
- The Investments page opens with the DARF to pay (or that there is none) and a shortcut
  to the income tax section.

**Tags**
- Write `#tags` in a transaction's note (`#trip`, `#new-house`) to group spending by project.
  The tags in use show above the transactions; one click lists that tag's transactions with
  what went out and came in. Searching `#trip` now matches that tag exactly.

## [0.7.0]

**Goals**
- A Goals page (and a card on Home): save for something with a target and maybe a date, or
  build an emergency fund sized as months of your average spending (last 3 months).
- A goal is filled by the accounts you tick, or by an amount you type. With a date, it says
  how much to save a month; with accounts, their recent growth says when you get there.
- Goals sync to the paired devices, which need this version too.

**Calendar**
- A Calendar page (and "Coming up" on Home): card bills, charges that repeat and investment
  income paid every month, over the next 30 days, with what goes out and what comes in.
  Charges on a card show but aren't added twice (the bill has them); income is a guess from
  the last payments. Salary isn't predicted yet.

**Income tax**
- "For the tax program": each B3 asset's fields the way the return asks for them (group and
  code, the issuer's CNPJ and name from the CVM's lists, a description ready to paste, the cost
  on 31 Dec of both years) and each income line with its form and code, with a copy button on
  every field and a CSV export. ETF codes are left to check in the program; the guides disagree.

**Tesouro Direto**
- Bonds in B3 statements (Tesouro Selic, Prefixado, IPCA+, with or without semiannual interest)
  are valued at the Treasury's daily price, from its public file, instead of at cost; past
  month-ends too, so returns include them. Renda+ and Educa+ still show at cost. On the tax
  sheet they go in group 04, code 02.

**Crypto**
- A Crypto card on Investments: type each coin, how many you have (as many decimals as it
  needs) and what it's worth, per person. It counts in the portfolio and net worth. No price
  is fetched from anywhere; crypto ETFs on B3 keep their exchange prices.

**Sync away from home**
- An optional relay (`jabuti-relay`, in `crates/relay`) you run on your own server lets the
  phone sync with the computer from anywhere. The computer waits there and the phone dials
  in; the sync's Noise session runs end to end through it, so it sees only ciphertext. Set it
  on the computer under Settings → Phone; phones learn it at their next sync at home.
  Setup in docs/relay.md.

**Web demo**
- Try Jabuti in the browser at https://lgili.github.io/jabuti/demo/: the app's own screens
  over the demo data, answered from a file the Rust code dumps (`dump_web_demo`). Nothing is
  saved there.
- The README opens with a short tour of the app (a GIF of the web demo).
- Updating the screener first downloads a copy the project site rebuilds every night from
  the same public CVM and B3 files (~4 MB instead of ~55 MB); if it is missing or more than
  3 days old, the app downloads the files itself as before. The web demo is rebuilt with it,
  so its dates and screener stay current.

## [0.6.0]

**Name**
- The app now shows as "Jabuti Finanças" (sidebar, window title, About). Its identifier,
  data folder and file names stay the same, so data, updates and paired devices carry on.
- New icon: the jabuti seen from above, its shell a hexagon. On Mac, Windows, Linux,
  Android, iPhone, the sidebar and the site.

**AI assistants**
- One click to use Jabuti from Claude Desktop: **Add to Claude Desktop** (Settings → Your
  data) writes Jabuti into Claude's MCP servers, keeping the rest of its settings and a
  backup of the old file. A file broken by hand is left alone, with what to do.
- The Claude Code command and the JSON for other assistants sit under "Other assistants".

**Updates**
- The version shows next to the name in the sidebar and in a new About section in
  Settings, with "What's new" (the release notes) and "Check for updates": checking, up
  to date, available, downloading with progress, installing.
- After an update, a banner says which version Jabuti was updated to.

**Sync**
- Pairing a phone now brings the Pluggy keys along, both ways, inside the encrypted
  channel: set up the bank on the computer or on the phone, and the other one needn't type
  the Client ID and Secret again. A key a device already has is never overwritten, and a
  device only accepts Pluggy keys this way. Both devices need this version.
- A bank one person connected separately on each device (so its accounts showed twice) is
  now spotted after the next bank sync: Accounts shows a notice with a button that removes
  the repeated connection and its accounts, here and on the paired devices, and deletes the
  link at Pluggy. Only a connection whose accounts are all in the other one is flagged, so
  nothing unique is lost.
- Connecting a bank again for someone who already has banks lists them first: they reach
  every paired device on their own.

**Screener alerts (Mac, Windows, Linux)**
- With notifications on, a stock or FII you hold that gets a red flag (distress, earnings
  quality, debt, vacancy, leverage, a yield spike) is notified once, with the reason.
- After each screener update, a holding whose score fell 25 points or more since the
  update before is notified with the factor that worsened the most.

## [0.5.0]

**Screener (Mac, Windows, Linux)**
- A new Screener page scores every Brazilian stock trading over R$ 1 million a day on
  quality, value, balance sheet, momentum, growth and low volatility, each against the
  companies in its own sector (robust z-scores, as in Quantfólio).
- Open a stock to see why: ROIC, Piotroski, EV/EBIT, FCF yield, Altman Z'', net debt /
  EBITDA, 12-month return and more, each marked better or worse than its peers. Distress
  sends a stock to the bottom; debt above 4× EBITDA costs a point.
- Data comes from the CVM's open data and B3's daily price files (about 55 MB, downloaded
  only when you ask) and stays in a file next to the database; it isn't synced.
- Stocks you hold are marked "In your portfolio".
- More of Quantfólio's engine: interest coverage, shareholder yield (dividends plus
  buybacks) and the Beneish M-Score, which flags accounts that look like inflated earnings.
- High conviction: each score is recomputed over 500 resamples of the list, and a check
  mark shows the stocks whose low end still beats the median.
- Magic Formula: sort by Greenblatt's ranking (earnings yield and return on capital) and
  see how closely it agrees with the multifactor score.
- Tied to your portfolio: the monthly contribution shows each stock's screener score and
  red flags, and the screener suggests up to four stocks you don't hold, from the sectors
  you hold least of (high conviction first, no red flags, at most two per sector).
- Real-estate funds (FIIs): a second tab scores every listed FII trading over R$ 500
  thousand a day against funds of its kind (brick, paper, fund of funds, hybrid), from the
  CVM's monthly reports: price to NAV, 12-month yield over the 10-year NTN-B (Tesouro
  Direto), latest yield against the fund's own history, payout steadiness, NAV change,
  vacancy (CVM quarterly reports), liquidity, holders, leverage and admin fee. Flags for
  vacancy over 15%, leverage over 40% and a yield spike. FII scores also show in the
  contribution plan.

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
