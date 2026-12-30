import { describe, expect, it } from "vitest";

import { SAVE_AFTER_MS, untouched } from "./title-state";
import {
  composing,
  failed,
  flush,
  hide,
  leave,
  run,
  saved,
  saving,
  server,
  tick,
  titles,
  typed,
} from "./title-testing";

describe("what the field shows", () => {
  it("is the server's title while nothing was typed, also when somebody else changes it", () => {
    expect(run([]).shown).toBe("Plan");
    expect(run([server("Roadmap")]).shown).toBe("Roadmap");
  });

  it("is what was typed from the first key on, exactly as it was typed", () => {
    const { state, shown } = run([typed("Plan B ")]);
    expect(state.title).toMatchObject({ status: "editing", draft: "Plan B ", base: "Plan" });
    expect(shown).toBe("Plan B ");
  });

  it("holds nothing the server forbids: a tab and a line break are a space, and what turns the text around is gone", () => {
    expect(run([typed("Plan\tfor\nthe\u2028year")]).shown).toBe("Plan for the year");
    expect(run([typed("Pl\u202ean\u0000 B")]).shown).toBe("Plan B");
  });

  it("is cut at the longest title the server takes, and says by how much, until the next key", () => {
    const pasted = run([typed("x".repeat(4390))]);
    expect(pasted.shown).toBe("x".repeat(500));
    expect(pasted.state.cut).toBe(3890);
    expect(run([typed("Plan B", 10)], pasted.state).state.cut).toBe(0);
  });
});

describe("a letter that is typed or pasted as two characters", () => {
  const [apart, together] = ["Cafe\u0301", "Caf\u00e9"];

  it("is sent as the one that the server makes of it, and stays in the field as it is", () => {
    const sent = run([typed(`${apart} `), flush()]);
    expect(titles(sent.sent)).toEqual([together]);
    const done = run([server(together), saved(1, together)], sent.state);
    expect(done).toMatchObject({ sent: [], replaced: [] });
    const typing = run([typed(apart), tick(SAVE_AFTER_MS), server(together), saved(1, together)]);
    expect(typing).toMatchObject({ shown: apart, replaced: [] });
    expect(run([tick(9 * SAVE_AFTER_MS), leave()], typing.state).sent).toEqual([]);
  });

  it("is no change where the server's title has it already", () => {
    expect(run([typed(apart), flush()], untouched(together)).sent).toEqual([]);
  });

  it("is not sent again and again if only the server knows what the two make", () => {
    const typing = run([typed("Plan B"), tick(SAVE_AFTER_MS), saved(1, "Plan \u00df")]);
    expect(typing.shown).toBe("Plan \u00df");
    expect(titles(typing.sent)).toEqual(["Plan B"]);
  });
});

describe("somebody else's title", () => {
  it("is adopted while the draft equals the title it started from, but for the space around it", () => {
    const clean = run([typed("Plan B"), typed("Plan "), server("Roadmap")]);
    expect(clean.state.title).toMatchObject({
      status: "editing",
      draft: "Roadmap",
      base: "Roadmap",
    });
  });

  it("does not replace a draft that was changed, which wins when it is sent and says what it replaced once it is saved", () => {
    const sent = run([typed("Plan B"), server("Roadmap"), tick(SAVE_AFTER_MS)]);
    expect(sent.shown).toBe("Plan B");
    expect(sent.sent).toMatchObject([{ id: 1, title: "Plan B" }]);
    expect(sent.replaced).toEqual([]);
    expect(run([saved(1, "Plan B")], sent.state).replaced).toEqual(["Roadmap"]);
  });

  it("is not touched while an input method is composing, even when nothing was changed yet", () => {
    expect(run([composing(true), typed("Plan"), server("Roadmap")]).shown).toBe("Plan");
  });

  it("is shown when the person typed their way back to the title they started from", () => {
    const back = run([typed("Plan B"), server("Roadmap"), typed("Plan", 10), flush()]);
    expect(back.sent).toEqual([]);
    expect(back.state.title).toEqual({ status: "idle" });
    expect(back.shown).toBe("Roadmap");
  });

  it("is named when it arrived between two saves, and the second one replaced it", () => {
    const between = run(
      [typed("Plan Bee", 350), server("Roadmap"), saved(1, "Plan B"), saved(2, "Plan Bee")],
      saving,
    );
    expect(titles(between.sent)).toEqual(["Plan Bee"]);
    expect(between.replaced).toEqual(["Roadmap"]);
  });

  it("is not claimed to be replaced when it only arrived while the one save was on its way: nobody knows which was first", () => {
    expect(run([server("Roadmap"), saved(1, "Plan B")], saving).replaced).toEqual([]);
  });

  it("is not somebody else's when it is the title of a save whose answer never came", () => {
    // The answer to "Plan one" is lost. It was saved all the same, and turns up later.
    const lost = run([typed("Plan one"), flush(), failed(1, true)]);
    const on = run(
      [typed("Plan one two", 10), server("Plan one"), tick(400), saved(2, "Plan one two")],
      lost.state,
    );
    expect(titles(on.sent)).toEqual(["Plan one two"]);
    expect(on.replaced).toEqual([]);
  });
});

