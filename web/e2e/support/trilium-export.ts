import { crc32 } from "node:zlib";

/** A file of an archive: its name with `/` between folders, and its bytes. */
type Entry = readonly [name: string, content: Buffer];

const u16 = (value: number) => {
  const bytes = Buffer.alloc(2);
  bytes.writeUInt16LE(value);
  return bytes;
};
const u32 = (value: number) => {
  const bytes = Buffer.alloc(4);
  bytes.writeUInt32LE(value);
  return bytes;
};

/** What both headers of an entry say about it, in the order they say it. */
function described(content: Buffer, name: Buffer): Buffer {
  // Version 2.0, names in UTF-8, stored without compression, no time and no date.
  const start = [u16(20), u16(0x0800), u16(0), u16(0), u16(0)];
  const sizes = [u32(crc32(content)), u32(content.length), u32(content.length)];
  return Buffer.concat([...start, ...sizes, u16(name.length), u16(0)]);
}

/** A ZIP archive with these files, in order, not compressed: enough for a server to read. */
export function zip(entries: readonly Entry[]): Buffer {
  const files: Buffer[] = [];
  const directory: Buffer[] = [];
  let offset = 0;
  for (const [path, content] of entries) {
    const name = Buffer.from(path);
    const about = described(content, name);
    const local = Buffer.concat([u32(0x04034b50), about, name, content]);
    // No comment, first disk, no attributes, and where the file begins.
    const rest = [u16(0), u16(0), u16(0), u32(0), u32(offset)];
    directory.push(Buffer.concat([u32(0x02014b50), u16(20), about, ...rest, name]));
    files.push(local);
    offset += local.length;
  }
  const listed = Buffer.concat(directory);
  const count = u16(entries.length);
  const end = [
    u32(0x06054b50),
    u16(0),
    u16(0),
    count,
    count,
    u32(listed.length),
    u32(offset),
    u16(0),
  ];
  return Buffer.concat([...files, listed, ...end]);
}

/** A vault of Obsidian that somebody has zipped: two notes, one of them in a folder, a picture and the settings, and more notes. */
export function vault(...more: readonly (readonly [path: string, text: string])[]): Buffer {
  const pixel =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
  const trip = [
    "---",
    "tags: [travel]",
    "season: summer",
    "---",
    "![[map.png]]",
    "",
    "> [!tip] Pack light",
    "> And bring %%nobody sees this%% [[Soup]].",
  ];
  return zip([
    ["Notes/.obsidian/app.json", Buffer.from("{}")],
    ["Notes/Trip.md", Buffer.from(trip.join("\n"))],
    ["Notes/Kitchen/Soup.md", Buffer.from("Water and salt.")],
    ["Notes/Pictures/map.png", Buffer.from(pixel, "base64")],
    ...more.map(([path, text]) => [`Notes/${path}`, Buffer.from(text)] as const),
  ]);
}

/** What Notion gives: a ZIP in a ZIP, with a page, a database as a CSV, and one of its rows. */
export function notion(): Buffer {
  const id = (last: string) => `a000000000000000000000000000000${last}`;
  const trip = `# Trip\n\n[Packing](Trip%20${id("1")}/Packing%20${id("2")}.csv)\n\n<aside>\n💡 Pack light\n\n</aside>\n`;
  const inner = zip([
    [`Export-1/Trip ${id("1")}.md`, Buffer.from(trip)],
    [
      `Export-1/Trip ${id("1")}/Packing ${id("2")}_all.csv`,
      Buffer.from("Name,Packed,Amount\r\nBoots,Yes,2\r\nSocks,No,5\r\n"),
    ],
    [
      `Export-1/Trip ${id("1")}/Packing ${id("2")}/Boots ${id("3")}.md`,
      Buffer.from("# Boots\n\nPacked: Yes\nAmount: 2\n\nThe old ones.\n"),
    ],
  ]);
  return zip([["Export-1-Part-1.zip", inner]]);
}

/** The page that Trilium's export wraps around the text of a note. */
const page = (title: string, body: string) =>
  `<html><head><meta charset="utf-8"><title data-trilium-title>${title}</title></head>` +
  `<body><div class="content"><h1 data-trilium-h1>${title}</h1>` +
  `<div class="ck-content">${body}</div></div></body></html>`;

const label = (name: string) => ({ type: "label", name, value: "", isInheritable: false });

interface NoteMeta {
  noteId: string;
  title: string;
  type: string;
  mime: string;
  format?: string;
  dataFileName?: string;
  dirFileName?: string;
  attributes?: unknown[];
  children?: NoteMeta[];
}

const text = (noteId: string, title: string, more: Partial<NoteMeta> = {}): NoteMeta => ({
  noteId,
  title,
  type: "text",
  mime: "text/html",
  format: "html",
  dataFileName: `${title}.html`,
  attributes: [],
  ...more,
});

/**
 * A small export as Trilium writes it: "Journal" with "Monday" and "Tuesday" in it, and beside it a
 * note map, which has no place in Zettel. Two notes have the label `todo`, one has `recipe`. `more` is
 * the title of another note in "Journal", written since.
 */
export function trilium(format: "html" | "markdown" = "html", more?: string): Buffer {
  const inside = [
    text("monday", "Monday", { attributes: [label("todo")], format }),
    text("tuesday", "Tuesday", { attributes: [label("todo"), label("recipe")], format }),
    ...(more === undefined ? [] : [text(more.toLowerCase(), more, { format })]),
  ];
  const tree: NoteMeta[] = [
    text("journal", "Journal", { dirFileName: "Journal", children: inside, format }),
    {
      noteId: "notemap",
      title: "Family tree",
      type: "noteMap",
      mime: "application/json",
      dataFileName: "Family.json",
      attributes: [{ type: "label", name: "mapType", value: "link", isInheritable: false }],
    },
  ];
  const meta = { formatVersion: 2, appVersion: "0.99.0", files: tree };
  const entry = (name: string, content: string): Entry => [name, Buffer.from(content)];
  return zip([
    entry("!!!meta.json", JSON.stringify(meta)),
    entry("Journal.html", page("Journal", "<p>What happened, day by day.</p>")),
    entry("Journal/Monday.html", page("Monday", "<p>Rain. Wrote <strong>two</strong> pages.</p>")),
    entry("Journal/Tuesday.html", page("Tuesday", "<ul><li>Bread</li><li>Soup</li></ul>")),
    ...(more === undefined
      ? []
      : [entry(`Journal/${more}.html`, page(more, "<p>Written since.</p>"))]),
    entry("Family.json", '{"notes":[]}'),
  ]);
}

/** As Playwright takes a file for an `<input type="file">`. */
export const asFile = (name: string, buffer: Buffer) => ({
  name,
  mimeType: "application/zip",
  buffer,
});

/** An export of one note that does not come over whole, so that its report has a line for each thing that is lost. */
export function losing(): Buffer {
  const body =
    `<p><a href="javascript:void 0">A link that is not safe</a></p>` +
    `<p><img src="not-in-the-export.png"></p><p><!-- A remark --><video src="film.mp4"></video></p>` +
    `<form><input value="typed"></form>`;
  const meta = { formatVersion: 2, appVersion: "0.99.0", files: [text("clipped", "Clipped")] };
  return zip([
    ["!!!meta.json", Buffer.from(JSON.stringify(meta))],
    ["Clipped.html", Buffer.from(page("Clipped", body))],
  ]);
}
