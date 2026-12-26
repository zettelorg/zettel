import { describe, expect, it } from "vitest";

import { othersLine, waitingFor } from "./Notices";

const nothing = { pages: 0, uploads: 0, silent: 0 };

describe("what signing out waits for, beside the words of this tab", () => {
  it("is nothing when only words are unsaved here", () => {
    expect(waitingFor({ uploads: 0, elsewhere: nothing })).toEqual([]);
  });

  it("names the files of this tab that are on their way", () => {
    expect(waitingFor({ uploads: 1, elsewhere: nothing })).toEqual([
      "1 file is still on the way to the server.",
    ]);
    expect(waitingFor({ uploads: 3, elsewhere: nothing })).toEqual([
      "3 files are still on the way to the server.",
    ]);
  });

  it("says that another tab has unsaved changes, and files on their way", () => {
    expect(waitingFor({ uploads: 0, elsewhere: { pages: 2, uploads: 1, silent: 0 } })).toEqual([
      "Another tab of this browser has changes that are not saved yet.",
      "In another tab, 1 file is still on the way to the server.",
    ]);
  });
});

describe("changes without words to show", () => {
  it("are counted, in the singular and the plural", () => {
    expect(othersLine(0)).toBeNull();
    expect(othersLine(1)).toBe(
      "1 other change may not have been saved: text that was moved, deleted or formatted.",
    );
    expect(othersLine(3)).toBe(
      "3 other changes may not have been saved: text that was moved, deleted or formatted.",
    );
  });
});
