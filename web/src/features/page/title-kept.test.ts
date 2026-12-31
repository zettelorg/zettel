import { describe, expect, it } from "vitest";

import { unsavedIn } from "./title-kept";
import { untouched } from "./title-state";
import {
  expected,
  failed,
  flush,
  leave,
  run,
  saved,
  saving,
  server,
  taken,
  tick,
  titles,
  typed,
} from "./title-testing";

const restored = (title: string, known: readonly string[]) =>
  ({ type: "restored", unsaved: { title, known } }) as const;

describe("what a browser keeps of a title", () => {
  it("is what was typed, from the first key until the server has it", () => {
    expect(unsavedIn(untouched("Plan"))).toBeNull();
    const typing = run([typed("Plan B ")]).state;
    expect(unsavedIn(typing)).toEqual({ title: "Plan B ", known: ["Plan"] });
    expect(unsavedIn(saving)).toEqual({ title: "Plan B", known: ["Plan", "Plan B"] });
    expect(unsavedIn(run([saved(1, "Plan B")], saving).state)).toBeNull();
  });

  it("is nothing once it is typed back", () => {
    expect(unsavedIn(run([typed("Plan B"), typed("Plan")]).state)).toBeNull();
  });

  it("stays while it could not be saved, with every title that may still arrive", () => {
    const lost = run([failed(1, true)], saving).state;
    expect(unsavedIn(lost)).toEqual({ title: "Plan B", known: ["Plan", "Plan B"] });
  });

  it("never calls somebody else's title known", () => {
    expect(unsavedIn(run([typed("Plan B"), server("Roadmap")]).state)?.known).toEqual(["Plan"]);
    expect(unsavedIn(run([taken(1, "Roadmap")], saving).state)?.known).toEqual([]);
  });
});

describe("a title that was kept", () => {
  it("is in the field again and sent at once, with the titles that it knows of", () => {
    const back = run([restored("Plan B ", ["Plan", "Pla"])]);
    expect(back.shown).toBe("Plan B ");
    expect(titles(back.sent)).toEqual(["Plan B"]);
    expect(expected(back.sent)).toEqual([["Plan", "Pla"]]);
  });

  it("waits for the person where somebody else has named the page, and sends nothing", () => {
    const back = run([restored("Plan B", ["Plan"]), flush(), tick(9_000)], untouched("Roadmap"));
    expect(back.sent).toEqual([]);
    expect(back.state.title).toEqual({ status: "taken", draft: "Plan B", theirs: "Roadmap" });
  });

  it("is over when the server has it, and does not touch what is typed already", () => {
    expect(run([restored("Plan B", ["Plan"])], untouched("Plan B")).state.title).toEqual({
      status: "idle",
    });
    const typing = run([typed("Plan C"), restored("Plan B", ["Plan"])]);
    expect(typing.shown).toBe("Plan C");
    expect(typing.sent).toEqual([]);
  });

  it("does not go over a title that turned up while nobody answered", () => {
    const back = run([restored("Plan B", ["Plan"]), server("Roadmap"), failed(1, true)]);
    expect(back.state.title).toEqual({ status: "taken", draft: "Plan B", theirs: "Roadmap" });
    const later = run([restored("Plan B", ["Plan"]), failed(1, true), server("Roadmap"), flush()]);
    expect(later.state.title).toEqual({ status: "taken", draft: "Plan B", theirs: "Roadmap" });
    expect(titles(later.sent)).toEqual(["Plan B"]);
  });

  it("names whose title stands there when the page was left before nobody answered", () => {
    const gone = run([server("Roadmap"), leave(), failed(1, true)], saving);
    expect(gone.unsaved).toEqual([{ title: "Plan B", lost: true, why: "", theirs: "Roadmap" }]);
  });
});
