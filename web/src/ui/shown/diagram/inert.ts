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
 * Makes a picture inert. **A drawing has nothing in it that runs or holds another document, and
 * names no address but its own parts**, whatever its source says and whatever the library writes
 * one day: no script, no handler, no frame, no object, no HTML of its own, no link and nothing to
 * fetch. Shown as an image none of that would do anything. The same picture, copied or opened by
 * itself, is a document, and there it would.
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
