/**
 * Zettel's icon: four notes, linked in the stroke of a Z, the last of them open, on a tile.
 *
 * This is the one drawing. `AppIcon` draws it in the app, and `mise run gen:icons` makes every
 * picture file from it (`web/scripts/icons/`). It has no colours of its own: each shape names its
 * part, and whoever draws it gives the parts the colours of the theme (`paints`).
 */

/** What a shape is of the icon. */
export type Part = "tile" | "links" | "note" | "open";

interface Painted {
  part: Part;
}

/** A square with round corners. */
export interface Box extends Painted {
  kind: "box";
  x: number;
  y: number;
  side: number;
  corner: number;
}

export interface Disc extends Painted {
  kind: "disc";
  cx: number;
  cy: number;
  r: number;
}

/** A line through these points, `width` thick, round where it turns. */
export interface Line extends Painted {
  kind: "line";
  points: readonly (readonly [x: number, y: number])[];
  width: number;
}

export type Shape = Box | Disc | Line;

/** The icon for one range of sizes, on a square of `side`. Later shapes lie on earlier ones. */
export interface Cut {
  side: number;
  shapes: readonly Shape[];
}

/**
 * Which token of the theme paints a part, and how much of it shows. The links are the colour of
 * the notes, thinner: the tile shows through them. The open note is a hole down to the tile.
 */
export const paints = {
  tile: { token: "accent", strength: 1 },
  links: { token: "on-accent", strength: 0.68 },
  note: { token: "on-accent", strength: 1 },
  open: { token: "accent", strength: 1 },
} as const satisfies Record<Part, { token: string; strength: number }>;

/** What a cut is made of, in the units of its own square. */
interface Measures {
  side: number;
  /** How round the corners of the tile are. */
  corner: number;
  /** How far the middle of a note is from the two edges next to it. */
  inset: number;
  /** How thick the links are. */
  link: number;
  /** The radius of a note, and of the last one, which holds the hole. */
  note: number;
  last: number;
  hole: Omit<Box, "part"> | Omit<Disc, "part">;
}

/** The four notes are the corners of a square, and the links go through them as a Z is written. */
function cut({ side, corner, inset, link, note, last, hole }: Measures): Cut {
  const far = side - inset;
  const corners = [
    [inset, inset],
    [far, inset],
    [inset, far],
    [far, far],
  ] as const;
  const notes = corners.map(([cx, cy], at): Disc => ({
    part: "note",
    kind: "disc",
    cx,
    cy,
    r: at === corners.length - 1 ? last : note,
  }));
  return {
    side,
    shapes: [
      { part: "tile", kind: "box", x: 0, y: 0, side, corner },
      { part: "links", kind: "line", points: corners, width: link },
      ...notes,
      { part: "open", ...hole },
    ],
  };
}

/** From 24 pixels up. */
export const full: Cut = cut({
  side: 512,
  corner: 116,
  inset: 148,
  link: 48,
  note: 54,
  last: 54,
  hole: { kind: "disc", cx: 364, cy: 364, r: 30 },
});

/**
 * For 16 pixels, where every edge lies on a pixel: the notes are larger and nearer to the corners,
 * and the hole of the open one is a square of two by two pixels, which a circle that small is not.
 */
export const small: Cut = cut({
  side: 16,
  corner: 3.6,
  inset: 4,
  link: 2,
  note: 2.3,
  last: 2.6,
  hole: { kind: "box", x: 11, y: 11, side: 2, corner: 0.5 },
});

/** How the tile ends: with round corners, or as a square that whoever shows it cuts to shape. */
export type Frame = "rounded" | "square" | "maskable";

/**
 * A launcher cuts a maskable icon to a circle or less, and keeps only the middle four fifths for
 * sure. At this scale the notes are inside that.
 */
const MASKABLE_SCALE = 0.88;

function scaled(shape: Shape, by: number, side: number): Shape {
  const at = (value: number) => side / 2 + (value - side / 2) * by;
  switch (shape.kind) {
    case "box":
      return {
        ...shape,
        x: at(shape.x),
        y: at(shape.y),
        side: shape.side * by,
        corner: shape.corner * by,
      };
    case "disc":
      return { ...shape, cx: at(shape.cx), cy: at(shape.cy), r: shape.r * by };
    case "line":
      return {
        ...shape,
        points: shape.points.map(([x, y]) => [at(x), at(y)]),
        width: shape.width * by,
      };
  }
}

/** The shapes of a cut in a frame, the tile first. */
export function framed({ side, shapes }: Cut, frame: Frame): Shape[] {
  if (frame === "rounded") return [...shapes];
  const by = frame === "maskable" ? MASKABLE_SCALE : 1;
  return shapes.map((shape) =>
    shape.part === "tile" ? { ...shape, corner: 0 } : scaled(shape, by, side),
  );
}

/** A line as the `d` of an SVG path. */
export const pathOf = (line: Line) => `M${line.points.map(([x, y]) => `${x} ${y}`).join("L")}`;
