import { invoke } from "@tauri-apps/api/core";

// Mirrors the Rust types in crates/core. Money is a decimal string: never parse it to a number.
export type AccountKind = "checking" | "savings" | "credit_card" | "investment" | "cash";

export interface Account {
  id: string;
  name: string;
  institution: string;
  kind: AccountKind;
  currency: string;
  balance: string;
  /** A credit card's total limit, when the bank says it. */
  credit_limit: string | null;
}

export interface Transaction {
  id: string;
  account_id: string;
  date: string;
  description: string;
  amount: string;
  currency: string;
  pending: boolean;
  category_id: string | null;
  /** Card installment as "3/10". */
  installment: string | null;
}

export type CategoryKind = "expense" | "income" | "transfer";

export interface Category {
  id: string;
  name: string;
  kind: CategoryKind;
}

export interface Rule {
  id: string;
  pattern: string;
  category_id: string;
}

/** One category's (or tag's) month: spent and, when budgeted, the limit and what is left. */
export interface BudgetLine {
  category_id: string | null;
  /** Set on the line of a tag budget. */
  tag: string | null;
  currency: string;
  /** Positive decimal string. */
  spent: string;
  limit: string | null;
  /** Negative when over budget. */
  remaining: string | null;
  /** A tag budget for all time: `spent` is not just this month's. */
  whole: boolean;
}

export interface BankConnection {
  id: string;
  owner: string;
  provider: string;
  item_id: string;
  institution: string | null;
  status: string | null;
  consent_expires_at: string | null;
  last_synced_at: number | null;
  last_error: string | null;
}

export interface NetWorthPoint {
  date: string;
  currency: string;
  total: string;
}

export interface Change {
  currency: string;
  /** Window in days; 0 = all history. */
  days: number;
  start: string;
  delta: string;
}

export interface CardBill {
  account_id: string;
  due_date: string;
  total: string;
  minimum: string | null;
}

export type AssetClass =
  | "stock"
  | "reit"
  | "etf"
  | "fixed_income"
  | "treasury"
  | "fund"
  | "pension"
  | "crypto"
  | "other";

export interface B3Outcome {
  added: number;
  known: number;
  skipped: number;
  rejected: string[];
  /** Brokerage notes read, and how many are for days with no trades here yet. */
  notes: number;
  notes_waiting: number;
}

export type TradeKind =
  | "buy"
  | "sell"
  | "dividend"
  | "jcp"
  | "fii_income"
  | "other_income"
  | "transfer"
  | "bonus"
  | "fraction"
  | "split"
  | "reverse_split"
  | "subscription"
  | "other";

export interface TaxYear {
  year: number;
  /** What was held on 31 December, at cost. */
  holdings: { ticker: string; class: AssetClass; quantity: string; cost: string }[];
  income: { ticker: string; kind: TradeKind; total: string }[];
  /** Months of the year with sales: the tax on them, losses carried and the DARF. */
  months: TaxMonth[];
  losses_before: Losses;
  carried_before: string;
}

/** The tax return's own fields: one "Bens e Direitos" entry per asset and the income lines. */
export interface TaxSheet {
  year: number;
  assets: {
    ticker: string;
    class: AssetClass;
    /** null when the code depends on the asset (ETFs): check it in the program. */
    group: string | null;
    code: string | null;
    cnpj: string | null;
    description: string;
    /** Cost on 31 Dec of the year before, and of the year. */
    before: string;
    after: string;
  }[];
  income: {
    ticker: string;
    kind: TradeKind;
    section: "exempt" | "exclusive" | "unknown";
    code: string | null;
    cnpj: string | null;
    payer: string | null;
    total: string;
  }[];
}

export interface Losses {
  ordinary: string;
  day_trade: string;
  fii: string;
}

export interface TaxMonth {
  year: number;
  month: number;
  stock_sales: string;
  exempt: boolean;
  exempt_gain: string;
  ordinary: string;
  day_trade: string;
  fii: string;
  losses: Losses;
  tax: string;
  /** What the brokers withheld this month: an estimate from the sales. */
  withheld: string;
  /** Withheld tax taken off this month's tax. */
  deducted: string;
  /** Withheld tax left for the coming months of the year. */
  credit: string;
  darf: { amount: string; due: string } | null;
  carried: string;
  unknown: string[];
}

