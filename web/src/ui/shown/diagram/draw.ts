import type { ResolvedTheme } from "../../theme";

import { inert } from "./inert";
import { load } from "./library";

/** A diagram as a picture: a file that stands for itself, without anything it would load. */
export interface Drawing {
  svg: string;
  width: number;
  height: number;
  /** What a screen reader says for it. */
  name: string;
}

/** The colours of the page, by the names that diagrams have for them. */
const COLOURS = {
  background: "--canvas",
  primaryColor: "--accent-soft",
  primaryBorderColor: "--accent-text",
  primaryTextColor: "--ink",
  secondaryColor: "--tag-green-bg",
  secondaryTextColor: "--ink",
  tertiaryColor: "--sunken",
  tertiaryTextColor: "--ink",
  lineColor: "--ink-muted",
  textColor: "--ink",
  edgeLabelBackground: "--canvas",
  noteBkgColor: "--tag-amber-bg",
  noteTextColor: "--ink",
} as const;

function themeVariables(theme: ResolvedTheme): Record<string, string | boolean> {
  const style = getComputedStyle(document.documentElement);
  const colours = Object.entries(COLOURS).map(([name, token]): [string, string] => [
    name,
    style.getPropertyValue(token).trim(),
  ]);
  return {
    darkMode: theme === "dark",
    ...Object.fromEntries(colours.filter(([, value]) => value !== "")),
  };
}

const TITLE = /^[ \t]*accTitle[ \t]*:(.+)$/m;

/** The title that a diagram gives itself for whoever cannot see it, or its kind. */
const nameOf = (source: string, kind: string): string =>
  TITLE.exec(source)?.[1]?.trim() ?? `Diagram (${kind.replace(/-v\d+$/, "")})`;

/** Draws a source. Fails with what `mistakeOf` puts into words. */
export async function draw(source: string, theme: ResolvedTheme): Promise<Drawing> {
  const { default: mermaid } = await load();
  const config = {
    securityLevel: "strict",
    theme: "base",
    themeVariables: themeVariables(theme),
    // The colours themselves, for a picture that stands outside of the page.
    output: { cssVariables: false },
  } as const;
  const drawn = await mermaid.render("diagram", source, { config });
  const { width, height, diagramType } = drawn;
  // Alone, a picture that is as wide as what it stands in has no size.
  const svg = inert(drawn.svg).replace('width="100%"', `width="${width}" height="${height}"`);
  return { svg, width, height, name: nameOf(source, diagramType) };
}

/**
 * The address of the picture. Only as an image is it ever shown: there nothing in it runs, loads or
 * leads anywhere, whatever the source has smuggled into it. What is copied is the same picture, which
 * names no other site (`inert.ts`).
 */
export const addressOf = ({ svg }: Drawing): string =>
  `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
