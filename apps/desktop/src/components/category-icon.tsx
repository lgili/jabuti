import {
  ArrowLeftRight,
  Briefcase,
  Car,
  CircleHelp,
  Coins,
  CreditCard,
  GraduationCap,
  HeartPulse,
  House,
  Landmark,
  type LucideIcon,
  PiggyBank,
  Plane,
  Repeat,
  Shapes,
  ShoppingBag,
  ShoppingCart,
  Ticket,
  TrendingUp,
  UtensilsCrossed,
  Zap,
} from "lucide-react";

import type { Category } from "@/lib/api";
import { cn } from "@/lib/utils";

// Keyed by the default categories' English names; renamed or new ones get the generic shape.
const ICONS: Record<string, LucideIcon> = {
  Groceries: ShoppingCart,
  "Restaurants & delivery": UtensilsCrossed,
  Transport: Car,
  Housing: House,
  "Bills & utilities": Zap,
  Health: HeartPulse,
  Education: GraduationCap,
  Shopping: ShoppingBag,
  Leisure: Ticket,
  Subscriptions: Repeat,
  Travel: Plane,
  "Taxes & fees": Landmark,
  Salary: Briefcase,
  "Investment income": TrendingUp,
  "Other income": Coins,
  Transfers: ArrowLeftRight,
  "Card payment": CreditCard,
  Investments: PiggyBank,
};

/** A round category badge; the icon (not only the tint) tells the kinds apart. */
export function CategoryIcon({ category, className }: { category?: Category; className?: string }) {
  const Icon = category ? (ICONS[category.name] ?? Shapes) : CircleHelp;
  const tone = !category
    ? "bg-amber-500/12 text-amber-700 dark:text-amber-400"
    : category.kind === "income"
      ? "bg-positive/12 text-positive"
      : category.kind === "transfer"
        ? "bg-sky-500/12 text-sky-700 dark:text-sky-400"
        : "bg-muted text-foreground/70";
  return (
    <span className={cn("flex size-9 shrink-0 items-center justify-center rounded-full", tone, className)}>
      <Icon className="size-4" aria-hidden />
    </span>
  );
}