export interface ReturnPoint {
  date: string;
  /** Fractions since the first purchase (0.12 = 12%). */
  portfolio: string;
  cdi: string | null;
  ibov: string | null;
}

export interface ReturnWindow {
  key: "ytd" | "12m" | "all";
  from: string;
  portfolio: string;
  cdi: string | null;
  ibov: string | null;
}

export interface InvestmentReport {
  years: number[];
  owners: string[];
  tax: TaxYear | null;
  income: { month: string; total: string }[];
  income_total: string;
  quotes_date: string | null;
  oversold: string[];
  /** The next DARF not yet due and not marked as paid. */
  next_darf: { account_id: string; year: number; month: number; amount: string; due: string } | null;
  /** The view also has trades abroad, which none of these figures count. */
  abroad: boolean;
  /** This month's R$ 20,000 stock exemption: sold so far and what still fits. */
  exemption: { sold: string; limit: string; left: string } | null;
  /** The B3 account in view when it is one person's: what "paid" marks go on. */
  account_id: string | null;
  /** Months ("2026-11") whose DARF was marked as paid. */
  paid: string[];
  /** The brokerage notes of the tax year in view; `waiting`: no trades here on that day yet. */
  notes: { id: string; date: string; fees: string; withheld: string; waiting: boolean }[];
  performance: { points: ReturnPoint[]; windows: ReturnWindow[] } | null;
}

export interface PlanLine {
  ticker: string;
  value: string;
  /** Fractions: "0.25" = 25%. */
  weight: string;
  target: string;
  price: string | null;
  quantity: string;
  buy: string;
  weight_after: string;
}

export interface ContributionPlan {
  lines: PlanLine[];
  invested: string;
  leftover: string;
}

export interface Holding {
  id: string;
  account_id: string;
  name: string;
  code: string | null;
  class: AssetClass;
  quantity: string | null;
  value: string;
  cost: string | null;
  currency: string;
  due_date: string | null;
  /** value - cost, computed in Rust; null when the cost is unknown. */
  gain: string | null;
}

export interface ClassTotal {
  class: AssetClass;
  currency: string;
  value: string;
}

export interface TransactionRow extends Transaction {
  note: string | null;
  needs_review: boolean;
}

export interface TransactionFilter {
  /** A person, "shared", or the whole household when absent. */
  owner?: string;
  query?: string;
  account_id?: string;
  /** A category id, or "none" for uncategorized. */
  category?: string;
  review?: boolean;
  /** "YYYY-MM": only that month. */
  month?: string;
  /** With `account_id` of a card: only what is on its open bill. */
  open_bill?: boolean;
}

export interface TransactionPage {
  rows: TransactionRow[];
  total: number;
  to_review: number;
  /** What all the matches add up to, per currency (summed in Rust). */
  sums: { currency: string; spent: string; received: string }[];
  /** Every #tag in this view's notes, most used first. */
  tags: { tag: string; count: number }[];
  /** The whole open bill of a card, when the view is one: its total and each category's. */
  bill: { total: string; categories: { category_id: string | null; amount: string }[] } | null;
}

/** Uncategorized transactions that one rule would file together. */
export interface Unfiled {
  /** The rule that files them all; null for a lone transaction with no name to learn from. */
  pattern: string | null;
  description: string;
  ids: string[];
  currency: string;
  spent: string;
  received: string;
  first: string;
  last: string;
}

export interface RuleOffer {
  pattern: string;
  /** Past transactions the rule would file or re-file. */
  changes: number;
}

export interface BackupInfo {
  /** Date of the newest copy (YYYY-MM-DD). */
  last: string | null;
  kept: number;
}

export type AiLevel = "off" | "summaries" | "details";

export interface AiAccess {
  level: AiLevel;
  /** The executable an MCP client runs (with --mcp). */
  command: string;
  /** Claude Desktop on this computer: not installed, installed without Jabuti, or set up. */
  claude: "absent" | "missing" | "added";
}

export type AiProvider = "anthropic" | "ollama";

export interface AiChat {
  provider: AiProvider;
  model: string;
  has_key: boolean;
  access: AiLevel;
}

