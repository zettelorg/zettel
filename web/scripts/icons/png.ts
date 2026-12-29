import { crc32, deflateSync, inflateSync } from "node:zlib";

import type { Picture } from "./paint.ts";

const SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
/** The colour types of PNG that are written here: red, green and blue, without and with alpha. */
const RGB = 2;
const RGBA = 6;

function chunk(type: string, data: Uint8Array): Buffer {
  const body = Buffer.concat([Buffer.from(type, "latin1"), data]);
  const framed = Buffer.alloc(body.length + 8);
  framed.writeUInt32BE(data.length, 0);
  body.copy(framed, 4);
  framed.writeUInt32BE(crc32(body), body.length + 4);
  return framed;
}

/** A PNG of a picture. Without an alpha channel if nothing shows through it anywhere. */
export function png({ side, rgba }: Picture): Buffer {
  const solid = rgba.every((value, at) => at % 4 !== 3 || value === 255);
  const bytes = solid ? 3 : 4;
  // Every row begins with the filter it was written with: none.
  const rows = Buffer.alloc(side * (side * bytes + 1));
  for (let row = 0; row < side; row += 1) {
    for (let column = 0; column < side; column += 1) {
      const from = (row * side + column) * 4;
      rows.set(rgba.subarray(from, from + bytes), row * (side * bytes + 1) + 1 + column * bytes);
    }
  }
  const header = Buffer.alloc(13);
  header.writeUInt32BE(side, 0);
  header.writeUInt32BE(side, 4);
  header.set([8, solid ? RGB : RGBA, 0, 0, 0], 8);
  return Buffer.concat([
    SIGNATURE,
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(rows, { level: 9 })),
    chunk("IEND", new Uint8Array()),
  ]);
}

/** The chunks of a PNG by their type. Throws for bytes that are no PNG, or are damaged. */
function chunks(file: Buffer): Map<string, Buffer[]> {
  if (!file.subarray(0, 8).equals(SIGNATURE)) throw new Error("not a PNG");
  const found = new Map<string, Buffer[]>();
  for (let at = 8; at < file.length;) {
    const length = file.readUInt32BE(at);
    const body = file.subarray(at + 4, at + 8 + length);
    if (crc32(body) !== file.readUInt32BE(at + 8 + length)) throw new Error("a damaged PNG");
    const type = body.toString("latin1", 0, 4);
    found.set(type, [...(found.get(type) ?? []), body.subarray(4)]);
    at += length + 12;
  }
  return found;
}

/** The pixels of a PNG, four bytes each, whatever its shape. */
export interface Pixels {
  width: number;
  height: number;
  rgba: Uint8Array;
}

/** What a byte of a row was before it was filtered: PNG keeps the difference to the bytes around it. */
function unfiltered(filter: number, left: number, up: number, upLeft: number): number {
  switch (filter) {
    case 0:
      return 0;
    case 1:
      return left;
    case 2:
      return up;
    case 3:
      return (left + up) >> 1;
    case 4: {
      // Whichever of the three is nearest to what they suggest together.
      const guess = left + up - upLeft;
      const [toLeft, toUp, toBoth] = [
        Math.abs(guess - left),
        Math.abs(guess - up),
        Math.abs(guess - upLeft),
      ] as const;
      if (toLeft <= toUp && toLeft <= toBoth) return left;
      return toUp <= toBoth ? up : upLeft;
    }
    default:
      throw new Error(`a PNG with a filter that there is not: ${filter}`);
  }
}

/**
 * The rows of a PNG without their filters. Each row of `rows` begins with the filter that it was written
 * with, and is `stride` bytes long after that, `bytes` of them for a pixel.
 */
