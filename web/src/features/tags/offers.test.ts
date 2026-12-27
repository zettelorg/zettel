import { describe, expect, it } from "vitest";

import type { Tag } from "@/api/types";
import { testId } from "@/test/ids";

import { colorFor } from "./names";
import { offersFor, type Offer } from "./offers";

const tag = (n: number, name: string): Tag => ({ id: testId("TagId", n), name, color: "green" });
const recipes = tag(1, "Recipes");
const reading = tag(2, "To read");
const cafe = tag(3, "Caf\u00e9s");
const record = tag(4, "Record");
const all = [cafe, reading, recipes, record];

const said = (offers: readonly Offer[]) =>
  offers.map((offer) => (offer.kind === "tag" ? offer.tag.name : `new: ${offer.name}`));

const ask = (typed: string, more: Partial<Parameters<typeof offersFor>[0]> = {}) =>
  offersFor({ typed, tags: all, taken: [], may: "make", ...more });

describe("what is offered while a tag is typed", () => {
  it("is every tag the page does not have, before anything is typed", () => {
    const { offers, note } = ask("", { taken: [reading.id] });
    expect(said(offers)).toEqual(["Caf\u00e9s", "Recipes", "Record"]);
    expect(note).toBeNull();
  });

  it("is the tags that have the text in their name, those that begin with it first", () => {
    expect(said(ask("re").offers)).toEqual(["Recipes", "Record", "To read", "new: re"]);
  });

  it("finds a name whatever its case and its accents", () => {
    expect(said(ask("CAFE").offers)).toEqual(["Caf\u00e9s", "new: CAFE"]);
  });

  it("offers to make a tag that is not there, last, in the colour it will have", () => {
    const { offers } = ask("  Garden ");
    expect(offers).toEqual([{ kind: "new", name: "Garden", color: colorFor("Garden") }]);
  });

  it("does not offer to make one that is there in another case: that one comes first", () => {
    expect(said(ask("record").offers)).toEqual(["Record"]);
    expect(said(ask("recipes").offers)).toEqual(["Recipes"]);
  });

  it("says that the page has the tag already, instead of offering it or a second one", () => {
    const { offers, note } = ask("to read", { taken: [reading.id] });
    expect(offers).toEqual([]);
    expect(note).toBe("This page has the tag \u201cTo read\u201d already.");
  });

  it("goes on offering what else fits a name that the page has: it may be the start of another", () => {
    const longer = tag(9, "Record player");
    const { offers, note } = ask("record", { tags: [...all, longer], taken: [record.id] });
    expect(said(offers)).toEqual(["Record player"]);
    expect(note).toBe("This page has the tag \u201cRecord\u201d already.");
  });

  it("offers a guest only the tags that are there, and says why nothing is made", () => {
    const guest = { may: "choose" } as const;
    expect(said(ask("re", guest).offers)).toEqual(["Recipes", "Record", "To read"]);
    expect(ask("re", guest).note).toBeNull();
    const none = ask("Garden", guest);
    expect(none.offers).toEqual([]);
    expect(none.note).toBe(
      "No tag is called \u201cGarden\u201d. As a guest you can add the tags you see, but not make new ones.",
    );
  });

  it("makes no tag with a name that is too long, and says how long one may be", () => {
    const { offers, note } = ask("a".repeat(101));
    expect(offers).toEqual([]);
    expect(note).toBe("The name of a tag has at most 100 characters.");
  });

  it("shows no more than fifty at a time, and says that typing finds the rest", () => {
    const many = Array.from({ length: 60 }, (_, n) => tag(100 + n, `Tag ${n}`));
    const { offers, note } = ask("", { tags: many });
    expect(offers).toHaveLength(50);
    expect(note).toBe("10 more. Type to find them.");
  });
});
