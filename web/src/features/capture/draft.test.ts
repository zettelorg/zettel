import { describe, expect, it } from "vitest";

import { eraseStored, readStored, writeStored } from "@/lib/storage";
import { testId } from "@/test/ids";

import { EMPTY, isEmpty, readDraft, writeDraft, type Draft } from "./draft";

const begun = {
  workspace: testId("WorkspaceId", 1),
  page: testId("PageId", 7),
  title: "Milk",
  sent: ["Milk\nBread"],
};
const draft: Draft = { title: "Shopping", text: "Milk\nBread", begun: null };

describe("the draft of a note", () => {
  it("is read as it was kept, with the page that was begun for it", () => {
    writeDraft({ ...draft, begun });
    expect(readDraft()).toEqual({ ...draft, begun });
  });

  it("is empty until something is kept, and for what this did not write", () => {
    expect(readDraft()).toEqual(EMPTY);
    for (const kept of ["", "{", "null", "[]", "7", '"text"', '{"title":7,"text":null}']) {
      writeStored("capture-draft", kept);
      expect(readDraft(), kept).toEqual(EMPTY);
    }
  });

  it.each([
    { workspace: "family", page: begun.page },
    { workspace: begun.workspace, page: "../../admin" },
    { workspace: begun.workspace },
    "a page",
    null,
  ])("forgets a page whose ids are none: %j", (kept) => {
    writeStored("capture-draft", JSON.stringify({ ...draft, begun: kept }));
    expect(readDraft()).toEqual(draft);
  });

  it.each([[undefined], ["Milk"], [{ 0: "Milk" }], [["Milk", 7, null, ["Bread"]]]])(
    "takes of the texts that were sent only what is a text: %j",
    (sent) => {
      writeStored("capture-draft", JSON.stringify({ ...draft, begun: { ...begun, sent } }));
      const texts = Array.isArray(sent) ? ["Milk"] : [];
      expect(readDraft()).toEqual({ ...draft, begun: { ...begun, sent: texts } });
    },
  );

  it("is forgotten once nothing is in it, and kept while a page waits for its text", () => {
    writeDraft(draft);
    expect(readStored("capture-draft")).not.toBeNull();
    writeDraft({ title: " ", text: "\n", begun: null });
    expect(readStored("capture-draft")).toBeNull();
    expect(isEmpty({ ...EMPTY, begun })).toBe(false);
  });

  it("goes with everything else of the person when they sign out", () => {
    writeDraft(draft);
    eraseStored();
    expect(readDraft()).toEqual(EMPTY);
  });
});
