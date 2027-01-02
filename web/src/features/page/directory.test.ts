import { describe, expect, it } from "vitest";

import { buildTree } from "@/features/tree";
import { testTime } from "@/test/ids";
import { aChild, aNode } from "@/test/pages";

import { noDatabase, searchPages } from "./directory";

const tree = buildTree([
  aNode(1, { title: "Roadmap" }),
  aChild(2, 1, { title: "Road works", icon: "🚧" }),
  aChild(3, 2, { title: "The long road" }),
  aNode(4, { title: "" }),
  aNode(5, { title: "Budget" }),
]);

const titles = (query: string) => searchPages(tree, query).map(({ title }) => title);

describe("the pages a link in the text can lead to", () => {
  it("are those whose title has every word, the ones that begin with it first", () => {
    expect(titles("road")).toEqual(["Road works", "Roadmap", "The long road"]);
    expect(titles("road long")).toEqual(["The long road"]);
    expect(titles("nothing")).toEqual([]);
  });

  it("are the ones that were changed last, when nothing is asked for", () => {
    const changed = buildTree([
      aNode(1, { title: "Old", updated_at: testTime("2026-12-01T09:00:00Z") }),
      aNode(2, { title: "New", updated_at: testTime("2026-12-03T09:00:00Z") }),
      aNode(3, { title: "Between", updated_at: testTime("2026-12-02T09:00:00Z") }),
    ]);
    expect(searchPages(changed, "  ").map(({ title }) => title)).toEqual(["New", "Between", "Old"]);
  });

  it("say where they are, in words, and bring their icon", () => {
    const [found] = searchPages(tree, "long");
    expect(found).toMatchObject({ place: "Roadmap / Road works", icon: null });
    expect(searchPages(tree, "works")[0]).toMatchObject({ place: "Roadmap", icon: "🚧" });
    expect(searchPages(tree, "budget")[0]?.place).toBe("");
  });

  it("are no more than a list can show", () => {
    const many = buildTree(
      Array.from({ length: 50 }, (_, n) => aNode(n + 10, { title: `Page ${n}` })),
    );
    expect(searchPages(many, "page")).toHaveLength(20);
  });
});

describe("where no database is found to show in a text", () => {
  it("says that there is none only once every page is known", () => {
    for (const query of ["", "tasks"]) {
      expect(noDatabase({ status: "loading" }, query)).toMatch(/still being loaded/u);
      const some = noDatabase({ status: "ready", tree, complete: false }, query);
      expect(some).toMatch(/some are missing/u);
    }
    const whole = { status: "ready", tree, complete: true } as const;
    expect(noDatabase(whole, " ")).toBe("There is no database that you can open yet.");
    expect(noDatabase(whole, "tasks")).toBe("No database is called that.");
  });
});
