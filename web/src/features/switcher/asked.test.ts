import { describe, expect, it } from "vitest";

import { chips, knownIn } from "@/features/search";
import { buildTree } from "@/features/tree";
import { testId } from "@/test/ids";
import { aNode, aSpace } from "@/test/pages";

import { Asked } from "./asked";

const work = { id: testId("TagId", 1), name: "work" };
const pages = [aNode(1, { title: "Kitchen" })];
const sources = { tree: buildTree(pages), spaces: [aSpace(1)], me: testId("UserId", 1) };
const known = knownIn({ sources, tags: [work], people: [], onScreen: null });

/** What is asked, by somebody who knows the tags. `|` marks the caret. */
function asking() {
  const asked = new Asked();
  asked.relearn(known);
  const type = (marked: string) => {
    const caret = marked.includes("|") ? marked.indexOf("|") : marked.length;
    asked.read(marked.replace("|", ""), caret);
  };
  /** The box with the caret where it is put, or without one when it is left alone. */
  const box = () =>
    asked.caret === null
      ? asked.box
      : `${asked.box.slice(0, asked.caret)}|${asked.box.slice(asked.caret)}`;
  return { asked, type, box, labels: () => asked.chips.map(({ label }) => label) };
}

describe("what is asked", () => {
  it("is the words, with the filters that were written among them taken out", () => {
    const { asked, type, labels } = asking();
    type("garden tag:work plan");
    expect([asked.box, asked.words, labels()]).toEqual([
      "garden plan",
      "garden plan",
      ["Tag: work"],
    ]);
    expect(asked.question()).toEqual({
      text: "garden plan",
      filters: [{ filter: "tag", tag_id: work.id }],
    });
  });

  it("is the same question with a space at the end, and another with the next letter", () => {
    const { asked, type } = asking();
    type("garden");
    const first = asked.question();
    type("garden ");
    expect(asked.question()).toEqual(first);
    expect(asked.box).toBe("garden ");
    type("garden p");
    expect(asked.question()).not.toEqual(first);
  });

  it("is nothing while a filter is being typed, and nothing for actions", () => {
    const { asked, type } = asking();
    type("garden tag:w");
    expect(asked.question()).toBeNull();
    expect(asked.local()).toBe(false);
    type("> tag:work dark");
    expect([asked.box, asked.chips, asked.open, asked.question()]).toEqual([
      "> tag:work dark",
      [],
      null,
      null,
    ]);
  });

  it("holds twenty filters, which is as many as the server takes", () => {
    const { asked, type, labels } = asking();
    const tags = Array.from({ length: 25 }, (_, at) => ({
      id: testId("TagId", at + 1),
      name: `tag${at + 1}`,
    }));
    asked.relearn(knownIn({ sources, tags, people: [], onScreen: null }));
    type(`${tags.map(({ name }) => `tag:${name}`).join(" ")} `);
    const first = tags.slice(0, 20).map(({ name }) => `Tag: ${name}`);
    expect(labels()).toEqual(first);
    asked.addChip(chips.titleOnly());
    expect(labels()).toEqual(first);
  });

  it("holds one span of days of a kind, the one that was written last", () => {
    const { asked, type, labels } = asking();
    type("edited:week tag:work edited:month created:today edited:week soup");
    expect(labels()).toEqual(["Tag: work", "Created today", "Edited in the last 7 days"]);
    type("edited:today soup");
    expect(labels()).toEqual(["Tag: work", "Created today", "Edited today"]);
    expect(asked.words).toBe("soup");
  });
});

describe("the caret", () => {
  it("is left alone while the box holds what was typed", () => {
    const { asked, type } = asking();
    type("garden| plan");
    expect(asked.caret).toBeNull();
  });

  it("is put where a filter was taken out of the text", () => {
    const { type, box } = asking();
    type("garden tag:work |plan");
    expect(box()).toBe("garden |plan");
    type("tag:work |plan");
    expect(box()).toBe("|plan");
  });
});

describe("a filter that is being typed", () => {
  it("is taken back by itself, and the words stay with the caret where it stood", () => {
    const { asked, type, box } = asking();
    type("quarterly numbers");
    asked.startFilter("tag");
    expect(box()).toBe("quarterly numbers tag:|");
    expect(asked.cancelOpen()).toBe(true);
    expect(box()).toBe("quarterly numbers |");
    expect(asked.cancelOpen()).toBe(false);
  });

  it("becomes a chip where it stands, also between two words", () => {
    const { asked, type, box, labels } = asking();
    type("garden tag:w| plan");
    expect(asked.open).toMatchObject({ kind: "tag", typed: "w", at: 7 });
    asked.addChip(chips.tag(work));
    expect(box()).toBe("garden |plan");
    expect(labels()).toEqual(["Tag: work"]);
  });

  it("is begun by its button after the words, and in place of one that was being typed", () => {
    const { asked, type } = asking();
    asked.startFilter("tag");
    expect(asked.box).toBe("tag:");
    type("garden tag:w");
    asked.startFilter("by");
    expect(asked.box).toBe("garden by:");
  });
});

describe("what the filters can name, learnt later", () => {
  it("says whether what is in the box reads differently with it", () => {
    const asked = new Asked();
    asked.relearn(knownIn({ sources, tags: "loading", people: [], onScreen: null }));
    asked.read("tag:work zebra");
    expect([asked.waits(), asked.question(), asked.box]).toEqual([true, null, "tag:work zebra"]);
    expect(asked.relearn(known)).toBe(true);
    expect([asked.waits(), asked.box, asked.caret]).toEqual([false, "zebra", 5]);
    expect(asked.relearn(known)).toBe(false);
  });

  it("is waited for by a filter that is being typed, too", () => {
    const asked = new Asked();
    asked.relearn(knownIn({ sources, tags: "loading", people: [], onScreen: null }));
    asked.read("tag:wo");
    expect(asked.waits()).toBe(true);
    asked.relearn(known);
    expect(asked.waits()).toBe(false);
  });
});

describe("closing", () => {
  it("forgets the text and the filters", () => {
    const { asked, type } = asking();
    type("tag:work zebra tag:w");
    asked.close();
    expect([asked.box, asked.words, asked.chips, asked.open, asked.caret]).toEqual([
      "",
      "",
      [],
      null,
      null,
    ]);
  });
});
