import type { Node } from "@tiptap/pm/model";

import { clamp } from "@/lib/clamp";

import type { Shape } from "./record";

export const WIDTH = { min: 10, max: 100, step: 5 };

/** A whole number of percent that a picture may be as wide as. */
export const within = (width: number): number => clamp(Math.round(width), WIDTH.min, WIDTH.max);

/** The width a picture is stored with, in percent of the text. Without one it fills the line. */
export const widthOf = (stored: unknown): number =>
  typeof stored === "number" ? within(stored) : WIDTH.max;

/** How large the block says its picture is, if it was written when the file arrived. */
export function storedShape({ attrs }: Node): Shape | null {
  const width: unknown = attrs["naturalWidth"];
  const height: unknown = attrs["naturalHeight"];
  return typeof width === "number" && typeof height === "number" ? { width, height } : null;
}
