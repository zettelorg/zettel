import { CircleAlert, CircleCheck, Info, TriangleAlert, type LucideIcon } from "lucide-react";

/** How a state is shown wherever one is: callouts, toasts, form errors, badges. */
export type StatusTone = "neutral" | "ok" | "warn" | "danger";

export const statusTones: Record<StatusTone, { icon: LucideIcon; fill: string; ink: string }> = {
  neutral: { icon: Info, fill: "bg-sunken", ink: "text-ink-muted" },
  ok: { icon: CircleCheck, fill: "bg-ok-soft", ink: "text-ok" },
  warn: { icon: TriangleAlert, fill: "bg-warn-soft", ink: "text-warn" },
  danger: { icon: CircleAlert, fill: "bg-danger-soft", ink: "text-danger" },
};
