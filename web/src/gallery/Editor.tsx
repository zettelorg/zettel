import { Editor } from "@tiptap/core";
import { useEffect, useRef } from "react";
import * as Y from "yjs";

import { createBody, openBody, pageBodyOptions } from "../editor/collab/body";
import { storedPage } from "../editor/fuzz/seed";
import { blockUi } from "../editor/ui";
import { galleryParam } from "./parts";
import { longPage, samplePage } from "./editor-pages";

/** The page to begin with: `?page=long&blocks=2000`, `?page=empty`, or one with every block. */
function firstPage(): Uint8Array {
  const asked = galleryParam("page");
  if (asked === "empty") return storedPage([]);
  if (asked === "long") return storedPage(longPage(Number(galleryParam("blocks") ?? 2000)));
  return storedPage(samplePage);
}

function open(element: HTMLElement): Editor {
  const doc = createBody(null);
  Y.applyUpdate(doc, firstPage());
  const { extensions } = openBody(doc);
  const editor = new Editor({
    ...pageBodyOptions,
    element,
    extensions: [...extensions, ...blockUi()],
  });
  // Browser tests and the console reach the editor through this.
  Object.assign(window, { zettelEditor: editor });
  return editor;
}

/**
 * The editor on a document of its own, without a server: `/__gallery?view=editor`. It is where the
 * blocks are looked at and where the browser tests run until a page has its text.
 */
export function EditorDemo() {
  const place = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!place.current) return;
    const editor = open(place.current);
    return () => editor.destroy();
  }, []);
  return (
    <main className="h-full overflow-y-auto" dir={galleryParam("dir") === "rtl" ? "rtl" : "ltr"}>
      <div className="mx-auto max-w-measure px-gutter pt-12 pb-40">
        <h1 className="mb-6 text-title leading-tight font-bold tracking-title">Blocks</h1>
        <div ref={place} />
      </div>
    </main>
  );
}
