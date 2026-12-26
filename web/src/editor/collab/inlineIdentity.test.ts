import { expect, it } from "vitest";

import { select } from "../fuzz/client";
import { closeClientsAfterEach, Pair } from "../fuzz/pair";
import { block } from "../fuzz/seed";

closeClientsAfterEach();

const link = (pageId: string) => ({ type: "pageLink", attrs: { pageId } });

it("a page link put in front of another one outlives the other one", () => {
  const outcome = [["inlineIdentity"] as const, []].map((without) => {
    const pair = new Pair([block("x", "")], { without });
    select(pair.a, 0, 0);
    pair.a.editor.commands.insertContent(link("old"));
    pair.sync();
    select(pair.a, 0, 0, 1);
    pair.a.editor.commands.deleteSelection();
    select(pair.b, 0, 0);
    pair.b.editor.commands.insertContent(link("new"));
    pair.merged();
    const links = pair.a.editor.state.doc.firstChild?.children ?? [];
    return links.some(({ attrs }) => attrs["pageId"] === "new");
  });
  expect(outcome).toEqual([false, true]);
});