export type ScreenerFactor =
  | "quality"
  | "value"
  | "risk"
  | "momentum"
  | "growth"
  | "low_risk"
  // real-estate funds
  | "valuation"
  | "income_quality"
  | "liquidity"
  | "leverage_mgmt";

export interface ScreenerRow {
  cnpj: string;
  name: string;
  sector: string;
  ticker: string;
  tickers: string[];
  price: number;
  price_date: string;
  market_cap: number;
  traded_avg: number;
  /** End of the fiscal year of the filing used, and when the CVM received it. */
  period_end: string;
  received: string;
  score: number;
  /** 10th-90th percentile of the score when the list is resampled. */
  score_low: number;
  score_high: number;
  /** Even the low end of the band beats the median score. */
  conviction: boolean;
  rank: number;
  /** Greenblatt's Magic Formula rank, null without the numbers it needs. */
  magic_rank: number | null;
  /** 0-100: share of the list this company scores above. */
  percentile: number;
  factors: { key: ScreenerFactor; weight: number; z: number }[];
  /** Ratios as fractions; `z` oriented so higher is better, null when there was no data. */
  metrics: { key: string; factor: ScreenerFactor; value: number | null; z: number | null }[];
  flags: {
    key: "distress" | "manipulation" | "over_leverage" | "high_leverage" | "high_vacancy" | "dy_trap";
    severity: "veto" | "penalty" | "warning";
  }[];
}

export interface Screen {
  fetched: string | null;
  rows: ScreenerRow[];
  /** Spearman correlation between the score's ranking and the Magic Formula's. */
  magic_agreement: number | null;
  /** Tickers not held that would spread the portfolio, best first. */
  ideas: string[];
  /** Real-estate funds (FIIs), scored against funds of the same kind (`sector`). */
  funds: ScreenerRow[];
  fund_ideas: string[];
  /** The 10-year NTN-B real yield fund yields are compared with; null if it didn't download. */
  real_rate: number | null;
}

/** A change the assistant suggested; the app applies it only when the user taps Apply. */
export type AiProposal =
  | { kind: "budget"; category_id: string; category: string; currency: string; amount: string; previous: string | null }
  | { kind: "rule"; category_id: string; category: string; pattern: string };

/** A Messages API turn; the app sends the whole conversation back on every question. */
export interface AiMessage {
  role: "user" | "assistant";
  content: string | ({ type: string } & Record<string, unknown>)[];
}

export interface Flow {
  category_id: string | null;
  amount: string;
}

export interface MonthFlows {
  currency: string;
  income: Flow[];
  spending: Flow[];
  saved: string;
  from_savings: string;
}

/** One spending category in a month, against its average over the three months before. */
export interface CategoryLine {
  category_id: string | null;
  amount: string;
  usual: string | null;
  /** `amount - usual`: positive when this month took more. */
  over: string | null;
}

export interface YearSummary {
  months: number;
  income: string;
  spending: string;
  left: string;
  categories: { category_id: string | null; amount: string; monthly: string }[];
}

export interface PersonMonths {
  owner: string | null;
  months: { month: string; income: string; spending: string }[];
}

export interface MonthSummary {
  /** First day of the month. */
  month: string;
  income: string;
  spending: string;
  /** Negative when more went out than came in. */
  left: string;
  /** Against the month before; null when that month has no data. */
  income_change: string | null;
  spending_change: string | null;
  sources: Flow[];
  categories: CategoryLine[];
}

/** A category over the year and inside one month. */
export interface CategoryDetail {
  /** Oldest first; `month` is the first day of each. */
  months: { month: string; amount: string }[];
  /** Who the money went to (or came from) in the chosen month, the largest first. */
  payees: { name: string; pattern: string | null; count: number; amount: string }[];
}

/** The running month by today's day, against the same days of the three months before. */
export interface Pace {
  day: number;
  spent: string;
  usual: string;
  /** `spent - usual`: negative when this month is behind. */
  over: string;
  forecast_income: string;
  forecast_spending: string;
  /** Negative when more would go out than come in. */
  forecast_left: string;
}

export type Fact =
  | { kind: "price_rise"; name: string; from: string; to: string; currency: string }
  | { kind: "pace"; spent: string; last: string; currency: string };

