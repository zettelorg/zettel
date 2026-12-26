import type { BlockColor } from "@/api/types";

/** What other programs call their colours and their kinds of note, and the colour of ours it is. */
const NAMES: Record<string, BlockColor> = {
  gray: "grey",
  grey: "grey",
  brown: "amber",
  orange: "amber",
  yellow: "amber",
  green: "green",
  teal: "green",
  blue: "blue",
  purple: "violet",
  violet: "violet",
  pink: "rose",
  red: "rose",
  // The alerts of GitHub and the admonitions of Trilium, as the Markdown of a page writes them.
  note: "blue",
  tip: "green",
  important: "violet",
  warning: "amber",
  caution: "rose",
};

/** The colour a class name stands for: "highlight-blue_background", "markdown-alert-warning", "tip". */
export function colourIn(className: string): BlockColor | null {
  for (const word of className.toLowerCase().split(/[^a-z]+/u)) {
    const colour = NAMES[word];
    if (colour) return colour;
  }
  return null;
}
