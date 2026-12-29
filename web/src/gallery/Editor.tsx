import { Editor } from "@tiptap/core";
import { useEffect, useRef } from "react";
import * as Y from "yjs";

import { createBody, openBody, pageBodyOptions } from "../editor/collab/body";
import type { MergeGuard } from "../editor/collab/mergeGuard";
import { storedPage } from "../editor/fuzz/seed";
import { blockUi } from "../editor/ui";
import { demoFiles, demoLinks, demoPages } from "./editor-host";
import { linksPage, longPage, samplePage } from "./editor-pages";
import { galleryParam } from "./parts";

/**
 * The page to begin with: `?page=long&blocks=2000`, `?page=empty`, `?page=links` with every state of
 * a link that is shown as something else, or one with every block.
 */
function firstPage(): Uint8Array {
  const asked = galleryParam("page");
  if (asked === "empty") return storedPage([]);
  if (asked === "links") return storedPage(linksPage);
  if (asked === "long") return storedPage(longPage(Number(galleryParam("blocks") ?? 2000)));
  return storedPage(samplePage);
}

/**
 * `?room=name`: every tab of this browser with the same room edits the same page, each through its
 * own guard, as people on a server would. A tab that opens later asks the others for what it missed.
 */
function share(doc: Y.Doc, guard: MergeGuard, room: string): () => void {
  const channel = new BroadcastChannel(`zettel-editor-${room}`);
  const send = (update: Uint8Array) => channel.postMessage(update);
  doc.on("update", (update: Uint8Array, _origin: unknown, _doc: Y.Doc, tr: Y.Transaction) => {
    if (tr.local) send(update);
  });
  channel.onmessage = ({ data }: MessageEvent<unknown>) => {
    if (data === "hello") send(Y.encodeStateAsUpdate(doc));
    else if (data instanceof Uint8Array) guard.applyBatch([data], channel);
  };
  channel.postMessage("hello");
  return () => channel.close();
}

/**
 * What is drawn around the blocks. `?fail=1`: the first upload fails, to see what that looks like.
 * `?ui=off`: nothing is drawn around them, to measure what a key press costs without it.
 */
function around() {
  if (galleryParam("ui") === "off") return [];
  return blockUi({
    pages: demoPages(),
    files: demoFiles(Number(galleryParam("fail") ?? 0)),
    links: demoLinks(galleryParam("links")),
  });
}

function open(element: HTMLElement): () => void {
  const doc = createBody(null);
  Y.applyUpdate(doc, firstPage());
  const { guard, extensions } = openBody(doc);
  const editor = new Editor({
    ...pageBodyOptions,
    element,
    // `?level=view`: the page as somebody sees it who may only read it.
    editable: galleryParam("level") !== "view",
    extensions: [...extensions, ...around()],
  });
  // Browser tests and the console reach the editor through this.
  Object.assign(window, { zettelEditor: editor });
  const room = galleryParam("room");
  const leave = room === null ? () => undefined : share(doc, guard, room);
  return () => {
    leave();
    editor.destroy();
  };
}

/**
 * The editor on a document of its own, without a server: `/__gallery?view=editor`. It is where the
 * blocks are looked at and where the browser tests run until a page has its text.
 */
export function EditorDemo() {
  const place = useRef<HTMLDivElement>(null);
  useEffect(() => (place.current ? open(place.current) : undefined), []);
  return (
    <main className="h-full overflow-y-auto" dir={galleryParam("dir") === "rtl" ? "rtl" : "ltr"}>
      <div className="mx-auto max-w-measure px-gutter pt-12 pb-40">
        <h1 className="mb-6 text-title leading-tight font-bold tracking-title">Blocks</h1>
        <div ref={place} />
      </div>
    </main>
  );
}