export interface CardOutlook {
  account_id: string;
  /** The last 12 bills, oldest first. */
  bills: CardBill[];
  upcoming: { month: string; total: string }[];
  upcoming_total: string;
  /** What the open cycle adds up to so far; null when the bank doesn't mark it. */
  open_cycle: string | null;
  /** When the open cycle's bill is due, going by the day of the bills before it. */
  next_due: string | null;
  /** The first day whose purchases go to the bill after the open one, when it can be told. */
  closes: string | null;
  /** Whether `closes` is pinned to within a day: by the card's own purchases, or by the user. */
  closes_exact: boolean;
  /** The day of the month the user said the bill closes on. */
  closing_day: number | null;
}

export interface Recurring {
  name: string;
  account_id: string;
  currency: string;
  period: "monthly" | "yearly";
  amount: string;
  /** The charge before the latest, when the price went up. */
  previous_amount: string | null;
  last_date: string;
  next_date: string;
  monthly: string;
}

/** Something to tell the person about today; `key` stays the same while the situation does. */
export type Alert =
  | { kind: "bill"; key: string; account_id: string; due_date: string; total: string }
  | { kind: "bill_closes"; key: string; account_id: string; closes: string; total: string }
  | { kind: "budget"; key: string; category_id: string | null; tag: string | null; whole: boolean; currency: string; spent: string; limit: string; level: number }
  | { kind: "price_rise"; key: string; name: string; currency: string; from: string; to: string }
  | { kind: "darf"; key: string; account_id: string; year: number; month: number; due_date: string; amount: string }
  | { kind: "shortfall"; key: string; currency: string; date: string; balance: string }
  | { kind: "unusual"; key: string; description: string; currency: string; date: string; amount: string; typical: string };

/** Something that changed for a held stock or fund since the screener's previous download. */
export type ScreenerWatch =
  | { kind: "flag"; key: string; ticker: string; name: string; flag: ScreenerRow["flags"][number]["key"] }
  | { kind: "drop"; key: string; ticker: string; name: string; from: number; to: number; factor: ScreenerFactor | null };

/** Totals with every other currency turned into reais at the central bank's rate. */
export type Converted = {
  net_worth: string;
  investments: string;
  rates: { currency: string; rate: string; date: string }[];
};

export interface Dashboard {
  alerts: Alert[];
  /** What the next 30 days will add to them: each alert with the first day it is told. */
  ahead: { on: string; alert: Alert }[];
  /** Banks one person connected twice (once per device, say): the one to keep and the repeat. */
  repeats: { keep: string; extra: string }[];
  flows: MonthFlows | null;
  flows_month: string;
  /** The last 12 months in `currency`, oldest first. */
  months: MonthSummary[];
  pace: Pace | null;
  /** How the rest of the month's expected spending splits: already spoken for, and still a choice. */
  rest: { fixed: string; free: string; per_day: string } | null;
  /** `months` added up, with each category's total and what it takes a month. */
  year: YearSummary | null;
  /** Each person's months (owner null: the shared accounts); empty unless everyone is in view. */
  by_person: PersonMonths[];
  /** The main currency: the one most of the accounts use. */
  currency: string;
  fact: Fact | null;
  /** Account id -> owner; shared accounts are absent. */
  owners: Record<string, string>;
  people: string[];
  cards: CardOutlook[];
  recurring: Recurring[];
  recurring_total: Record<string, string>;
  accounts: Account[];
  hidden_accounts: Account[];
  holdings: Holding[];
  allocation: ClassTotal[];
  investments_total: Record<string, string>;
  /** Everything in reais, when another currency is held and each has a rate. */
  converted: Converted | null;
  bills: CardBill[];
  net_worth: Record<string, string>;
  history: NetWorthPoint[];
  changes: Change[];
  connections: BankConnection[];
  categories: Category[];
  rules: Rule[];
  /** "YYYY-MM-01" of the month `spending` covers. */
  month: string;
  spending: BudgetLine[];
  spending_total: Record<string, string>;
  budget_total: Record<string, string>;
  /** This month's spending under each tag that has a limit. */
  tag_spending: BudgetLine[];
  /** Every #tag in this view's notes. */
  tags: string[];
  /** The household's savings goals, whatever the view. */
  goals: GoalLine[];
  loans: LoanLine[];
  /** Currency -> still owed on loans (already off net_worth and history). */
  debt_total: Record<string, string>;
  /** Currency -> average monthly spending over the last 3 full months. */
  avg_spending: Record<string, string>;
  calendar: CalendarEvent[];
  /** Currency -> money out and in over the same 30 days (card charges left out). */
  calendar_total: Record<string, { out: string; income: string }>;
  calendar_balance: Record<string, BalanceProjection>;
}

