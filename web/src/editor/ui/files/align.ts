import type { Node } from "@tiptap/pm/model";
import { AlignCenter, AlignLeft, AlignRight, type LucideIcon } from "lucide-react";

import type { ImageAlign } from "@/api/types";

/** Where a picture can be, as the buttons on it and the menu of its block offer it. */
export const ALIGNS: readonly { align: ImageAlign; label: string; icon: LucideIcon }[] = [
  { align: "start", label: "Left", icon: AlignLeft },
  { align: "center", label: "Centre", icon: AlignCenter },
  { align: "end", label: "Right", icon: AlignRight },
];

/** Where the picture of a block is. What no version wrote is where the text begins, as on the server. */
export function alignOf({ attrs }: Node): ImageAlign {
  const stored: unknown = attrs["align"];
  return stored === "center" || stored === "end" ? stored : "start";
}

/** What `align` is stored as. Where the text begins is not written. */
export const storedAlign = (align: ImageAlign): ImageAlign | null =>
  align === "start" ? null : align;
