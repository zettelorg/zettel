import { describe, expect, it } from "vitest";
import * as Y from "yjs";

import { bodyOf } from "../collab/body";
import type { ClientOptions } from "../fuzz/client";
import { closeClientsAfterEach, openBlocks } from "../fuzz/pair";
import { block } from "../fuzz/seed";

closeClientsAfterEach();

/** A page to which a newer version of the app adds a block. */
function openWith(name: string, without: ClientOptions["without"] = []) {
  const client = openBlocks([block("x", "one")], { without });
  const newer = new Y.Doc();
  Y.applyUpdate(newer, Y.encodeStateAsUpdate(client.doc));
  const added = new Y.XmlElement(name);
  added.setAttribute("kind", "poll");
  bodyOf(newer).insert(1, [added]);
  client.receive([Y.encodeStateAsUpdate(newer)]);
  return { client, stored: bodyOf(client.doc).toJSON() };
}

describe("a tab with an older schema", () => {
  it("keeps an unknown kind and shows a paragraph", () => {
    const { client, stored } = openWith("textBlock");
    expect(stored).toContain('kind="poll"');
    expect(client.editor.view.dom.querySelectorAll('[data-kind="paragraph"]')).toHaveLength(2);
    expect(client.editor.view.editable).toBe(true);
  });

  it("keeps an unknown node and stops editing, where the binding would delete it for everybody", () => {
    expect(openWith("poll", ["contentCheck"]).stored).not.toContain("poll");
    const { client, stored } = openWith("poll");
    expect(stored).toContain("poll");
    expect(client.contentErrors).toHaveLength(1);
    expect(client.editor.view.editable).toBe(false);
  });
});
