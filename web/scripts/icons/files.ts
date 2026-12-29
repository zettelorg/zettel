import {
  full,
  paints,
  pathOf,
  small,
  type Cut,
  type Shape,
} from "../../src/lib/app-icon/drawing.ts";
import { desktopFiles } from "./desktop.ts";
import { icns } from "./icns.ts";
import { paint, type Colours, type Picture, type Rgb } from "./paint.ts";
import { ico, png } from "./png.ts";

export type Theme = "light" | "dark";

/** What the drawing paints with in a theme, read from `src/ui/styles/tokens.css`. */
export function coloursOf(tokens: string, theme: Theme): Colours {
  const block = new RegExp(`\\[data-theme="${theme}"\\] \\{([^}]*)\\}`).exec(tokens)?.[1];
  if (block === undefined) throw new Error(`tokens.css has no ${theme} theme`);
  const read = (token: string): Rgb => {
    const hex = new RegExp(`--${token}: #([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2});`).exec(block);
    const [red, green, blue] = (hex ?? []).slice(1).map((pair) => Number.parseInt(pair, 16));
    if (red === undefined || green === undefined || blue === undefined) {
      throw new Error(`the ${theme} theme has no --${token} of six digits`);
    }
    return [red, green, blue];
  };
  return { accent: read("accent"), "on-accent": read("on-accent") };
}

const hex = (colour: Rgb) =>
  `#${colour.map((value) => value.toString(16).padStart(2, "0")).join("")}`;

function element(shape: Shape, colours: Colours): string {
  const { token, strength } = paints[shape.part];
  const colour = hex(colours[token]);
  const thin = (what: string) => (strength < 1 ? ` ${what}-opacity="${strength}"` : "");
  switch (shape.kind) {
    case "box": {
      const at = shape.x === 0 && shape.y === 0 ? "" : ` x="${shape.x}" y="${shape.y}"`;
      return `<rect${at} width="${shape.side}" height="${shape.side}" rx="${shape.corner}" fill="${colour}"${thin("fill")}/>`;
    }
    case "disc":
      return `<circle cx="${shape.cx}" cy="${shape.cy}" r="${shape.r}" fill="${colour}"${thin("fill")}/>`;
    case "line":
      return `<path d="${pathOf(shape)}" fill="none" stroke="${colour}"${thin("stroke")} stroke-width="${shape.width}" stroke-linejoin="round"/>`;
  }
}

/** A cut with round corners as an SVG file: shapes and colours, and nothing else. */
export function svg({ side, shapes }: Cut, colours: Colours): string {
  const drawn = shapes.map((shape) => element(shape, colours)).join("");
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${side} ${side}">${drawn}</svg>\n`;
}

/** A file that is made from the drawing, by its path from the root of the repository. */
export type Made = { path: string } & (
  | { kind: "svg"; text: string }
  | { kind: "png"; picture: Picture }
  | { kind: "ico"; pictures: Picture[] }
  | { kind: "icns"; pictures: Picture[] }
);

/**
 * Every file of the icon, as the drawing and the light theme make it. `mise run gen:icons` writes
 * them, and `tooling/icons.test.ts` fails when one of them is something else.
 */
export function made(tokens: string): Made[] {
  const colours = coloursOf(tokens, "light");
  const rounded = (cut: Cut, side: number) => paint(cut, "rounded", side, colours);
  return [
    // What a browser and a launcher show (index.html, manifest.webmanifest), and the README.
    { path: "web/public/icon.svg", kind: "svg", text: svg(full, colours) },
    {
      path: "web/public/favicon.ico",
      kind: "ico",
      pictures: [rounded(small, 16), rounded(full, 32), rounded(full, 48)],
    },
    { path: "web/public/icon-192.png", kind: "png", picture: rounded(full, 192) },
    { path: "web/public/icon-512.png", kind: "png", picture: rounded(full, 512) },
    // Apple's systems and Android's launchers cut the corners themselves.
    {
      path: "web/public/apple-touch-icon.png",
      kind: "png",
      picture: paint(full, "square", 180, colours),
    },
    {
      path: "web/public/icon-maskable-512.png",
      kind: "png",
      picture: paint(full, "maskable", 512, colours),
    },
    // The tab of the API's documentation, under the names that its page asks for.
    { path: "crates/server/src/docs/favicon-16x16.png", kind: "png", picture: rounded(small, 16) },
    { path: "crates/server/src/docs/favicon-32x32.png", kind: "png", picture: rounded(full, 32) },
    // What an AI client shows next to the name of the server.
    { path: "crates/mcp/src/icon-64x64.png", kind: "png", picture: rounded(full, 64) },
    ...desktopFiles(colours),
  ];
}

/** The bytes of a file. */
export function bytesOf(file: Made): Buffer {
  switch (file.kind) {
    case "svg":
      return Buffer.from(file.text, "utf8");
    case "png":
      return png(file.picture);
    case "ico":
      return ico(file.pictures);
    case "icns":
      return icns(file.pictures);
  }
}
