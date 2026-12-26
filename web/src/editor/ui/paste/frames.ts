import { colourIn } from "./colours";
import { all, BLOCK_PARTS, BLOCKS, holding, unwrap } from "./dom";

/** Marks what stands below a block and belongs to it. Gone again before the HTML is read. */
const DEEPER = "data-deeper";

/** A block of ours of that kind, with the inline content of `from`. */
function line(from: Element, kind: string): HTMLElement {
  const block = holding(from, "div");
  block.dataset["kind"] = kind;
  return block;
}

/** What is left in `from`, as the children of the block before it. Loose text gets a paragraph. */
function below(from: Element): HTMLElement {
  const children = holding(from, "div");
  children.setAttribute(DEEPER, "");
  for (const node of [...children.childNodes]) {
    if (node.nodeType !== Node.TEXT_NODE || (node.nodeValue ?? "").trim() === "") continue;
    const paragraph = from.ownerDocument.createElement("p");
    node.replaceWith(paragraph);
    paragraph.append(node);
  }
  return children;
}

/** `<details>`: its summary is the toggle, and everything else is what it hides. */
function readToggles(root: HTMLElement): void {
  // Notion's files put each toggle in a list of one item.
  for (const list of all(root, "ul.toggle")) {
    for (const item of all(list, ":scope > li")) unwrap(item);
    unwrap(list);
  }
  for (const details of all(root, "details")) {
    const summary = details.querySelector(":scope > summary");
    if (!summary) {
      unwrap(details);
      continue;
    }
    const toggle = line(summary, "toggle");
    summary.remove();
    details.replaceWith(toggle, below(details));
  }
}

const CALLOUTS = 'aside, figure.callout, div.markdown-alert, [class~="admonition"]';

/** The child of `parent` that `element` is, or is in. */
function childWith(parent: Element, element: Element): Element {
  let child = element;
  while (child.parentElement && child.parentElement !== parent) child = child.parentElement;
  return child;
}

/** The text of a callout as its program wraps it, without the icon and the title it draws itself. */
function calloutBody(callout: HTMLElement): { body: Element; icon: string } {
  const icon = callout.querySelector(".icon");
  const drawn = icon?.textContent.trim() ?? "";
  // In Notion's files the icon stands in a block of its own, before the block with the text.
  if (icon) childWith(callout, icon).remove();
  for (const title of all(callout, ".markdown-alert-title")) title.remove();
  const only = callout.children.length === 1 ? callout.firstElementChild : null;
  return { body: only?.localName === "div" ? only : callout, icon: drawn };
}

const EMOJI = /^\s*(\p{Extended_Pictographic}\S*)\s+/u;

/** An emoji that begins the text is the icon: copied from Notion, a callout has no other. */
function leadingIcon(block: HTMLElement): string {
  const first = block.firstChild;
  const match = first?.nodeType === Node.TEXT_NODE ? EMOJI.exec(first.nodeValue ?? "") : null;
  if (!first || !match) return "";
  first.nodeValue = (first.nodeValue ?? "").slice(match[0].length);
  return match[1] ?? "";
}

/** The first paragraph is the callout; what follows stands below it, inside it. */
function readCallout(callout: HTMLElement): void {
  const colour = colourIn(callout.className);
  const { body, icon } = calloutBody(callout);
  const first = body.firstElementChild;
  const isPlain = body.querySelector(BLOCK_PARTS) === null;
  const head = isPlain ? body : first?.localName === "p" ? first : null;
  const block = head
    ? line(head, "callout")
    : line(body.ownerDocument.createElement("p"), "callout");
  if (head && head !== body) head.remove();
  if (colour) block.dataset["color"] = colour;
  const shown = icon === "" ? leadingIcon(block) : icon;
  if (shown !== "") block.dataset["icon"] = shown;
  callout.replaceWith(block, ...(isPlain ? [] : [below(body)]));
}

/** As the schema counts it: the lists around an element, less one. */
function listDepth(element: Element): number {
  let depth = -1;
  for (let parent = element.parentElement; parent; parent = parent.parentElement) {
    if (parent.localName === "ul" || parent.localName === "ol") depth++;
  }
  return Math.max(depth, 0);
}

function deeperAround(element: Element): number {
  let count = 0;
  for (let parent = element.parentElement; parent; parent = parent.parentElement) {
    if (parent.hasAttribute(DEEPER)) count++;
  }
  return count;
}

/**
 * Our blocks are a flat list, and a child is a block with a larger indent. Everything that stands
 * below a toggle or in a callout is told its depth, and the wrappers that said so go.
 */
function settleIndents(root: HTMLElement): void {
  for (const block of all(root, BLOCKS)) {
    const deeper = deeperAround(block);
    if (deeper === 0) continue;
    const own = block.dataset["indent"];
    const base = own === undefined ? listDepth(block) : Number(own);
    block.dataset["indent"] = String(base + deeper);
  }
  for (const wrapper of all(root, `[${DEEPER}]`)) unwrap(wrapper);
}

/** Toggles and callouts with what is in them, as blocks of ours with their children below. */
export function readFrames(root: HTMLElement): void {
  // What Notion's files put below a list item.
  for (const indented of all(root, "li > div.indented")) indented.setAttribute(DEEPER, "");
  readToggles(root);
  for (const callout of all(root, CALLOUTS)) readCallout(callout);
  settleIndents(root);
}
