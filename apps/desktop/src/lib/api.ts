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
}

export interface Transaction {
  id: string;
  account_id: string;
  date: string;
  description: string;
  amount: string;
  currency: string;
  pending: boolean;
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

export interface Dashboard {
  accounts: Account[];
  net_worth: Record<string, string>;
  transactions: Transaction[];
  connections: BankConnection[];
}

export interface SyncOutcome {
  owner: string;
  institution: string | null;
  accounts: number;
  transactions: number;
  skipped: number;
  error: string | null;
}

export interface NewConnection {
  owner: string;
  itemId: string;
  clientId?: string;
  clientSecret?: string;
}

export const api = {
  dashboard: () => invoke<Dashboard>("dashboard"),
  loadDemoData: () => invoke<void>("load_demo_data"),
  addConnection: (c: NewConnection) => invoke<void>("add_connection", { ...c }),
  syncAll: () => invoke<SyncOutcome[]>("sync_all"),
};
