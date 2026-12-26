import { parseHref } from "../../schema/href";
import { all, isBlank, unwrap } from "./dom";

/** What is no text of the page: code, styles, controls, and the buttons a site draws around it. */
const NOT_TEXT = [
  "script, style, meta, link, title, head, noscript, template",
  "svg, canvas, iframe, object, embed, audio, video",
  "input, button, select, textarea",
  "clipboard-copy, .zeroclipboard-container, a.anchor",
  "br.Apple-interchange-newline",
].join(", ");

function removeComments(root: HTMLElement): void {
  const walker = root.ownerDocument.createTreeWalker(root, NodeFilter.SHOW_COMMENT);
  const comments: Node[] = [];
  while (walker.nextNode()) comments.push(walker.currentNode);
  for (const comment of comments) comment.parentNode?.removeChild(comment);
}

/**
 * Word ends every paragraph with `<o:p>` and draws pictures a second time as `<v:shape>`. Neither
 * holds text of the page.
 */
function removeOfficeParts(root: HTMLElement): void {
  for (const element of all(root, "*")) {
    if (/^[ov]:/u.test(element.localName)) element.remove();
  }
  // A blank line in Word is a paragraph that held nothing but `<o:p>`.
  for (const paragraph of all(root, 'p[class^="Mso"]')) {
    if (isBlank(paragraph) && paragraph.querySelector("img, br") === null) paragraph.remove();
  }
}

/**
 * A picture from the web is never loaded: it becomes a link to its address, with its description
 * as the words. One whose address a link may not have goes, and leaves its description to a link
 * that is around it.
 */
function replaceImage(image: HTMLElement): void {
  const href = parseHref(image.getAttribute("src"));
  const label = image.getAttribute("alt")?.trim() ?? "";
  const words = label === "" ? (href ?? "") : label;
  if (image.closest("a[href]")) {
    image.replaceWith(words);
    return;
  }
  if (href === null) {
    dropFromParagraph(image);
    return;
  }
  const link = image.ownerDocument.createElement("a");
  link.setAttribute("href", href);
  link.textContent = words;
  image.replaceWith(link);
}

/** Takes a picture away, and the paragraph with it when it held nothing else. */
function dropFromParagraph(image: HTMLElement): void {
  const paragraph = image.closest("p");
  image.remove();
  if (paragraph && isBlank(paragraph) && paragraph.querySelector("br") === null) paragraph.remove();
}

/** A line break between two blocks is an empty block to nobody. */
function removeBreaksBetweenBlocks(root: HTMLElement): void {
  for (const element of all(root, ":scope > br")) element.remove();
}

/**
 * Google Docs puts everything in one `<b>` that says it is not bold. Some programs read it as bold
 * all the same, and a break at its end is a block to us.
 */
function unwrapDocs(root: HTMLElement): void {
  for (const wrapper of all(root, 'b[id^="docs-internal-guid"]')) unwrap(wrapper);
}

/** Takes away everything that is no content, before anything is read. */
export function removeJunk(root: HTMLElement): void {
  removeComments(root);
  for (const element of all(root, NOT_TEXT)) element.remove();
  removeOfficeParts(root);
  unwrapDocs(root);
  for (const image of all(root, "img")) replaceImage(image);
  for (const emoji of all(root, "g-emoji")) unwrap(emoji);
  removeBreaksBetweenBlocks(root);
}
