import { X } from "lucide-react";
import type { ReactNode, Ref } from "react";

import { cx } from "./cx";
import { Icon } from "./Icon";

/** The tag palette. Each colour is a fill and an ink that pass AA together in both themes. */
export type TagColor = "grey" | "blue" | "green" | "amber" | "rose" | "violet";

export const tagColors = [
  "grey",
  "blue",
  "green",
  "amber",
  "rose",
  "violet",
] as const satisfies readonly TagColor[];

/** The fill of each colour, for whatever is drawn in the colours of tags: a chip, a callout. */
export const tagFills: Record<TagColor, string> = {
  grey: "bg-tag-grey-bg",
  blue: "bg-tag-blue-bg",
  green: "bg-tag-green-bg",
  amber: "bg-tag-amber-bg",
  rose: "bg-tag-rose-bg",
  violet: "bg-tag-violet-bg",
};

/** The ink that passes AA on that fill. */
export const tagInks: Record<TagColor, string> = {
  grey: "text-tag-grey-ink",
  blue: "text-tag-blue-ink",
  green: "text-tag-green-ink",
  amber: "text-tag-amber-ink",
  rose: "text-tag-rose-ink",
  violet: "text-tag-violet-ink",
};

/** A tag that can be removed has a button, and the button says which tag it removes. */
type TagRemoval =
  | { onRemove?: undefined; removeLabel?: undefined }
  | {
      onRemove: () => void;
      /** Names the tag too, as the button is read alone: "Remove tag Sync". */
      removeLabel: string;
    };

export type TagProps = TagRemoval & {
  color?: TagColor;
  /** Shows a dot before the text, for a status such as "In review". */
  dot?: boolean;
  className?: string;
  children: ReactNode;
  ref?: Ref<HTMLSpanElement>;
};

export function Tag({
  color = "grey",
  dot = false,
  onRemove,
  removeLabel,
  className,
  children,
  ref,
}: TagProps) {
  return (
    <span
      ref={ref}
      className={cx(
        "inline-flex h-5 max-w-full items-center gap-1.5 rounded-full px-2 text-xs leading-none font-medium whitespace-nowrap",
        tagFills[color],
        tagInks[color],
        onRemove && "pr-0.5",
        className,
      )}
    >
      {dot && <span aria-hidden="true" className="size-1.5 shrink-0 rounded-full bg-current" />}
      <span className="truncate">{children}</span>
      {onRemove && (
        <button
          type="button"
          aria-label={removeLabel}
          onClick={onRemove}
          className="relative grid size-4 shrink-0 place-items-center rounded-full outline-offset-0 after:absolute after:-inset-1.5 hover:bg-pressed"
        >
          <Icon icon={X} size="xs" />
        </button>
      )}
    </span>
  );
}
