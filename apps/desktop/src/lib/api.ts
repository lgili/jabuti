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

export interface Dashboard {
  accounts: Account[];
  net_worth: Record<string, string>;
}

export const api = {
  dashboard: () => invoke<Dashboard>("dashboard"),
  loadDemoData: () => invoke<void>("load_demo_data"),
};
