import { Avatar as BaseAvatar } from "@base-ui/react/avatar";
import type { Ref } from "react";

import { cx } from "./cx";

export type AvatarSize = "xs" | "sm" | "md" | "lg";
/** `ink` is the signed-in user; the cursor tones match a collaborator's cursor colour. */
export type AvatarTone =
  | "neutral"
  | "ink"
  | "cursor-1"
  | "cursor-2"
  | "cursor-3"
  | "cursor-4"
  | "cursor-5"
  | "cursor-6"
  | "cursor-7"
  | "cursor-8";

const sizes: Record<AvatarSize, string> = {
  xs: "size-4.5 text-[0.5938rem]",
  sm: "size-5.5 text-[0.6563rem]",
  md: "size-6.5 text-2xs",
  lg: "size-9 text-sm",
};

const tones: Record<AvatarTone, string> = {
  neutral: "bg-tag-grey-bg text-tag-grey-ink",
  ink: "bg-ink text-canvas",
  "cursor-1": "bg-cursor-1 text-on-cursor",
  "cursor-2": "bg-cursor-2 text-on-cursor",
  "cursor-3": "bg-cursor-3 text-on-cursor",
  "cursor-4": "bg-cursor-4 text-on-cursor",
  "cursor-5": "bg-cursor-5 text-on-cursor",
  "cursor-6": "bg-cursor-6 text-on-cursor",
  "cursor-7": "bg-cursor-7 text-on-cursor",
  "cursor-8": "bg-cursor-8 text-on-cursor",
};

/** Up to two initials: the first letter of the first and of the last word. */
export function initials(name: string): string {
  const words = name.trim().split(/\s+/u).filter(Boolean);
  const first = Array.from(words[0] ?? "")[0] ?? "";
  const last = words.length > 1 ? (Array.from(words.at(-1) ?? "")[0] ?? "") : "";
  return (first + last).toLocaleUpperCase();
}

export interface AvatarProps {
  /** The person's name: the accessible name, and the source of the initials. */
  name: string;
  /** A picture. The initials show while it loads and if it fails. */
  src?: string | undefined;
  size?: AvatarSize;
  tone?: AvatarTone;
  /** Hides the avatar from screen readers, for when the name is printed beside it. */
  decorative?: boolean;
  className?: string | undefined;
  ref?: Ref<HTMLSpanElement>;
}

export function Avatar({
  name,
  src,
  size = "sm",
  tone = "neutral",
  decorative = false,
  className,
  ref,
}: AvatarProps) {
  const naming = decorative ? { "aria-hidden": true } : { role: "img", "aria-label": name };
  return (
    <BaseAvatar.Root
      ref={ref}
      {...naming}
      className={cx(
        "inline-grid shrink-0 place-items-center overflow-hidden rounded-full leading-none font-semibold select-none",
        sizes[size],
        tones[tone],
        className,
      )}
    >
      {src !== undefined && (
        <BaseAvatar.Image src={src} alt="" className="size-full object-cover" />
      )}
      <BaseAvatar.Fallback>{initials(name)}</BaseAvatar.Fallback>
    </BaseAvatar.Root>
  );
}

export interface AvatarGroupProps {
  people: readonly Pick<AvatarProps, "name" | "src" | "tone">[];
  /** How many faces to show before the rest collapse into "+N". */
  max?: number;
  size?: AvatarSize;
  /** Names the group: "Viewing now". The people's names are appended. */
  label: string;
  className?: string;
}

/** Overlapping avatars for the people on a page. Each is ringed in the colour of the canvas. */
export function AvatarGroup({ people, max = 3, size = "sm", label, className }: AvatarGroupProps) {
  const shown = people.slice(0, max);
  const hidden = people.length - shown.length;
  const names = people.map((person) => person.name).join(", ");
  return (
    <span
      role="img"
      aria-label={`${label}: ${names}`}
      className={cx("inline-flex items-center", className)}
    >
      {shown.map((person, index) => (
        <Avatar
          key={`${person.name}-${index}`}
          name={person.name}
          src={person.src}
          tone={person.tone ?? "neutral"}
          size={size}
          decorative
          className={cx("ring-2 ring-canvas", index > 0 && "-ml-0.5")}
        />
      ))}
      {hidden > 0 && (
        <span
          aria-hidden="true"
          className={cx(
            "-ml-0.5 inline-grid shrink-0 place-items-center rounded-full bg-sunken leading-none font-semibold text-ink-muted ring-2 ring-canvas tabular-nums",
            sizes[size],
          )}
        >
          +{hidden}
        </span>
      )}
    </span>
  );
}
