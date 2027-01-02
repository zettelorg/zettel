import { Editor } from "@tiptap/core";
import { act } from "@testing-library/react";
import { afterEach } from "vitest";
import * as Y from "yjs";

import { openBody, pageBodyOptions } from "../../collab/body";
import { madeId } from "../../schema/ids";
import type { Tokenize } from "@/ui/shown/code/tokens";

import { BlockPortals, createPortals } from "../blocks/portals";
import { BlockViews } from "../blocks/views";
import { sharedFormat } from "../format/lazy";
import { Layer } from "../layer";
import { type OpenPage, pageFrom } from "../testing";
import { SelectText } from "../text/selectText";
import { codeBlockView } from "./CodeBlockView";
import { codeColours } from "./colours";
import { codeHighlight } from "./highlight";
import { CodeKeys } from "./keys";

const open: OpenPage[] = [];

/** For a test that opens very many. */
export function closeCodePages(): void {
  act(() => {
    for (const { editor, doc } of open.splice(0)) {
      editor.destroy();
      doc.destroy();
    }
  });
  document.body.replaceChildren();
}

/** Closes the pages of each test of the file that calls it. */
export function closeCodePagesAfterEach(): void {
  afterEach(closeCodePages);
}

interface CodePageOptions {
  clientId?: number;
  /** Fetches the grammars, in place of the way that every page has. */
  load?: () => Promise<Tokenize>;
}

function openStored(page: Uint8Array, { clientId = 100, load }: CodePageOptions): OpenPage {
  const doc = new Y.Doc();
  doc.clientID = clientId;
  Y.applyUpdate(doc, page);
  let created = 0;
  const { guard, extensions } = openBody(doc, () => madeId(`n${clientId}-${created++}`));
  const portals = createPortals();
  const element = document.createElement("div");
  document.body.append(element);
  const made: Editor[] = [];
  act(() => {
    const all = [
      ...extensions,
      BlockViews.configure({
        more: { codeBlock: codeBlockView(portals, { format: sharedFormat }) },
      }),
      load ? codeHighlight(async (editor) => codeColours(editor, await load())) : codeHighlight(),
      CodeKeys,
      SelectText,
      Layer.configure({
        parts: [{ name: "blocks", Part: () => <BlockPortals portals={portals} /> }],
      }),
    ];
    made.push(new Editor({ ...pageBodyOptions, element, extensions: all }));
  });
  const [editor] = made;
  if (!editor) throw new Error("The editor did not open");
  const opened = { editor, doc, guard };
  open.push(opened);
  return opened;
}

/** A page whose code blocks are drawn as a person sees them. Lines as in `openPage`. */
export const openCodePage = (lines: readonly string[], options: CodePageOptions = {}): OpenPage =>
  openStored(pageFrom(lines), options);

/** Two people on one page with code. Each edits alone until `sync`. */
export function openCodePair(lines: readonly string[]) {
  const page = pageFrom(lines);
  const a = openStored(page, { clientId: 100 });
  const b = openStored(page, { clientId: 200 });
  const outbox: { a: Uint8Array[]; b: Uint8Array[] } = { a: [], b: [] };
  const collect = (from: OpenPage, into: Uint8Array[]) => {
    from.doc.on("update", (bytes: Uint8Array, _origin: unknown, _doc: Y.Doc, tr: Y.Transaction) => {
      if (tr.local) into.push(bytes);
    });
  };
  collect(a, outbox.a);
  collect(b, outbox.b);
  const sync = () => {
    while (outbox.a.length + outbox.b.length > 0) {
      const [fromA, fromB] = [outbox.a.splice(0), outbox.b.splice(0)];
      act(() => {
        for (const update of fromA) b.guard.applyBatch([update], "remote");
        for (const update of fromB) a.guard.applyBatch([update], "remote");
      });
    }
  };
  return { a, b, sync };
}
