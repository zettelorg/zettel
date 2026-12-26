/**
 * More levels than a document has that a browser has shown: their own parsers stop nesting after a
 * few hundred, and a long thread of quoted mail comes close to that. A parser looks through all the
 * elements that are open for many a tag it reads, so HTML that nests a hundred thousand of them
 * keeps it busy for seconds, in which the page does not answer.
 */
export const DEEPEST = 512;

/** Elements that hold nothing, and so are no level. */
const VOID = new Set("area base br col embed hr img input link meta source track wbr".split(" "));

/** Elements that end where another of their name begins: no end tag has to be written for them. */
const ALONE = new Set("p li dt dd tr td th option".split(" "));

/** Elements whose content is text, whatever it looks like, up to their own end tag. */
const RAW = new Map(
  "script style textarea title xmp iframe noembed noframes"
    .split(" ")
    .map((name) => [name, new RegExp(`</${name}(?=[\\t\\n\\f\\r />])`, "giu")]),
);

/** What begins at a `<`: a comment, a tag, or something else that a parser reads as a comment. */
const OPENING = /<(?:(!--)|(\/?[a-z])|[!?/])/iy;
const COMMENT = /<!--(?:-?>|[\s\S]*?--!?>)/y;
const OTHER = /<[^>]*>/y;

const SPACE = "\\t\\n\\f\\r ";
/** What may follow `=`: a value in quotes, in which `>` is a character like any other, or without. */
const VALUE = `"[^"]*"|'[^']*'|[^${SPACE}>"'][^${SPACE}>]*(?=[${SPACE}>])|(?=>)`;
/** Each attribute can be read in one way only, so that a tag which never ends is given up at once. */
const ATTRIBUTE = `[^${SPACE}/>][^${SPACE}/>=]*(?:[${SPACE}]*=[${SPACE}]*(?:${VALUE})|(?=[${SPACE}/>])(?![${SPACE}]*=))`;
const TAG = new RegExp(`<(/?)([a-z][^${SPACE}/>]*)(?:[${SPACE}/]+|${ATTRIBUTE})*>`, "iy");

function patternAt(html: string, at: number): RegExp | null {
  OPENING.lastIndex = at;
  const opening = OPENING.exec(html);
  if (!opening) return null;
  if (opening[1] !== undefined) return COMMENT;
  return opening[2] === undefined ? OTHER : TAG;
}

/** What stands at a `<`, and where it ends. Only a tag opens or closes an element. */
interface Piece {
  end: number;
  tag: { name: string; isEnd: boolean } | null;
}

/** Reads what begins at a `<`. `null` for a tag or a comment that never ends. */
function readAt(html: string, at: number): Piece | null {
  const pattern = patternAt(html, at);
  if (!pattern) return { end: at + 1, tag: null };
  pattern.lastIndex = at;
  const found = pattern.exec(html);
  if (!found) return null;
  const end = at + found[0].length;
  if (pattern !== TAG) return { end, tag: null };
  const [, slash = "", name = ""] = found;
  return { end, tag: { name: name.toLowerCase(), isEnd: slash !== "" } };
}

/** The elements that are open at a place in the HTML, as its tags say it. */
class Open {
  private readonly names: string[] = [];
  private readonly counts = new Map<string, number>();

  private pop(): string | undefined {
    const name = this.names.pop();
    if (name !== undefined) this.counts.set(name, (this.counts.get(name) ?? 1) - 1);
    return name;
  }

  /** A start tag. Tells whether its element is within the levels that are kept. */
  begin(name: string): boolean {
    if (VOID.has(name)) return this.names.length < DEEPEST;
    if (ALONE.has(name) && this.names.at(-1) === name) this.pop();
    this.names.push(name);
    this.counts.set(name, (this.counts.get(name) ?? 0) + 1);
    return this.names.length <= DEEPEST;
  }

  /** An end tag, which also ends whatever was opened in its element and not ended. */
  end(name: string): boolean {
    if ((this.counts.get(name) ?? 0) > 0) {
      let ended = this.pop();
      while (ended !== undefined && ended !== name) ended = this.pop();
    }
    return this.names.length < DEEPEST;
  }
}

/** Where the content of an element ends that holds text only, or `null` when it never does. */
function rawEnd(html: string, name: string, from: number): number | null {
  const ending = RAW.get(name);
  if (!ending) return from;
  ending.lastIndex = from;
  return ending.exec(html)?.index ?? null;
}

/** Counts a piece, and tells whether it is kept and where reading goes on: `null` for nowhere. */
function count(open: Open, html: string, { tag, end }: Piece) {
  if (!tag) return { isKept: true, next: end };
  if (tag.isEnd) return { isKept: open.end(tag.name), next: end };
  return { isKept: open.begin(tag.name), next: rawEnd(html, tag.name, end) };
}

/**
 * HTML without the tags of elements that are nested deeper than any document nests them: what is
 * down there keeps its words and loses its elements. The text is read once, from its start, before
 * any parser sees it, so a hundred thousand elements in each other cost what their length costs.
 * The tags are read as they are written. Where a parser would move or close an element by its own
 * rules the count can be off by some levels, which matters to no document.
 */
export function shallow(html: string): string {
  const open = new Open();
  const kept: string[] = [];
  let copied = 0;
  let at = html.indexOf("<");
  while (at !== -1) {
    const piece = readAt(html, at);
    // A tag or a comment that never ends takes the rest with it, for a parser as well.
    if (!piece) break;
    const { isKept, next } = count(open, html, piece);
    if (!isKept) {
      kept.push(html.slice(copied, at));
      // An element of text only goes with all it holds: that was never text of the page.
      copied = next ?? html.length;
    }
    at = next === null ? -1 : html.indexOf("<", next);
  }
  if (copied === 0) return html;
  kept.push(html.slice(copied));
  return kept.join("");
}

/** What is pasted, as a document to read: nothing in it is loaded, and nothing is run. */
export const parsePasted = (html: string): HTMLElement =>
  new DOMParser().parseFromString(shallow(html), "text/html").body;
