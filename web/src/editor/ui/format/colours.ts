import type { BlockColor } from "@/api/types";
import { tagColors } from "@/ui";

/** The names of the colours, as every menu shows them. A colour without a name does not compile. */
const NAMES: Record<BlockColor, string> = {
  grey: "Grey",
  blue: "Blue",
  green: "Green",
  amber: "Amber",
  rose: "Rose",
  violet: "Violet",
};

/** The colours a block and a piece of text can have, in the order of the menus. */
export const COLOURS: readonly BlockColor[] = tagColors;

export const colourName = (color: BlockColor): string => NAMES[color];

/** The colour that a value read from the document is. `null` for anything else. */
export const asColour = (value: unknown): BlockColor | null =>
  COLOURS.find((color) => color === value) ?? null;
