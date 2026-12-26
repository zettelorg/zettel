import { cx } from "./cx";

export type SpinnerSize = "sm" | "md" | "lg";

const sizes: Record<SpinnerSize, string> = { sm: "size-3.5", md: "size-4", lg: "size-6" };

export interface SpinnerProps {
  size?: SpinnerSize;
  /** What is loading. Pass `null` when text beside the spinner already says so. */
  label?: string | null;
  className?: string;
}

export function Spinner({ size = "md", label = "Loading", className }: SpinnerProps) {
  const ring = (
    <svg
      viewBox="0 0 16 16"
      fill="none"
      aria-hidden="true"
      className={cx("animate-spin", sizes[size], label === null && className)}
    >
      <circle cx="8" cy="8" r="6.25" stroke="currentColor" strokeWidth="1.75" opacity="0.25" />
      <path d="M14.25 8a6.25 6.25 0 0 0-6.25-6.25" stroke="currentColor" strokeWidth="1.75" />
    </svg>
  );
  if (label === null) return ring;
  return (
    <span role="status" aria-label={label} className={cx("inline-flex", className)}>
      {ring}
    </span>
  );
}
