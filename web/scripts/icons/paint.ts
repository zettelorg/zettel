import {
  framed,
  paints,
  type Cut,
  type Frame,
  type Shape,
} from "../../src/lib/app-icon/drawing.ts";

export type Rgb = readonly [red: number, green: number, blue: number];

/** The colour of every token that the drawing paints with. */
export type Colours = Record<(typeof paints)[keyof typeof paints]["token"], Rgb>;

/** A square picture: four bytes a pixel, red, green, blue and how much of the pixel is covered. */
export interface Picture {
  side: number;
  rgba: Uint8Array;
}

function fromBox(x: number, y: number, box: Extract<Shape, { kind: "box" }>): number {
  const half = box.side / 2;
  const straight = half - box.corner;
  const dx = Math.abs(x - box.x - half) - straight;
  const dy = Math.abs(y - box.y - half) - straight;
  return Math.hypot(Math.max(dx, 0), Math.max(dy, 0)) + Math.min(Math.max(dx, dy), 0) - box.corner;
}

function fromLine(x: number, y: number, line: Extract<Shape, { kind: "line" }>): number {
  let nearest = Infinity;
  for (const [at, [ax, ay]] of line.points.slice(0, -1).entries()) {
    const [bx, by] = line.points[at + 1] ?? [ax, ay];
    const along = ((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / ((bx - ax) ** 2 + (by - ay) ** 2);
    const part = Math.min(Math.max(along, 0), 1);
    nearest = Math.min(nearest, Math.hypot(x - ax - part * (bx - ax), y - ay - part * (by - ay)));
  }
  return nearest - line.width / 2;
}

/** How far a point is outside a shape, in the units of the cut. Inside it is below zero. */
function distance(x: number, y: number, shape: Shape): number {
  switch (shape.kind) {
    case "box":
      return fromBox(x, y, shape);
    case "disc":
      return Math.hypot(x - shape.cx, y - shape.cy) - shape.r;
    case "line":
      return fromLine(x, y, shape);
  }
}

/** How much of a pixel a shape covers: `pixel` is the side of one in the units of the cut. */
const covered = (x: number, y: number, shape: Shape, pixel: number) =>
  Math.min(Math.max(0.5 - distance(x, y, shape) / pixel, 0), 1);

/** One colour over another, `share` of it showing. */
const over = (below: Rgb, above: Rgb, share: number): Rgb => [
  below[0] * (1 - share) + above[0] * share,
  below[1] * (1 - share) + above[1] * share,
  below[2] * (1 - share) + above[2] * share,
];

/**
 * Draws a cut of the icon, `side` pixels wide. How much of a pixel a shape covers is taken from how
 * far the middle of the pixel is from the edge of the shape, which is exact for an edge that lies
 * on the pixels and as smooth as a browser draws it for any other. Colours are mixed as a browser
 * mixes them.
 */
export function paint(cut: Cut, frame: Frame, side: number, colours: Colours): Picture {
  const [tile, ...others] = framed(cut, frame);
  if (tile === undefined) throw new Error("the cut has no tile");
  const pixel = cut.side / side;
  const rgba = new Uint8Array(side * side * 4);
  for (let at = 0; at < side * side; at += 1) {
    const x = ((at % side) + 0.5) * pixel;
    const y = (Math.floor(at / side) + 0.5) * pixel;
    const colour = others.reduce((below, shape) => {
      const { token, strength } = paints[shape.part];
      return over(below, colours[token], covered(x, y, shape, pixel) * strength);
    }, colours[paints[tile.part].token]);
    rgba.set([...colour, covered(x, y, tile, pixel) * 255].map(Math.round), at * 4);
  }
  return { side, rgba };
}
