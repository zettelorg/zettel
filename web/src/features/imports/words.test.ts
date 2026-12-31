import { describe, expect, it } from "vitest";

import { problemWords } from "./problem-words";
import { skipWords, typeName } from "./note-words";
import { warningGroups, warningWords } from "./words";

describe("the words of an import", () => {
  it("call the types of notes by what they are, and an unknown one by Trilium's name", () => {
    expect(typeName("text")).toBe("Text notes");
    expect(typeName("mindMap")).toBe("Mind maps");
    expect(typeName("geoMap")).toBe("Notes of the type “geoMap”");
    expect(typeName("")).toBe("Notes without a type");
    // A name that an object has by itself is no type.
    expect(typeName("constructor")).toBe("Notes of the type “constructor”");
  });

  it("put every warning under a heading that is shown", () => {
    const shown = new Set(warningGroups.map(({ group }) => group));
    for (const { group } of Object.values(warningWords)) expect(shown).toContain(group);
    expect(shown.size).toBe(warningGroups.length);
  });

  it("are whole sentences, and never an id of the server's", () => {
    const all = [
      ...Object.values(skipWords),
      ...Object.values(warningWords).map(({ what }) => what),
      ...Object.values(problemWords).flatMap(({ title, text }) => [`${title}.`, text]),
    ];
    for (const words of all) {
      expect(words).toMatch(/^[A-Z].*\.$/s);
      expect(words).not.toMatch(/[a-z]_[a-z]/);
      // No dash that stands for a pause.
      expect(words).not.toContain("—");
    }
  });

  it("say after a failure whether the same file is worth another try", () => {
    expect(problemWords.interrupted.again).toBe("same_file");
    expect(problemWords.wrong_format.again).toBe("new_export");
    expect(problemWords.no_room.again).toBe("ask_admin");
  });
});
