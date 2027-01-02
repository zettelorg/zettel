import type { ResolvedTheme } from "../../theme";

import type { Told } from "../worker/turns";

import { drawer } from "./drawer";
import { inert } from "./inert";
import type { Mistake } from "./mistake";
import type { Answer, Raw } from "./protocol";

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

/** What comes of a source: its picture, or the reason why there is none. */
export type Drawn = { is: "drawn"; drawing: Drawing } | { is: "mistaken"; mistake: Mistake };

/** The picture of the library as one that stands for itself. */
function finished(source: string, { svg, width, height, kind }: Raw): Drawn {
  try {
    // Alone, a picture that is as wide as what it stands in has no size.
    const sized = inert(svg).replace('width="100%"', `width="${width}" height="${height}"`);
    return { is: "drawn", drawing: { svg: sized, width, height, name: nameOf(source, kind) } };
  } catch {
    return { is: "mistaken", mistake: { is: "lost" } };
  }
}

/** What the page shows for what the door to the worker tells. */
function shown(source: string, told: Told<Answer>): Drawn {
  if (told.is !== "done") return { is: "mistaken", mistake: { is: told.is } };
  return told.done.is === "drawn" ? finished(source, told.done.raw) : told.done;
}

export interface Asked {
  drawn: Promise<Drawn>;
  /** Takes the question back, if the source still waits its turn. */
  drop: () => void;
}

/**
 * Asks for the picture of a source. The page gives the source and its colours away and gets the
 * picture back: the library is not on this thread, so no source can keep it.
 */
export function draw(source: string, theme: ResolvedTheme): Asked {
  const { answer, drop } = drawer.ask({ source, variables: themeVariables(theme) });
  return { drawn: answer.then((told) => shown(source, told)), drop };
}

/** Lets a source that took too long be drawn once more, for somebody who has asked for that. */
export const tryAgain = (source: string): void => drawer.forgive({ source, variables: {} });

/**
 * The address of the picture. Only as an image is it ever shown: there nothing in it runs, loads or
 * leads anywhere, whatever the source has smuggled into it. What is copied is the same picture, out
 * of which `inert.ts` has taken what it knows of that runs or leads away.
 */
export const addressOf = ({ svg }: Drawing): string =>
  `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
