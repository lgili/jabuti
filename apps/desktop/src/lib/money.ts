// Intl formats a numeric string exactly, so a balance never round-trips through a float.
export function formatMoney(amount: string, currency: string): string {
  return new Intl.NumberFormat(undefined, { style: "currency", currency }).format(
    amount as `${number}`,
  );
}

export const isNegative = (amount: string) => amount.trimStart().startsWith("-");
