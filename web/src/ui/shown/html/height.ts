import { clamp } from "@/lib/clamp";

/** The least and the most that the height of a block is stored as, in pixels. */
export const HTML_HEIGHT = { min: 40, max: 2000 } as const;

/** The highest a block becomes by itself. */
export const MOST_BY_ITSELF = 600;

/** Until it has said how high it is, a block that nobody has seen yet is so high. */
export const UNKNOWN = 120;

/** After so many times that a block has grown and shrunk again, it only grows: the page stands still. */
const MOST_TURNS = 6;

export interface Own {
  height: number;
  isGrowing: boolean;
  turns: number;
}

/** The height by itself after what a block has said about it. */
export function follow(own: Own | null, said: number): Own {
  const height = clamp(Math.ceil(said), HTML_HEIGHT.min, MOST_BY_ITSELF);
  if (own === null) return { height, isGrowing: true, turns: 0 };
  if (height === own.height) return own;
  const isGrowing = height > own.height;
  if (!isGrowing && own.turns >= MOST_TURNS) return own;
  return { height, isGrowing, turns: own.turns + (isGrowing === own.isGrowing ? 0 : 1) };
}

/** A height that somebody chose, within what is stored. */
export const within = (height: number): number =>
  clamp(Math.round(height), HTML_HEIGHT.min, HTML_HEIGHT.max);
