import { cx } from "./cx";

export type SkeletonShape = "text" | "block" | "circle";

const shapes: Record<SkeletonShape, string> = {
  text: "h-[0.8em] rounded-xs",
  block: "rounded-md",
  circle: "rounded-full",
};

export interface SkeletonProps {
  shape?: SkeletonShape;
  /** Width and height, as classes: `"h-7 w-40"`. */
  className?: string;
}

/**
 * A placeholder for content that is loading. It stays invisible for 150 ms, so a fast response
 * never flashes one. It says nothing to screen readers: put `aria-busy` on the region it sits in.
 */
export function Skeleton({ shape = "text", className }: SkeletonProps) {
  return (
    <span
      aria-hidden="true"
      className={cx("block animate-skeleton bg-pressed", shapes[shape], className)}
    />
  );
}
