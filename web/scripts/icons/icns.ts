import type { Picture } from "./paint.ts";
import { png, unpng } from "./png.ts";

const MAGIC = "icns";
/** A file and each picture in it begin with four letters and a length, which counts these too. */
const HEAD = 8;

/**
 * The names that Apple's format has for a picture of each size that may be a PNG. The later five are
 * for a screen with twice the pixels: the same sizes again under other names. The two names for 16
 * and 32 pixels on a plain screen are not here: a PNG under them is shown as noise where the icon is
 * that of an app, so a Mac makes those sizes of the others.
 */
const KINDS: readonly (readonly [name: string, side: number])[] = [
  ["ic07", 128],
  ["ic08", 256],
  ["ic09", 512],
  ["ic11", 32],
  ["ic12", 64],
  ["ic13", 256],
  ["ic14", 512],
  ["ic10", 1024],
];

/** The sides that an icon of Apple's format needs a picture of. */
export const ICNS_SIDES: readonly number[] = [...new Set(KINDS.map(([, side]) => side))];

/** The pictures of an icon in the order of the file, one for each name. */
export function inIcns(pictures: readonly Picture[]): Picture[] {
  return KINDS.map(([name, side]) => {
    const picture = pictures.find((candidate) => candidate.side === side);
    if (picture === undefined) throw new Error(`no picture of ${side} pixels for ${name}`);
    return picture;
  });
}

function framed(name: string, data: Uint8Array): Buffer {
  const head = Buffer.alloc(HEAD);
  head.write(name, 0, "latin1");
  head.writeUInt32BE(data.length + HEAD, 4);
  return Buffer.concat([head, data]);
}

/** An icon file for Apple's systems with these pictures, each of them as a PNG. */
export function icns(pictures: readonly Picture[]): Buffer {
  const parts = inIcns(pictures).map((picture, at) => framed(KINDS[at]?.[0] ?? "", png(picture)));
  return framed(MAGIC, Buffer.concat(parts));
}

/** The pictures of an icon file that `icns` wrote. */
export function unicns(file: Buffer): Picture[] {
  if (file.toString("latin1", 0, 4) !== MAGIC || file.readUInt32BE(4) !== file.length) {
    throw new Error("not an icon file of Apple's");
  }
  const pictures: Picture[] = [];
  for (let at = HEAD; at < file.length;) {
    const name = file.toString("latin1", at, at + 4);
    const length = file.readUInt32BE(at + 4);
    const picture = unpng(file.subarray(at + HEAD, at + length));
    if (picture.side !== KINDS[pictures.length]?.[1] || name !== KINDS[pictures.length]?.[0]) {
      throw new Error(`an icon with ${name} where it has no place`);
    }
    pictures.push(picture);
    at += length;
  }
  return pictures;
}