export interface Goal {
  id: string;
  name: string;
  currency: string;
  /** Fixed amount; null for an emergency fund (`months` of spending). */
  target: string | null;
  months: number | null;
  /** "YYYY-MM-DD". */
  due: string | null;
  /** Linked accounts; empty = `saved` typed by hand. */
  accounts: string[];
  saved: string;
}

/** A goal as it stands today (all amounts computed in Rust). */
export interface GoalLine {
  goal: Goal;
  target: string;
  saved: string;
  remaining: string;
  monthly_needed: string | null;
  monthly_pace: string | null;
  eta: string | null;
}

export interface Loan {
  id: string;
  name: string;
  owner: string | null;
  currency: string;
  principal: string;
  /** Per month, as a fraction (1.5% = "0.015"). */
  monthly_rate: string;
  months: number;
  first_due: string;
  system: "price" | "sac";
  extras: LoanExtra[];
  /** Behind on it: installments from this number on haven't been paid. */
  unpaid_from: number | null;
}

/** A payment on top of the installments; `effect`: what it shortens. */
export interface LoanExtra {
  id: string;
  date: string;
  amount: string;
  effect: "term" | "installment";
}

/** What an extra payment would change (computed in Rust). */
export interface ExtraEffect {
  saved: { interest: string; months: number };
  /** When the loan ends with it; null: it pays the loan off. */
  last_due: string | null;
  /** The first installment after it, without and with the payment. */
  payment_before: string | null;
  payment: string | null;
}

export interface ExtraInput {
  loan: string;
  date: string;
  /** As typed, e.g. "5.000,00". */
  amount: string;
  effect: "term" | "installment";
}

export interface Installment {
  number: number;
  due: string;
  payment: string;
  interest: string;
  amortization: string;
  balance: string;
}

/** A loan as it stands today (all amounts computed in Rust). */
export interface LoanLine {
  loan: Loan;
  schedule: Installment[];
  paid: number;
  balance: string;
  next: Installment | null;
  interest_paid: string;
  interest_left: string;
  yearly_rate: string;
  last_due: string;
  /** What the extra payments spare, against the contract paid as written. */
  saved_interest: string;
  saved_months: number;
  /** Installments due and not paid, what they add up to and since when. */
  overdue: number;
  overdue_amount: string;
  overdue_since: string | null;
}

export interface LoanInput {
  id: string | null;
  name: string;
  owner: string | null;
  currency: string;
  principal: string;
  /** Percent as typed. */
  rate: string;
  yearly: boolean;
  months: number;
  first_due: string;
  system: "price" | "sac";
}

export interface GoalInput {
  id: string | null;
  name: string;
  currency: string;
  target: string | null;
  months: number | null;
  due: string | null;
  accounts: string[];
  saved: string | null;
}

/** The checking, savings and cash balance over the calendar's days, in one currency. */
export interface BalanceProjection {
  start: string;
  end: string;
  lowest: string;
  lowest_date: string;
  /** The first day it's below zero. */
  negative_from: string | null;
  /** Date -> what's left at the end of each day that has an event. */
  days: Record<string, string>;
}

/** Something due or expected in the next 30 days. */
export interface CalendarEvent {
  date: string;
  kind: "bill" | "recurring" | "income" | "installment" | "tax";
  name: string;
  account_id: string;
  currency: string;
  /** Signed: money out is negative. */
  amount: string;
  /** Charged to a card: paid with the bill, so not in the totals. */
  on_card: boolean;
  /** Guessed from past payments. */
  estimated: boolean;
}

export interface SyncOutcome {
  owner: string;
  institution: string | null;
  accounts: number;
  transactions: number;
  skipped: number;
  investments: number;
  /** Why there are no investments: "INV_001"…, "not_collected", "http_403", "unreadable". */
  investments_issue: string | null;
  error: string | null;
}

export interface ImportOutcome {
  accounts: string[];
  transactions: number;
  categorized: number;
  skipped: number;
}

