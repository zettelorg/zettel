import { describe, expect, it } from "vitest";

import {
  SAVE_AFTER_MS,
  shownTitle,
  singleLine,
  titleStep,
  untouched,
  type Save,
  type TitleEvent,
  type TitleState,
} from "./title-draft";

/** Runs events one after the other, and keeps what each of them sent. */
function run(events: readonly TitleEvent[], from: TitleState = untouched) {
  const sent: Save[] = [];
  let state = from;
  for (const event of events) {
    const step = titleStep(state, event);
    state = step.state;
    if (step.save !== null) sent.push(step.save);
  }
  return { state, sent };
}

const typed = (text: string, now = 0, server = "Plan"): TitleEvent => ({
  type: "typed",
  text,
  server,
  now,
});
const tick = (now: number, server = "Plan"): TitleEvent => ({ type: "tick", server, now });
const flush = (server = "Plan"): TitleEvent => ({ type: "flush", server });
const leave = (server = "Plan"): TitleEvent => ({ type: "leave", server });

describe("what the field shows", () => {
  it("is the server's title while nothing was typed", () => {
    expect(shownTitle(untouched, "Plan")).toBe("Plan");
    expect(shownTitle(untouched, "Roadmap")).toBe("Roadmap");
  });

  it("is what was typed from the first key on, exactly as it was typed", () => {
    const { state } = run([typed("Plan B ")]);
    expect(state.title).toEqual({ status: "editing", draft: "Plan B ", base: "Plan" });
    expect(shownTitle(state, "Plan")).toBe("Plan B ");
  });

  it("is on one line, whatever was pasted", () => {
    expect(singleLine("Plan\r\nfor  the\n\nyear")).toBe("Plan for  the year");
    expect(singleLine("Plan\n")).toBe("Plan ");
  });
});

describe("somebody else's title", () => {
  it("is adopted while the draft equals the title it started from", () => {
    const { state } = run([typed("Plan B"), typed("Plan"), { type: "server", title: "Roadmap" }]);
    expect(state.title).toEqual({ status: "editing", draft: "Roadmap", base: "Roadmap" });
    expect(shownTitle(state, "Roadmap")).toBe("Roadmap");
  });

  it("is adopted when the draft differs from it only by the white space around it", () => {
    const { state } = run([typed("Plan "), { type: "server", title: "Roadmap" }]);
    expect(shownTitle(state, "Roadmap")).toBe("Roadmap");
  });

  it("does not replace a draft that was changed, which wins when it is saved", () => {
    const { state, sent } = run([
      typed("Plan B", 0),
      { type: "server", title: "Roadmap" },
      tick(SAVE_AFTER_MS, "Roadmap"),
    ]);
    expect(shownTitle(state, "Roadmap")).toBe("Plan B");
    // The save names the title it replaces, so that the screen can say so.
    expect(sent).toEqual([{ title: "Plan B", over: "Roadmap" }]);
  });

  it("is not touched while an input method is composing, even when nothing was changed yet", () => {
    const { state } = run([
      { type: "composing", on: true, now: 0 },
      typed("Plan", 0),
      { type: "server", title: "Roadmap" },
    ]);
    expect(shownTitle(state, "Roadmap")).toBe("Plan");
  });

  it("is shown when the person typed their way back to the title they started from", () => {
    const { state, sent } = run([
      typed("Plan B", 0),
      { type: "server", title: "Roadmap" },
      typed("Plan", 10, "Roadmap"),
      flush("Roadmap"),
    ]);
    expect(sent).toEqual([]);
    expect(state.title).toEqual({ status: "idle" });
  });
});

describe("when a title is sent", () => {
  it("waits until 300 ms after the last key", () => {
    expect(SAVE_AFTER_MS).toBe(300);
    const early = run([typed("Pla", 0), typed("Plan B", 200), tick(300), tick(499)]);
    expect(early.sent).toEqual([]);
    const due = run([typed("Pla", 0), typed("Plan B", 200), tick(500)]);
    expect(due.sent).toEqual([{ title: "Plan B", over: null }]);
    expect(due.state.title).toEqual({
      status: "saving",
      draft: "Plan B",
      sent: "Plan B",
      base: "Plan",
    });
  });

  it.each([
    ["leaving the field or pressing Enter", flush()],
    ["leaving the page", leave()],
  ])("is at once on %s", (_how, event) => {
    const { sent } = run([typed("Plan B", 0), event]);
    expect(sent).toEqual([{ title: "Plan B", over: null }]);
  });

  it("sends nothing when the title is the server's already", () => {
    const { state, sent } = run([typed("Plan B", 0), typed("Plan", 50), tick(400), flush()]);
    expect(sent).toEqual([]);
    expect(state.title).toEqual({ status: "idle" });
  });

  it("sends the title without the white space around it, and keeps the field as it was typed", () => {
    const { state, sent } = run([typed("Plan B ", 0), tick(300)]);
    expect(sent).toEqual([{ title: "Plan B", over: null }]);
    expect(shownTitle(state, "Plan")).toBe("Plan B ");
    // Saved: the space the person is about to type on from stays.
    const after = run([{ type: "saved" }], state);
    expect(shownTitle(after.state, "Plan B")).toBe("Plan B ");
    // Leaving the field ends it: the field shows what the server has.
    expect(run([flush("Plan B")], after.state).state.title).toEqual({ status: "idle" });
  });

  it("sends an empty title as empty", () => {
    const { state, sent } = run([typed("", 0), tick(300)]);
    expect(sent).toEqual([{ title: "", over: null }]);
    expect(shownTitle(state, "Plan")).toBe("");
  });

  it("shows the server's title again once what was typed is saved", () => {
    const { state } = run([typed("Plan B", 0), tick(300), { type: "saved" }]);
    expect(state.title).toEqual({ status: "idle" });
  });
});

