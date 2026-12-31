import type { InviteLifetime } from "@/api/types";

const lifetimes: Record<InviteLifetime, string> = {
  day: "1 day",
  week: "7 days",
  month: "30 days",
};

/** How long an invite's link can work, the shortest first. */
export const lifetimeOrder = ["day", "week", "month"] as const satisfies InviteLifetime[];

/** The same, for the field that chooses it. */
export const lifetimeOptions = lifetimeOrder.map((value) => ({ value, label: lifetimes[value] }));