export interface CsvTarget {
  /** null = new account named after the file. */
  account_id: string | null;
  positive_is_spending: boolean;
}

export interface ConnectStart {
  token: string;
  connector_id: number | null;
}

export interface SyncPeer {
  device_id: string;
  name: string;
  last_sync: number | null;
}

export interface SyncInvite {
  /** The text inside the QR code; it is the key, so it is shown only on this screen. */
  code: string;
  svg: string;
}

export interface SyncRelay {
  /** `host:port`; null = no relay. */
  addr: string | null;
  connected: boolean;
  error: string | null;
}

export interface SyncReport {
  peer: string;
  received: number;
  sent: number;
}

export const api = {
  syncInvite: () => invoke<SyncInvite>("sync_invite"),
  syncDevices: () => invoke<SyncPeer[]>("sync_devices"),
  unpairDevice: (deviceId: string) => invoke<void>("unpair_device", { deviceId }),
  pairWithMac: (code: string) => invoke<SyncReport>("pair_with_mac", { code }),
  /** null when this device is not paired with a computer or server it dials. */
  syncWithMac: () => invoke<SyncReport | null>("sync_with_mac"),
  /** Whether a Tiingo key (prices of US assets) is kept on this device. */
  abroadQuotes: () => invoke<{ has_key: boolean }>("abroad_quotes"),
  /** Checked with Tiingo before it is kept; "" removes it. */
  setAbroadKey: (key: string) => invoke<void>("set_abroad_key", { key }),
  /** The name of the computer or server this device dials, if any. */
  syncServer: () => invoke<string | null>("sync_server"),
  syncRelay: () => invoke<SyncRelay>("sync_relay"),
  /** `host` or `host:port`; "" removes it. */
  setSyncRelay: (addr: string) => invoke<void>("set_sync_relay", { addr }),
  /** `owner`: a person, "shared", or null for the whole household. */
  aiAccess: () => invoke<AiAccess>("ai_access"),
  setAiAccess: (level: AiLevel) => invoke<void>("set_ai_access", { level }),
  addToClaudeDesktop: () => invoke<void>("add_to_claude_desktop"),
  aiChat: () => invoke<AiChat>("ai_chat"),
  /** `key`: null keeps the saved one, "" removes it. */
  setAiChat: (provider: AiProvider, model: string, key: string | null) =>
    invoke<void>("set_ai_chat", { provider, model, key }),
  aiAsk: (messages: AiMessage[]) => invoke<AiMessage[]>("ai_ask", { messages }),
  screener: (refresh = false) => invoke<Screen>("screener", { refresh }),
  screenerAlerts: () => invoke<ScreenerWatch[]>("screener_alerts"),
  dashboard: (owner: string | null = null) => invoke<Dashboard>("dashboard", { owner }),
  setAccountOwner: (id: string, owner: string | null) => invoke<void>("set_account_owner", { id, owner }),
  loadDemoData: () => invoke<void>("load_demo_data"),
  addConnection: (owner: string, itemId: string) => invoke<void>("add_connection", { owner, itemId }),
  /** True when Pluggy confirmed the link is gone too. */
  removeConnection: (id: string) => invoke<boolean>("remove_connection", { id }),
  setCardClosingDay: (id: string, day: number | null) => invoke<void>("set_card_closing_day", { id, day }),
  setAccountPrefs: (id: string, name: string | null, hidden: boolean) =>
    invoke<void>("set_account_prefs", { id, name, hidden }),
  hasPluggyCredentials: (owner: string) => invoke<boolean>("has_pluggy_credentials", { owner }),
  savePluggyCredentials: (owner: string, clientId: string, clientSecret: string) =>
    invoke<void>("save_pluggy_credentials", { owner, clientId, clientSecret }),
  pluggyItemStatus: (owner: string, itemId: string) => invoke<string | null>("pluggy_item_status", { owner, itemId }),
  pluggyConnectStart: (owner: string, itemId: string | null) =>
    invoke<ConnectStart>("pluggy_connect_start", { owner, itemId }),
  /** `staleOnly`: skip connections synced in the last few hours (the launch-time sync). */
  syncAll: (staleOnly = false) => invoke<SyncOutcome[]>("sync_all", { staleOnly }),
  setCategory: (transactionId: string, categoryId: string | null) =>
    invoke<void>("set_category", { transactionId, categoryId }),
  addRule: (pattern: string, categoryId: string, applyToPast = false) =>
    invoke<number>("add_rule", { pattern, categoryId, applyToPast }),
  searchTransactions: (filter: TransactionFilter) => invoke<TransactionPage>("search_transactions", { filter }),
  categoryDetail: (owner: string | null, category: string, month: string) =>
    invoke<CategoryDetail>("category_detail", { owner, category, month }),
  unfiled: (owner: string | null) => invoke<Unfiled[]>("unfiled", { owner }),
  confirmCategory: (transactionId: string) => invoke<void>("confirm_category", { transactionId }),
  setNote: (transactionId: string, note: string | null) => invoke<void>("set_note", { transactionId, note }),
  previewRule: (description: string, pattern: string | null, categoryId: string) =>
    invoke<RuleOffer | null>("preview_rule", { description, pattern, categoryId }),
  deleteRule: (id: string) => invoke<void>("delete_rule", { id }),
  undoRule: (pattern: string, categoryId: string) => invoke<void>("undo_rule", { pattern, categoryId }),
  backupInfo: () => invoke<BackupInfo>("backup_info"),
  openBackups: () => invoke<void>("open_backups"),
  exportData: (format: "csv" | "json") => invoke<string>("export_data", { format }),
  importB3: (owner: string | null, files: { name: string; bytes: number[] }[]) =>
    invoke<B3Outcome>("import_b3", { owner, files }),
  refreshQuotes: (force: boolean) => invoke<string | null>("refresh_quotes", { force }),
  investmentReport: (owner: string | null, year: number | null) =>
    invoke<InvestmentReport>("investment_report", { owner, year }),
  setCoin: (owner: string | null, coin: { id: string | null; name: string; quantity: string; value: string }) =>
    invoke<void>("set_coin", { owner, coin }),
  deleteCoin: (id: string) => invoke<void>("delete_coin", { id }),
  taxSheet: (owner: string | null, year: number) => invoke<TaxSheet>("tax_sheet", { owner, year }),
  exportTaxSheet: (owner: string | null, year: number) => invoke<string>("export_tax_sheet", { owner, year }),
  contributionPlan: (owner: string | null, amount: string) =>
    invoke<ContributionPlan>("contribution_plan", { owner, amount }),
  setTargets: (owner: string | null, targets: { ticker: string; weight: string }[]) =>
    invoke<void>("set_targets", { owner, targets }),
  importFile: (fileName: string, bytes: number[], csv: CsvTarget | null) =>
    invoke<ImportOutcome>("import_file", { fileName, bytes, csv }),
  setBudget: (categoryId: string, currency: string, amount: string) =>
    invoke<void>("set_budget", { categoryId, currency, amount }),
  deleteBudget: (categoryId: string, currency: string) => invoke<void>("delete_budget", { categoryId, currency }),
  setTagBudget: (tag: string, currency: string, amount: string, whole: boolean) =>
    invoke<void>("set_tag_budget", { tag, currency, amount, whole }),
  deleteTagBudget: (tag: string, currency: string) => invoke<void>("delete_tag_budget", { tag, currency }),
  setGoal: (goal: GoalInput) => invoke<void>("set_goal", { goal }),
  deleteGoal: (id: string) => invoke<void>("delete_goal", { id }),
  setLoan: (loan: LoanInput) => invoke<void>("set_loan", { loan }),
  setDarfPaid: (accountId: string, year: number, month: number, paid: boolean) =>
    invoke<void>("set_darf_paid", { accountId, year, month, paid }),
  deleteLoan: (id: string) => invoke<void>("delete_loan", { id }),
  previewLoanExtra: (extra: ExtraInput) => invoke<ExtraEffect>("preview_loan_extra", { extra }),
  addLoanExtra: (extra: ExtraInput) => invoke<void>("add_loan_extra", { extra }),
  deleteLoanExtra: (id: string) => invoke<void>("delete_loan_extra", { id }),
  /** An installment missed (`paid: false`: the last one due) or one caught up with. */
  markLoanInstallment: (id: string, paid: boolean) => invoke<void>("mark_loan_installment", { id, paid }),
  deleteBrokerNote: (id: string) => invoke<void>("delete_broker_note", { id }),
};
