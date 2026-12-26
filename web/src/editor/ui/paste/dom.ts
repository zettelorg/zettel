/** The elements below `root` that match, as a list that stays the same while they are changed. */
export const all = (root: ParentNode, selector: string): HTMLElement[] => [
  ...root.querySelectorAll<HTMLElement>(selector),
];

/** Puts what an element holds in its place. */
export function unwrap(element: Element): void {
  element.replaceWith(...element.childNodes);
}

/** A new element with what `from` held. `from` itself is left where it is, empty. */
export function holding(from: Element, tag: string): HTMLElement {
  const element = from.ownerDocument.createElement(tag);
  element.append(...from.childNodes);
  return element;
}

/** The names of an element's classes, in lower case. */
export const classesOf = (element: Element): string[] =>
  [...element.classList].map((name) => name.toLowerCase());

/** What an element says in its `style` attribute, as it was written. */
export const styleText = (element: Element): string => element.getAttribute("style") ?? "";

/** Whether the text of an element is nothing but white space. */
export const isBlank = (element: Element): boolean =>
  element.textContent.replace(/[\s\u00a0]/gu, "") === "";

/** What makes a block of ours when it is pasted. */
export const BLOCKS =
  "p, li, h1, h2, h3, h4, h5, h6, pre, hr, table, blockquote, div[data-kind], div[data-type]";

/** What makes text stand in a block of its own. */
export const BLOCK_PARTS = `${BLOCKS}, ul, ol, div, details, figure, aside, section, article`;