describe("while an input method is composing", () => {
  const composing = (on: boolean, now: number): TitleEvent => ({ type: "composing", on, now });

  it("sends nothing: not after 300 ms, and not on Enter or on leaving the field", () => {
    const { state, sent } = run([composing(true, 0), typed("プラ", 10), tick(400), flush()]);
    expect(sent).toEqual([]);
    expect(shownTitle(state, "Plan")).toBe("プラ");
  });

  it("sends 300 ms after the composition has ended", () => {
    const events = [composing(true, 0), typed("プラン", 10), composing(false, 500)];
    expect(run([...events, tick(799)]).sent).toEqual([]);
    expect(run([...events, tick(800)]).sent).toEqual([{ title: "プラン", over: null }]);
  });

  it("still sends when the page is left: the composition ends with the field", () => {
    const { sent } = run([composing(true, 0), typed("プラン", 10), leave()]);
    expect(sent).toEqual([{ title: "プラン", over: null }]);
  });
});

describe("while a title is on its way", () => {
  const saving = run([typed("Plan B", 0), tick(300)]).state;

  it("keeps what is typed meanwhile, and sends it when the first one is saved", () => {
    const more = run([typed("Plan Bee", 350)], saving);
    expect(more.sent).toEqual([]);
    expect(shownTitle(more.state, "Plan B")).toBe("Plan Bee");
    const after = run([{ type: "saved" }], more.state);
    expect(after.sent).toEqual([{ title: "Plan Bee", over: null }]);
    expect(after.state.title).toEqual({
      status: "saving",
      draft: "Plan Bee",
      sent: "Plan Bee",
      base: "Plan B",
    });
  });

  it("does not take the echo of its own title for somebody else's", () => {
    const { state } = run([{ type: "server", title: "Plan B" }], saving);
    expect(state).toEqual(saving);
  });

  it("sends what was typed meanwhile when the first one failed, once", () => {
    const more = run([typed("Plan Bee", 350), { type: "failed", lost: false }], saving);
    expect(more.sent).toEqual([{ title: "Plan Bee", over: null }]);
    const again = run([{ type: "failed", lost: false }], more.state);
    expect(again.sent).toEqual([]);
    expect(again.state.title).toEqual({
      status: "failed",
      draft: "Plan Bee",
      base: "Plan",
      lost: false,
    });
  });
});

describe("a rename that failed", () => {
  const failed = (lost: boolean) =>
    run([typed("Plan B", 0), tick(300), { type: "failed", lost }]).state;

  it("keeps the text on the screen and says that it is not saved", () => {
    const state = failed(false);
    expect(state.title).toEqual({ status: "failed", draft: "Plan B", base: "Plan", lost: false });
    // The tree shows the server's title again. The field does not.
    expect(shownTitle(state, "Plan")).toBe("Plan B");
    expect(run([{ type: "server", title: "Plan" }], state).state).toEqual(state);
  });

  it("is not called a refusal when no answer came", () => {
    expect(failed(true).title).toMatchObject({ status: "failed", lost: true });
  });

  it("is over when the server turns out to have the title after all", () => {
    const { state } = run([{ type: "server", title: "Plan B" }], failed(true));
    expect(state.title).toEqual({ status: "idle" });
  });

  it("is tried again when asked to, and by itself after the next key", () => {
    expect(run([flush()], failed(false)).sent).toEqual([{ title: "Plan B", over: null }]);
    const typedOn = run([typed("Plan C", 1000), tick(1300)], failed(false));
    expect(typedOn.sent).toEqual([{ title: "Plan C", over: null }]);
  });

  it("is not tried again by the clock", () => {
    expect(run([tick(10_000)], failed(false)).sent).toEqual([]);
  });
});
