import { describe, expect, it } from "vitest";

import { untouched } from "./title-state";
import {
  expected,
  failed,
  flush,
  hide,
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

describe("the titles a save tells the server it knows", () => {
  it("are the one it was typed over, and the one that is known to stand there now", () => {
    expect(expected(run([typed("Plan B"), flush()]).sent)).toEqual([["Plan"]]);
    const seen = run([typed("Plan B"), server("Roadmap"), flush()]);
    expect(expected(seen.sent)).toEqual([["Plan", "Roadmap"]]);
  });

  it("are the answer of the save before, for the one that follows it", () => {
    const { sent } = run([typed("Plan Bee", 350), saved(1, "Plan B")], saving);
    expect(expected(sent)).toEqual([["Plan B"]]);
  });

  it("include every title that was sent and may still arrive: overtaken, or without an answer", () => {
    // "Plan B" is on its way, "Plan Bee" overtakes it as the window goes.
    const overtaken = run([typed("Plan Bee", 350), hide()], saving);
    expect(expected(overtaken.sent)).toEqual([["Plan", "Plan B"]]);
    // The answer to "Plan one" never comes, and "Plan one two" is typed on.
    const lost = run([
      typed("Plan one"),
      flush(),
      failed(1, true),
      typed("Plan one two", 10),
      flush(),
    ]);
    expect(expected(lost.sent)).toEqual([["Plan"], ["Plan", "Plan one"]]);
  });

  it("make this change's own overtaken title nobody else's when it turns up", () => {
    // "Plan B" was overtaken by "Plan Bee" as the window was hidden, and lands late: the tree
    // tells of it while "Plan Bee!" is being typed.
    const late = run(
      [
        typed("Plan Bee", 350),
        hide(),
        typed("Plan Bee!", 370),
        server("Plan B"),
        saved(2, "Plan Bee"),
        saved(3, "Plan Bee!"),
      ],
      saving,
    );
    expect(titles(late.sent)).toEqual(["Plan Bee", "Plan Bee!"]);
    expect(late.replaced).toEqual([]);
    expect(expected(late.sent).at(-1)).toEqual(["Plan Bee", "Plan B"]);
  });
});

describe("a title the server refuses because somebody else's stands there, unseen", () => {
  const refusedFor = run([taken(1, "Roadmap")], saving);

  it("stays in the field, next to what is there now, and nothing is sent by itself", () => {
    expect(refusedFor.state.title).toEqual({ status: "taken", draft: "Plan B", theirs: "Roadmap" });
    expect(refusedFor.shown).toBe("Plan B");
    expect(refusedFor.state.server).toBe("Roadmap");
    expect(run([flush(), tick(100_000), hide()], refusedFor.state).sent).toEqual([]);
  });

  it("is sent over theirs when the person says so, and the server is told that theirs is known", () => {
    const mine = run([{ type: "insist" }], refusedFor.state);
    expect(mine.sent).toMatchObject([{ id: 2, title: "Plan B", expected: ["Roadmap"] }]);
    // They were shown theirs: nothing more is said about it.
    expect(run([saved(2, "Plan B")], mine.state).replaced).toEqual([]);
  });

  it("gives way to theirs when the person says so", () => {
    const theirs = run([{ type: "yield" }], refusedFor.state);
    expect(theirs.state.title).toEqual({ status: "idle" });
    expect(theirs.shown).toBe("Roadmap");
  });

  it("is typed on from, over what is there now, and says what it replaced: the notice may have stood for a moment only", () => {
    const on = run([typed("Plan B2", 10), tick(310)], refusedFor.state);
    expect(on.sent).toMatchObject([{ title: "Plan B2", expected: ["Roadmap"] }]);
    expect(run([saved(2, "Plan B2")], on.state).replaced).toEqual(["Roadmap"]);
    // The same when it goes out because the field, the page or the window is left.
    for (const go of [flush(), leave(), hide()]) {
      const gone = run([typed("Plan B2", 10), go], refusedFor.state);
      expect(run([saved(2, "Plan B2")], gone.state).replaced).toEqual(["Roadmap"]);
    }
  });

  it("says nothing of theirs once the typed title is saved over it and something else is typed", () => {
    const later = run(
      [
        typed("Plan B2", 10),
        tick(310),
        saved(2, "Plan B2"),
        typed("Plan B3", 400),
        tick(700),
        saved(3, "Plan B3"),
      ],
      refusedFor.state,
    );
    expect(later.replaced).toEqual(["Roadmap"]);
  });

  it("keeps the newest text when more was typed while the refused one was on its way", () => {
    const more = run([typed("Plan Bee", 350), taken(1, "Roadmap")], saving);
    expect(more.state.title).toEqual({ status: "taken", draft: "Plan Bee", theirs: "Roadmap" });
    expect(more.sent).toEqual([]);
  });

  it("follows what is there when that changes again, and is over when it is the typed title", () => {
    expect(run([server("Roadmap 2")], refusedFor.state).state.title).toMatchObject({
      status: "taken",
      theirs: "Roadmap 2",
    });
    expect(run([server("Plan B")], refusedFor.state).state.title).toEqual({ status: "idle" });
  });

  it("is handed back when there is no field: the screen was left before or is left now", () => {
    const before = run([typed("Plan B"), leave(), taken(1, "Roadmap")]);
    expect(before.unsaved).toEqual([{ title: "Plan B", lost: false, why: "", theirs: "Roadmap" }]);
    expect(before.state.title).toEqual({ status: "idle" });
    const now = run([leave()], refusedFor.state);
    expect(now.unsaved).toEqual([{ title: "Plan B", lost: false, why: "", theirs: "Roadmap" }]);
  });

  it("is no refusal when the title that stands there is the one that was sent", () => {
    const same = run([taken(1, "Plan B")], saving);
    expect(same.state.title).toMatchObject({ status: "editing", draft: "Plan B", base: "Plan B" });
    expect(same.unsaved).toEqual([]);
  });

  it("remembers no more of its own titles than the server takes with a save", () => {
    let state = untouched("Plan");
    for (let n = 1; n <= 30; n += 1) {
      state = run([typed(`Plan ${n}`, n), flush(), failed(n, true)], state).state;
    }
    const last = run([typed("Plan last", 100), flush()], state).sent.at(-1);
    expect(last?.expected.length).toBeLessThanOrEqual(20);
    expect(last?.expected).toContain("Plan 30");
    expect(last?.expected).toContain("Plan");
  });

  it("counts for nothing when it is the answer to a save that was overtaken", () => {
    const overtaken = run([typed("Plan Bee", 350), hide(), taken(1, "Roadmap")], saving);
    expect(overtaken.state.title).toMatchObject({ status: "saving", id: 2 });
  });
});
