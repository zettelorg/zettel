import { readdirSync, readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";

import { coloursOf, made, type Made } from "../scripts/icons/files.ts";
import { icns, inIcns, unicns } from "../scripts/icons/icns.ts";
import { paint, type Picture } from "../scripts/icons/paint.ts";
import { ico, pixelsOf, png, unico, unpng } from "../scripts/icons/png.ts";
import { full, small, type Cut } from "../src/lib/app-icon/drawing.ts";

const root = new URL("../../", import.meta.url);
const bytes = (path: string) => readFileSync(new URL(path, root));
const read = (path: string) => bytes(path).toString("utf8");

const html = read("web/index.html");
const manifest = read("web/public/manifest.webmanifest");
const tokens = read("web/src/ui/styles/tokens.css");
const colours = coloursOf(tokens, "light");
const files = made(tokens);
const fileAt = (path: string) => files.find((file) => file.path === path);

const square = (side: number) => `${side}x${side}`;
const same = (a: Picture, b: Picture) => a.side === b.side && Buffer.compare(a.rgba, b.rgba) === 0;
const again = "`mise run gen:icons` writes it again";
/** How far the icon in a screenshot may be from the drawing: see where it is used. */
const SOCIAL_TOLERANCE = 0.3;

/** The pictures in a file as it is in the repository. */
function picturesOf(file: Made): Picture[] {
  switch (file.kind) {
    case "svg":
      return [];
    case "png":
      return [unpng(bytes(file.path))];
    case "ico":
      return unico(bytes(file.path));
    case "icns":
      return unicns(bytes(file.path));
  }
}

/** The pictures that the drawing makes for a file. */
function drawn(file: Made): Picture[] {
  switch (file.kind) {
    case "svg":
      return [];
    case "png":
      return [file.picture];
    case "ico":
      return file.pictures;
    case "icns":
      return inIcns(file.pictures);
  }
}

/** One pixel as `r,g,b,a`. */
const pixel = ({ side, rgba }: Picture, x: number, y: number) =>
  rgba.subarray((y * side + x) * 4, (y * side + x) * 4 + 4).join(",");

describe("the files of the icon", () => {
  it.each(files)("has $path as the drawing makes it", (file) => {
    if (file.kind === "svg") {
      expect(read(file.path), again).toBe(file.text);
      return;
    }
    const there = picturesOf(file);
    expect(
      there.map(({ side }) => side),
      again,
    ).toEqual(drawn(file).map(({ side }) => side));
    for (const [at, picture] of drawn(file).entries()) {
      const other = there[at];
      expect(other !== undefined && same(other, picture), `${square(picture.side)}: ${again}`).toBe(
        true,
      );
    }
  });

  it("has no picture in web/public that is made by hand", () => {
    const pictures = readdirSync(new URL("web/public", root)).filter((name) =>
      /\.(?:svg|png|ico)$/.test(name),
    );
    expect(pictures.length).toBeGreaterThan(0);
    for (const name of pictures) {
      expect(fileAt(`web/public/${name}`), name).toBeDefined();
    }
  });

  it("has no picture for the app of the desktop that is made by hand", () => {
    const pictures = readdirSync(new URL("desktop/build", root), { recursive: true })
      .map((name) => String(name).replaceAll("\\", "/"))
      .filter((name) => /\.(?:svg|png|ico|icns)$/.test(name));
    expect(pictures.length).toBeGreaterThan(0);
    for (const name of pictures) {
      expect(fileAt(`desktop/build/${name}`), name).toBeDefined();
    }
  });

  it.each(files.filter(({ path }) => /[-/]\d+(?:x\d+)?\.png$/.test(path)))(
    "has in $path the size that its name says",
    (file) => {
      const named = /[-/](\d+)(?:x\d+)?\.png$/.exec(file.path)?.[1];
      expect(picturesOf(file).map(({ side }) => String(side))).toEqual([named]);
    },
  );

  it("is in the colours of the light theme", () => {
    expect(colours).not.toEqual(coloursOf(tokens, "dark"));
    // The corner of the square icon is the tile, and nothing lies on it.
    const touch = unpng(bytes("web/public/apple-touch-icon.png"));
    expect(pixel(touch, 0, 0)).toBe(`${colours.accent.join(",")},255`);
    expect(() => coloursOf("", "light")).toThrow("no light theme");
    expect(() => coloursOf('[data-theme="light"] {--accent: red;}', "light")).toThrow("--accent");
  });

  it("reads the pictures that it writes, and none that is damaged", () => {
    const picture = paint(full, "rounded", 32, colours);
    expect(same(unpng(png(picture)), picture)).toBe(true);
    expect(unico(ico([picture, picture])).every((read) => same(read, picture))).toBe(true);
    // A picture of 256 pixels has its side written as 0, and one of more has no place.
    const widest = paint(full, "rounded", 256, colours);
    expect(unico(ico([widest])).map(({ side }) => side)).toEqual([256]);
    expect(() => ico([paint(full, "rounded", 257, colours)])).toThrow("257");
    const apple = made(tokens).find((file) => file.kind === "icns");
    if (apple?.kind !== "icns") throw new Error("no icon for Apple's systems");
    const written = icns(apple.pictures);
    expect(unicns(written).map(({ side }) => side)).toEqual(
      inIcns(apple.pictures).map(({ side }) => side),
    );
    expect(() => unicns(written.subarray(0, written.length - 1))).toThrow("not an icon file");
    expect(() => icns([picture])).toThrow("no picture of 128 pixels");
    const damaged = png(picture);
    damaged.writeUInt8(damaged.readUInt8(40) ^ 1, 40);
    expect(() => unpng(damaged)).toThrow("damaged");
    expect(() => unpng(Buffer.from("<svg/>"))).toThrow("not a PNG");
  });
});

describe("the drawing", () => {
  it("is nothing but shapes and colours in the SVG file", () => {
    const text = read("web/public/icon.svg");
    expect(text.replaceAll(/<(?:svg|rect|circle|path)\s[^<>]*>|<\/svg>\n$/g, "")).toBe("");
    const names = new Set([...text.matchAll(/\s([a-zA-Z:-]+)=/g)].map(([, name]) => name));
    const drawing = ["viewBox", "width", "height", "rx", "cx", "cy", "r", "d"];
    const paintIt = ["fill", "stroke", "stroke-opacity", "stroke-width", "stroke-linejoin"];
    expect([...names].sort()).toEqual(["xmlns", ...drawing, ...paintIt].sort());
    expect(text).toContain('xmlns="http://www.w3.org/2000/svg"');
    // Nothing that is fetched, and nothing that runs.
    expect(text.replace('xmlns="http://www.w3.org/2000/svg"', "")).not.toMatch(
      /:\/\/|url\(|href|script|style/i,
    );
  });

  const sides = [...new Set(files.flatMap((file) => drawn(file).map(({ side }) => side)))];

  it.each(sides.sort((a, b) => a - b))("keeps the last note open at %d pixels", (side) => {
    const cut: Cut = side === small.side ? small : full;
    const hole = cut.shapes.find(({ part }) => part === "open");
    const note = cut.shapes.findLast(({ part }) => part === "note");
    expect(hole).toBeDefined();
    if (hole === undefined || note?.kind !== "disc") throw new Error("the cut has no open note");
    const picture = paint(cut, "rounded", side, colours);
    const at = (value: number) => Math.floor((value * side) / cut.side);
    const row = at(note.cy);
    // The middle of the note shows the tile, and on the way out of the note there is the note itself.
    expect(pixel(picture, at(note.cx), row)).toBe(`${colours.accent.join(",")},255`);
    const way = Array.from({ length: at(note.cx + note.r) - at(note.cx) + 1 }, (_, step) =>
      pixel(picture, at(note.cx) + step, row),
    );
    expect(way).toContain(`${colours["on-accent"].join(",")},255`);
  });

  it("loses nothing but tile where a launcher cuts the icon to a circle", () => {
    const maskable = fileAt("web/public/icon-maskable-512.png");
    const [picture] = maskable === undefined ? [] : drawn(maskable);
    expect(picture).toBeDefined();
    if (picture === undefined) return;
    const tile = `${colours.accent.join(",")},255`;
    const { side } = picture;
    // What every launcher keeps is the circle in the middle, four fifths of the picture wide.
    const kept = (side * 0.8) / 2;
    for (let y = 0; y < side; y += 1) {
      for (let x = 0; x < side; x += 1) {
        const out = Math.hypot(x + 0.5 - side / 2, y + 0.5 - side / 2) > kept;
        if (out && pixel(picture, x, y) !== tile) throw new Error(`a note is cut at ${x},${y}`);
      }
    }
  });
});

describe("where the icon is named", () => {
  it("has the sizes in favicon.ico that index.html names", () => {
    const named = /<link rel="icon" href="\/favicon\.ico" sizes="([^"]+)"/.exec(html)?.[1];
    const sides = unico(bytes("web/public/favicon.ico")).map(({ side }) => side);
    expect(sides.map(square).join(" ")).toBe(named);
  });

  it("has the icon for the home screen of Apple's systems", () => {
    expect(html).toContain('<link rel="apple-touch-icon" href="/apple-touch-icon.png" />');
    expect(unpng(bytes("web/public/apple-touch-icon.png")).side).toBe(180);
  });

  it("has every picture in the manifest, in the size that is written there", () => {
    expect(html).toContain('<link rel="manifest" href="/manifest.webmanifest" />');
    expect(manifest).toContain('"src": "/icon.svg"');
    const pictures = [...manifest.matchAll(/"src": "\/([^"]+\.png)",\s*"sizes": "([^"]+)"/g)];
    expect(pictures).toHaveLength(3);
    for (const [, file, size] of pictures) {
      expect(square(unpng(bytes(`web/public/${file ?? ""}`)).side)).toBe(size);
    }
    // Every address in it is on this server: the Content-Security-Policy allows no other.
    const addresses = [...manifest.matchAll(/"(?:src|start_url)": "([^"]*)"/g)].map(([, to]) => to);
    expect(addresses.length).toBeGreaterThan(pictures.length);
    for (const address of addresses) expect(address).toMatch(/^\/(?!\/)/);
  });

  it("has in the manifest what a browser asks for before it offers to install", () => {
    const fields: unknown = JSON.parse(manifest);
    expect(fields).toMatchObject({
      id: "/",
      name: "Zettel",
      short_name: "Zettel",
      start_url: "/",
      scope: "/",
      display: "standalone",
    });
    // One picture of each size that a launcher asks for, and one that it may cut to its own shape.
    for (const size of ["192x192", "512x512"]) {
      expect(manifest).toMatch(new RegExp(`"sizes": "${size}", "type": "image/png" \\}`));
    }
    expect(manifest.match(/"purpose": "maskable"/g)).toHaveLength(1);
  });

  it("has a file of the icon at the address that the Helm chart gives", () => {
    const chart = read("deploy/helm/zettel/Chart.yaml");
    const address = /^icon: (\S+)$/m.exec(chart)?.[1] ?? "";
    const main = "https://raw.githubusercontent.com/zettelorg/zettel/main/";
    expect(address.startsWith(main), address).toBe(true);
    expect(fileAt(address.slice(main.length))?.kind).toBe("png");
  });

  it("has the icon beside the name in the README", () => {
    const heading = read("README.md").split("\n")[0] ?? "";
    const shown = /^# <img src="([^"]+)" alt="" width="40" height="40" align="top"> Zettel$/.exec(
      heading,
    );
    expect(fileAt(shown?.[1] ?? "")?.kind, heading).toBe("svg");
  });

  it("has the icon in the picture for shared links, where its page puts it", () => {
    const page = read("docs/images/social.html");
    const place =
      /#icon \{\s*position: absolute;\s*left: (\d+)px;\s*top: (\d+)px;\s*width: (\d+)px;\s*height: \3px;/.exec(
        page,
      );
    const [left, top, side] = (place ?? []).slice(1).map(Number);
    if (left === undefined || top === undefined || side === undefined) {
      throw new Error("social.html does not say where the icon is");
    }
    expect(page).toContain('<img id="icon" src="../../web/public/icon.svg" alt="" />');

    const picture = pixelsOf(bytes("docs/images/social.png"));
    expect([picture.width, picture.height]).toEqual([1280, 640]);
    // A browser smooths an edge a little differently, so the two are compared as a whole: how far a
    // channel of a pixel is off on average, where the tile covers the pixel. A note that has moved by
    // one pixel is more than this, and so is a colour that has changed by one step.
    const icon = paint(full, "rounded", side, colours);
    let [off, compared] = [0, 0];
    for (let at = 0; at < side * side; at += 1) {
      if (icon.rgba[at * 4 + 3] !== 255) continue;
      const there = ((top + Math.floor(at / side)) * picture.width + left + (at % side)) * 4;
      for (let channel = 0; channel < 3; channel += 1) {
        off += Math.abs((picture.rgba[there + channel] ?? 0) - (icon.rgba[at * 4 + channel] ?? 0));
        compared += 1;
      }
    }
    expect(compared).toBeGreaterThan(side * side * 2);
    expect(off / compared, "`bash scripts/dev/social.sh` writes it again").toBeLessThan(
      SOCIAL_TOLERANCE,
    );
  });
});
