/**
 * The files of the icon for the app of the desktop, in `desktop/build`: what its packages show on each
 * system, and what the app itself shows in a window and in the tray.
 */
import { full, small, type Cut } from "../../src/lib/app-icon/drawing.ts";

import type { Made } from "./files.ts";
import { ICNS_SIDES } from "./icns.ts";
import { paint, type Colours, type Picture } from "./paint.ts";

/** The cut for a size: up to 16 pixels the one that is drawn for them. */
const cutFor = (side: number): Cut => (side <= small.side ? small : full);

const rounded = (side: number, colours: Colours) => paint(cutFor(side), "rounded", side, colours);

/** How much of the side the tile takes in an icon of Apple's: its own icons leave this margin. */
const APPLE_TILE = 824 / 1024;

/** The icon with the margin that a Mac expects around it, so that it is as large as its neighbours. */
function withMargin(side: number, colours: Colours): Picture {
  const inner = Math.round(side * APPLE_TILE);
  const tile = rounded(inner, colours);
  const from = Math.floor((side - inner) / 2);
  const rgba = new Uint8Array(side * side * 4);
  for (let row = 0; row < inner; row += 1) {
    const pixels = tile.rgba.subarray(row * inner * 4, (row + 1) * inner * 4);
    rgba.set(pixels, ((from + row) * side + from) * 4);
  }
  return { side, rgba };
}

const BLACK_AND_WHITE: Colours = { accent: [0, 0, 0], "on-accent": [255, 255, 255] };

/**
 * For the bar at the top of a Mac's screen, which gives an icon its colour itself and reads only
 * where it is: black where the tile is, and nothing where the notes and their links are.
 */
function stencil(side: number): Picture {
  const { rgba } = rounded(side, BLACK_AND_WHITE);
  const cut = new Uint8Array(rgba.length);
  for (let at = 0; at < side * side; at += 1) {
    const [light, covered] = [rgba[at * 4] ?? 0, rgba[at * 4 + 3] ?? 0];
    cut[at * 4 + 3] = Math.round((covered * (255 - light)) / 255);
  }
  return { side, rgba: cut };
}

const LINUX_SIDES = [16, 32, 48, 64, 128, 256, 512];
const WINDOWS_SIDES = [16, 32, 48, 64, 128, 256];

export function desktopFiles(colours: Colours): Made[] {
  const at = (side: number) => rounded(side, colours);
  return [
    // What the package of each system shows: the launcher, the Dock, the taskbar and the installer.
    {
      path: "desktop/build/icon.icns",
      kind: "icns",
      pictures: ICNS_SIDES.map((side) => withMargin(side, colours)),
    },
    { path: "desktop/build/icon.ico", kind: "ico", pictures: WINDOWS_SIDES.map(at) },
    ...LINUX_SIDES.map((side): Made => ({
      path: `desktop/build/icons/${side}x${side}.png`,
      kind: "png",
      picture: at(side),
    })),
    // What the app shows itself: its windows, and the tray, once more for a screen with twice the pixels.
    { path: "desktop/build/app/icon.png", kind: "png", picture: at(256) },
    { path: "desktop/build/app/tray.png", kind: "png", picture: at(16) },
    { path: "desktop/build/app/tray@2x.png", kind: "png", picture: at(32) },
    { path: "desktop/build/app/trayTemplate.png", kind: "png", picture: stencil(16) },
    { path: "desktop/build/app/trayTemplate@2x.png", kind: "png", picture: stencil(32) },
  ];
}