describe("when a title is sent", () => {
  it("waits until 300 ms after the last key", () => {
    expect(SAVE_AFTER_MS).toBe(300);
    expect(run([typed("Pla", 0), typed("Plan B", 200), tick(300), tick(499)]).sent).toEqual([]);
    const due = run([typed("Pla", 0), typed("Plan B", 200), tick(500)]);
    expect(due.sent).toMatchObject([{ id: 1, title: "Plan B" }]);
    expect(due.state.title).toMatchObject({ status: "saving", draft: "Plan B", sent: "Plan B" });
  });

  it.each([
    ["the field is left or Enter is pressed", flush()],
    ["the page is left for another screen", leave()],
    ["the window is hidden, closed or left", hide()],
  ])("is at once when %s", (_how, event) => {
    expect(run([typed("Plan B"), event]).sent).toMatchObject([{ id: 1, title: "Plan B" }]);
  });

  it("sends nothing when the title is the server's already", () => {
    const { state, sent } = run([typed("Plan B"), typed("Plan", 50), tick(400), flush(), hide()]);
    expect(sent).toEqual([]);
    expect(state.title).toEqual({ status: "idle" });
  });

  it("sends the title without the space around it, and keeps the field as it was typed", () => {
    const { state, sent, shown } = run([typed("Plan B "), tick(300)]);
    expect(sent).toMatchObject([{ id: 1, title: "Plan B" }]);
    expect(shown).toBe("Plan B ");
    // Saved: the space the person is about to type on from stays.
    const after = run([saved(1, "Plan B")], state);
    expect(after.shown).toBe("Plan B ");
    // Leaving the field ends it: the field shows what the server has.
    expect(run([flush()], after.state).state.title).toEqual({ status: "idle" });
  });

  it("keeps the space when the tree tells of the saved title only after the answer", () => {
    const done = run([typed("Plan B"), tick(300), saved(1, "Plan B"), typed("Plan B ", 400)]);
    const told = run([server("Plan B")], done.state);
    expect(told.shown).toBe("Plan B ");
    expect(run([typed("Plan B C", 500), tick(800)], told.state).sent).toMatchObject([
      { title: "Plan B C", expected: ["Plan B"] },
    ]);
  });

  it("sends an empty title as empty", () => {
    const { sent, shown } = run([typed(""), tick(300)]);
    expect(sent).toMatchObject([{ id: 1, title: "" }]);
    expect(shown).toBe("");
  });

  it("shows what the server made of it once it is saved, whatever the tree still holds", () => {
    const { state, shown } = run([saved(1, "Plan B"), flush()], saving);
    expect(state.title).toEqual({ status: "idle" });
    expect(state.server).toBe("Plan B");
    expect(shown).toBe("Plan B");
  });
});

describe("while an input method is composing", () => {
  it("sends nothing: not after 300 ms, and not on Enter or on leaving the field", () => {
    const { sent, shown } = run([composing(true), typed("プラ", 10), tick(400), flush()]);
    expect(sent).toEqual([]);
    expect(shown).toBe("プラ");
  });

  it("sends 300 ms after the composition has ended", () => {
    const events = [composing(true), typed("プラン", 10), composing(false, 500)];
    expect(run([...events, tick(799)]).sent).toEqual([]);
    expect(titles(run([...events, tick(800)]).sent)).toEqual(["プラン"]);
  });

  it.each([
    ["the page is left: the composition ends with the field", leave()],
    ["the window goes: there may be no later", hide()],
  ])("still sends when %s", (_why, event) => {
    expect(titles(run([composing(true), typed("プラン", 10), event]).sent)).toEqual(["プラン"]);
  });
});

