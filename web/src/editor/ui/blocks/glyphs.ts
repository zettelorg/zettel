const SVG = "http://www.w3.org/2000/svg";

/** The strokes of the design's own icons, on a grid of 24. */
const PATHS = {
  chevron: ["m9 6 6 6-6 6"],
  check: ["m5 12.5 4.5 4.5L19 7.5"],
  info: ["M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z", "M12 11v5M12 7.8v.2"],
} as const;

export type GlyphName = keyof typeof PATHS;

/** An icon for a block's own control, drawn without React: a page has thousands of blocks. */
export function glyph(name: GlyphName): SVGSVGElement {
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.classList.add("blk-glyph");
  for (const d of PATHS[name]) {
    const path = document.createElementNS(SVG, "path");
    path.setAttribute("d", d);
    svg.append(path);
  }
  return svg;
}