function unfilter(rows: Buffer, stride: number, bytes: number): Uint8Array {
  const height = rows.length / (stride + 1);
  // With a row of nothing above and a pixel of nothing to the left, so that every byte has neighbours.
  const wide = stride + bytes;
  const padded = new Uint8Array((height + 1) * wide);
  const plain = new Uint8Array(height * stride);
  for (let row = 0; row < height; row += 1) {
    const filter = rows[row * (stride + 1)] ?? 0;
    for (let at = 0; at < stride; at += 1) {
      const here = (row + 1) * wide + bytes + at;
      const [left, up, upLeft] = [
        padded[here - bytes],
        padded[here - wide],
        padded[here - wide - bytes],
      ];
      const written = rows[row * (stride + 1) + 1 + at] ?? 0;
      const value = (written + unfiltered(filter, left ?? 0, up ?? 0, upLeft ?? 0)) & 255;
      padded[here] = value;
      plain[row * stride + at] = value;
    }
  }
  return plain;
}

/**
 * Reads a PNG of eight bits a channel, with or without alpha, as the icons are written and as a
 * browser writes a screenshot. Throws for any other, and for one that is damaged.
 */
export function pixelsOf(file: Buffer): Pixels {
  const found = chunks(file);
  const header = found.get("IHDR")?.[0];
  if (header === undefined) throw new Error("a PNG without a header");
  const [width, height] = [header.readUInt32BE(0), header.readUInt32BE(4)];
  const [depth, type, , , interlace] = header.subarray(8);
  if (depth !== 8 || interlace !== 0 || (type !== RGB && type !== RGBA)) {
    throw new Error("a PNG of a kind that is not read here");
  }
  const bytes = type === RGB ? 3 : 4;
  const plain = unfilter(inflateSync(Buffer.concat(found.get("IDAT") ?? [])), width * bytes, bytes);
  const rgba = new Uint8Array(width * height * 4).fill(255);
  for (let at = 0; at < width * height; at += 1) {
    rgba.set(plain.subarray(at * bytes, (at + 1) * bytes), at * 4);
  }
  return { width, height, rgba };
}

/** Reads a square PNG, which every file of the icon is. */
export function unpng(file: Buffer): Picture {
  const { width, height, rgba } = pixelsOf(file);
  if (width !== height) throw new Error("a PNG that is not square");
  return { side: width, rgba };
}

const ICO_HEADER = 6;
const ICO_ENTRY = 16;

/** The widest picture of an icon file. Its side is written as 0: a byte has no 256. */
const ICO_WIDEST = 256;

/** An icon file with these pictures, each of them as a PNG. No side is over 256 pixels. */
export function ico(pictures: readonly Picture[]): Buffer {
  const files = pictures.map(png);
  const head = Buffer.alloc(ICO_HEADER + ICO_ENTRY * files.length);
  // Reserved, the type (1 is an icon), and how many pictures there are.
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(files.length, 4);
  let offset = head.length;
  for (const [at, file] of files.entries()) {
    const entry = ICO_HEADER + ICO_ENTRY * at;
    const side = pictures[at]?.side ?? 0;
    if (side < 1 || side > ICO_WIDEST)
      throw new Error(`an icon file has no picture of ${side} pixels`);
    // Width and height, no palette, reserved, one plane, 32 bits a pixel, then where the PNG is.
    head.set([side % ICO_WIDEST, side % ICO_WIDEST, 0, 0], entry);
    head.writeUInt16LE(1, entry + 4);
    head.writeUInt16LE(32, entry + 6);
    head.writeUInt32LE(file.length, entry + 8);
    head.writeUInt32LE(offset, entry + 12);
    offset += file.length;
  }
  return Buffer.concat([head, ...files]);
}

/** The pictures of an icon file that `ico` wrote. */
export function unico(file: Buffer): Picture[] {
  if (file.readUInt16LE(0) !== 0 || file.readUInt16LE(2) !== 1) throw new Error("not an icon file");
  return Array.from({ length: file.readUInt16LE(4) }, (_, at) => {
    const entry = ICO_HEADER + ICO_ENTRY * at;
    const [length, offset] = [file.readUInt32LE(entry + 8), file.readUInt32LE(entry + 12)];
    const picture = unpng(file.subarray(offset, offset + length));
    if (picture.side !== (file.readUInt8(entry) || ICO_WIDEST))
      throw new Error("an icon of another size than it says");
    return picture;
  });
}
