import type { Editor } from "@tiptap/core";
import { DOMSerializer, Fragment, type Node } from "@tiptap/pm/model";
import { useEffect, useRef } from "react";

interface SuggestedProps {
  editor: Editor;
  nodes: readonly Node[];
  isWriting: boolean;
}

/** The nodes as the page writes them, and nothing of them alive: no field, no menu, and no link that is followed by a slip. */
export function domOf(editor: Editor, nodes: readonly Node[]): DocumentFragment {
  const made = DOMSerializer.fromSchema(editor.schema).serializeFragment(
    Fragment.fromArray([...nodes]),
    {
      document,
    },
  );
  const page = document.createDocumentFragment();
  page.append(made);
  for (const link of page.querySelectorAll("a")) link.removeAttribute("href");
  return page;
}

/** The text that is suggested, as it would be on the page. Its end stays in view while it is written. */
export function Suggested({ editor, nodes, isWriting }: SuggestedProps) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const place = box.current;
    if (place === null) return;
    place.replaceChildren(domOf(editor, nodes));
    if (isWriting) place.scrollTop = place.scrollHeight;
  }, [editor, nodes, isWriting]);
  return (
    <div
      ref={box}
      role="group"
      aria-label="The suggestion"
      aria-busy={isWriting}
      // It scrolls, so the keyboard has to get into it.
      tabIndex={-1}
      className="hp-text"
    />
  );
}