describe("while a title is on its way", () => {
  it("keeps what is typed meanwhile, and sends it when the first one is saved", () => {
    const more = run([typed("Plan Bee", 350)], saving);
    expect(more.sent).toEqual([]);
    expect(more.shown).toBe("Plan Bee");
    const after = run([saved(1, "Plan B")], more.state);
    expect(after.sent).toMatchObject([{ id: 2, title: "Plan Bee" }]);
    expect(after.state.title).toMatchObject({ status: "saving", sent: "Plan Bee", base: "Plan B" });
  });

  it("sends what was typed meanwhile at once when the window goes, and the older answer counts no more", () => {
    const gone = run([typed("Plan Bee", 350), hide()], saving);
    expect(gone.sent).toMatchObject([{ id: 2, title: "Plan Bee" }]);
    // The first save is answered after all: nothing follows it, and nothing is taken for saved.
    const late = run([saved(1, "Plan B"), failed(1)], gone.state);
    expect(late.sent).toEqual([]);
    expect(late.state.title).toMatchObject({ status: "saving", sent: "Plan Bee", id: 2 });
    expect(run([saved(2, "Plan Bee"), flush()], late.state).state.title).toEqual({
      status: "idle",
    });
  });

  it("does not send next to it when the page is left for another screen: what was typed waits for the answer", () => {
    const left = run([typed("Plan Bee", 350), leave()], saving);
    expect(left.sent).toEqual([]);
    expect(left.state.left).toBe(true);
    // The answer comes: the newest text follows it, as it would have with the screen there.
    const after = run([saved(1, "Plan B")], left.state);
    expect(after.sent).toMatchObject([{ id: 2, title: "Plan Bee" }]);
    // The window goes before the answer: then it is sent at once, screen or no screen.
    expect(run([hide()], left.state).sent).toMatchObject([{ id: 2, title: "Plan Bee" }]);
  });

  it("sends nothing twice when the window goes and nothing was typed since", () => {
    expect(run([hide(), leave()], saving).sent).toEqual([]);
  });

  it("goes on from the same draft when the person comes back before it is saved", () => {
    // " one" on its way, " two" typed, another page opened, and back: " three" is typed on.
    const back = run(
      [typed("Plan one two", 10), leave(), { type: "join" }, typed("Plan one two three", 30)],
      run([typed("Plan one"), flush()]).state,
    );
    expect(back.shown).toBe("Plan one two three");
    expect(back.sent).toEqual([]);
    // One title at a time, and the newest text is what is sent last.
    const done = run([saved(1, "Plan one")], back.state);
    expect(titles(done.sent)).toEqual(["Plan one two three"]);
    expect(run([saved(2, "Plan one two three"), flush()], done.state).shown).toBe(
      "Plan one two three",
    );
  });

  it("sends what was typed meanwhile when the first one failed, once", () => {
    const more = run([typed("Plan Bee", 350), failed(1)], saving);
    expect(more.sent).toMatchObject([{ id: 2, title: "Plan Bee" }]);
    const again = run([failed(2)], more.state);
    expect(again.sent).toEqual([]);
    expect(again.state.title).toMatchObject({ status: "failed", draft: "Plan Bee", base: "Plan" });
  });

  it("does not make what is typed later wait behind an answer that never comes", () => {
    // The request gives up by itself when the server stays silent, and says so here.
    const hung = run([typed("Plan Bee", 350), failed(1, true)], saving);
    expect(hung.sent).toMatchObject([{ id: 2, title: "Plan Bee", expected: ["Plan", "Plan B"] }]);
  });

  it("is not timed by this clock: the request's own limit is the only one", () => {
    expect(run([tick(1_000_000)], saving).state).toEqual(saving);
  });
});

describe("a title that could not be saved", () => {
  const refused = run([failed(1)], saving).state;
  const unknown = run([failed(1, true)], saving).state;

  it("stays in the field, with the reason, and is not replaced by what the server has", () => {
    expect(refused.title).toEqual({
      status: "failed",
      draft: "Plan B",
      base: "Plan",
      lost: false,
      why: "This page is in the trash.",
    });
    expect(run([server("Plan")], refused).shown).toBe("Plan B");
  });

  it("is not called a refusal when no answer came", () => {
    expect(unknown.title).toMatchObject({ status: "failed", lost: true });
  });

  it("is over when the server turns out to have the title after all", () => {
    expect(run([server("Plan B")], unknown).state.title).toEqual({ status: "idle" });
  });

  it("is tried again when asked to, by itself after the next key, and when the window goes", () => {
    expect(titles(run([flush()], refused).sent)).toEqual(["Plan B"]);
    expect(titles(run([typed("Plan C", 1000), tick(1300)], refused).sent)).toEqual(["Plan C"]);
    expect(titles(run([hide()], refused).sent)).toEqual(["Plan B"]);
  });

  it("is not tried again by the clock", () => {
    expect(run([tick(100_000)], refused).sent).toEqual([]);
  });

  it("is handed back to the person when the field goes, and never dropped", () => {
    const gone = run([leave()], refused);
    expect(gone.unsaved).toEqual([
      { title: "Plan B", lost: false, why: "This page is in the trash.", theirs: null },
    ]);
    expect(gone.state.title).toEqual({ status: "idle" });
    expect(gone.sent).toEqual([]);
  });

  it("is handed back when it fails after the page was left: trashed, taken away or made read-only meanwhile", () => {
    const left = run([typed("Plan B"), leave(), failed(1)]);
    expect(left.unsaved).toEqual([
      { title: "Plan B", lost: false, why: "This page is in the trash.", theirs: null },
    ]);
    expect(left.state.title).toEqual({ status: "idle" });
  });

  it("is handed back as unknown when the page was left and no answer comes", () => {
    const left = run([typed("Plan B"), leave(), failed(1, true)]);
    expect(left.unsaved).toEqual([{ title: "Plan B", lost: true, why: "", theirs: null }]);
  });

  it("is not handed back when the server has it after all", () => {
    const { unsaved } = run([server("Plan B"), leave()], unknown);
    expect(unsaved).toEqual([]);
  });
});
