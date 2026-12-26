import type { InviteLifetime } from "@/api/types";

const lifetimes: Record<InviteLifetime, string> = {
  day: "1 day",
  week: "7 days",
  month: "30 days",
};

/** How long an invite's link can work, for the field that chooses it. */
export const lifetimeOptions = (["day", "week", "month"] as const satisfies InviteLifetime[]).map(
  (value) => ({ value, label: lifetimes[value] }),
);
