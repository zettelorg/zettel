/** An attribute that names where something is fetched from, or where a press leads. */
const ADDRESS = /^(href|src)$/;

/** A place in the picture itself. */
const isWithin = (value: string): boolean => /^\s*#/.test(value);

/** A picture that is written out in full. */
const isWritten = (value: string): boolean => /^\s*data:image\//i.test(value);

/** A style that fetches something. One that points into the picture, as the head of an arrow does, stays. */
const FETCHES = /@import|url\(\s*["']?(?!#)/i;

/** What runs, or holds another document. */
const LIVE = new Set(["script", "foreignobject", "iframe", "object", "embed"]);

/** An attribute that runs something when a thing happens to its element. */
const HANDLER = /^on/i;

/** Whether an element is one of those, or gives another element an address after the picture was read. */
function isLive(element: Element): boolean {
  if (LIVE.has(element.localName.toLowerCase())) return true;
  return /href$/i.test(element.getAttribute("attributeName") ?? "");
}

/** Whether an attribute leads out of the picture, fetches something, or runs. */
function leads(element: Element, { localName, value }: Attr): boolean {
  if (HANDLER.test(localName) || localName === "target" || FETCHES.test(value)) return true;
  if (!ADDRESS.test(localName)) return false;
  return !isWithin(value) && !(element.localName === "image" && isWritten(value));
}

/**
 * Takes out of a picture what runs or leads away, as far as it is listed here. **This is not what
 * keeps a drawing harmless. That it is only ever shown as an image is** (`addressOf` in `draw.ts`):
 * there nothing in it runs, loads or leads anywhere, whatever it has in it.
 *
 * What this adds is for the same picture where it is no image: copied out and opened by itself it
 * is a document. Out of it go scripts, frames, objects and HTML of its own, every handler, every
 * `href` and `src` that is neither a part of the picture nor a picture written out in full,
 * `target`, a style with `@import` or a `url(` to elsewhere as they are plainly spelled, and what
 * would write an `href` later.
 *
 * It is a list of what to take out, and such a list is never whole. These pass, among others: an
 * address in a style that is spelled with escapes or as `image-set`, a stylesheet that is named
 * before the picture begins, and what HTML fetches by other names than `src`. Nothing that the
 * library writes today has any of them.
 */
export function inert(svg: string): string {
  const picture = new DOMParser().parseFromString(svg, "image/svg+xml");
  if (picture.querySelector("parsererror")) throw new Error("The picture cannot be read");
  for (const element of picture.querySelectorAll("*")) {
    if (isLive(element)) {
      element.remove();
      continue;
    }
    for (const attribute of [...element.attributes]) {
      if (leads(element, attribute)) element.removeAttributeNode(attribute);
    }
    if (element.localName === "style" && FETCHES.test(element.textContent)) element.remove();
  }
  return new XMLSerializer().serializeToString(picture);
}
