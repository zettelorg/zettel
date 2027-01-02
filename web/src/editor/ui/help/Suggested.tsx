import type { Editor } from "@tiptap/core";
import { DOMSerializer, Fragment, type Node } from "@tiptap/pm/model";
import { type RefObject, useEffect } from "react";

import { parseId } from "@/api/boundary";

import { type PageDirectory, shownTitle } from "../pages/directory";
import { SOMEBODY } from "../people/directory";

/** What stands for a node that is no text, as whoever reads it sees it: the suggestion has ids alone. */
function nameOf({ type, attrs }: Node, names: PageDirectory | null): string {
  switch (type.name) {
    case "mention": {
      const id = parseId("UserId", String(attrs["userId"]));
      return `@${(id && names?.people?.find(id)) ?? SOMEBODY}`;
    }
    case "pageLink":
    case "pageBlock":
    case "databaseBlock":
      return titleOf(attrs["pageId"], names);
    case "image":
      return String(attrs["alt"] ?? "");
    case "file":
      return String(attrs["name"] ?? "");
    default:
      return "\n";
  }
}

function titleOf(pageId: unknown, names: PageDirectory | null): string {
  const id = parseId("PageId", String(pageId));
  return shownTitle(id === null ? null : (names?.find(id) ?? null));
}

/** The words of a block, for the clipboard. */
export const wordsOf = (node: Node, names: PageDirectory | null): string =>
  node.isLeaf
    ? nameOf(node, names)
    : node.textBetween(0, node.content.size, "\n", (leaf) => nameOf(leaf, names));

/** The nodes as the page writes them, and nothing of them alive: no field, no menu, and no link that is followed by a slip. */
export function domOf(
  editor: Editor,
  nodes: readonly Node[],
  names: PageDirectory | null,
): DocumentFragment {
  const serializer = DOMSerializer.fromSchema(editor.schema);
  const page = document.createDocumentFragment();
  page.append(serializer.serializeFragment(Fragment.fromArray([...nodes]), { document }));
  for (const link of page.querySelectorAll("a")) link.removeAttribute("href");
  // In the order in which the nodes stand, which is that of what was made of them.
  const shown = page.querySelectorAll(
    "[data-user-id], [data-page-id], [data-type='image'], [data-type='file']",
  );
  const named: string[] = [];
  for (const node of nodes) {
    const add = (one: Node) => {
      const isNamed =
        one.isLeaf && !one.isText && !["hardBreak", "divider", "contents"].includes(one.type.name);
      if (isNamed) named.push(nameOf(one, names));
    };
    add(node);
    node.descendants(add);
  }
  shown.forEach((element, n) => {
    element.textContent = named[n] ?? "";
  });
  return page;
}

interface SuggestedProps {
  boxRef: RefObject<HTMLDivElement | null>;
  editor: Editor;
  names: PageDirectory | null;
  nodes: readonly Node[];
  isWriting: boolean;
}

/** The text that is suggested, as it would be on the page. Its end stays in view while it is written. */
export function Suggested({ boxRef, editor, names, nodes, isWriting }: SuggestedProps) {
  useEffect(() => {
    const place = boxRef.current;
    if (place === null) return;
    // It scrolls, and the arrow keys do that for whoever is in it.
    place.tabIndex = 0;
    const draw = () => place.replaceChildren(domOf(editor, nodes, names));
    draw();
    if (isWriting) place.scrollTop = place.scrollHeight;
    // A name can come later than the suggestion that has it.
    const ends = [names?.subscribe(draw), names?.people?.subscribe(draw)];
    return () => ends.forEach((end) => end?.());
  }, [boxRef, editor, names, nodes, isWriting]);
  return (
    <div
      ref={boxRef}
      role="group"
      aria-label="The suggestion"
      aria-busy={isWriting}
      className="hp-text"
    />
  );
}
