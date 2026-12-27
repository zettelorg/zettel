import { describe, expect, it } from "vitest";

import type { Tag } from "@/api/types";
import { testId } from "@/test/ids";

import { nothingPending, pendingStep, shownTags, type Pending } from "./shown";

const tag = (n: number, name: string): Tag => ({ id: testId("TagId", n), name, color: "blue" });
const work = tag(1, "Work");
const home = tag(2, "Home");
const ideas = tag(3, "Ideas");

const names = (server: readonly Tag[], pending: Pending) =>
  shownTags(server, pending).map(({ tag: { name } }) => name);

type Step = Parameters<typeof pendingStep>[1];

/** A step, and then the order that is on screen is kept, as the row of tags does after each. */
function step(server: readonly Tag[], pending: Pending, ...steps: Step[]): Pending {
  const drawn = (now: Pending) =>
    pendingStep(now, {
      type: "shown",
      ids: shownTags(server, now).map(({ tag: { id } }) => id),
    });
  return steps.reduce((now, next) => drawn(pendingStep(now, next)), drawn(pending));
}

const after = (server: readonly Tag[], ...steps: Step[]) => step(server, nothingPending, ...steps);

describe("the tags of a page as they are shown", () => {
  it("are the server's while nothing is on its way", () => {
    expect(names([work, home], nothingPending)).toEqual(["Work", "Home"]);
  });

  it("have a tag at the end from the moment it is added", () => {
    const pending = after([work], { type: "add", key: 1, tag: home, provisional: false });
    expect(names([work], pending)).toEqual(["Work", "Home"]);
  });

  it("lose a tag from the moment it is taken off", () => {
    const pending = after([work, home], { type: "remove", key: 1, id: work.id });
    expect(names([work, home], pending)).toEqual(["Home"]);
  });

  it("keep a tag that is on its way when the server answers with an older state", () => {
    const pending = after(
      [work],
      { type: "add", key: 1, tag: home, provisional: false },
      { type: "add", key: 2, tag: ideas, provisional: false },
    );
    // The first has arrived, and the list was read again before the second was sent.
    const then = pendingStep(pending, { type: "over", key: 1 });
    expect(names([work, home], then)).toEqual(["Work", "Home", "Ideas"]);
  });

  it("take a refused tag back: it is gone as soon as its change is over", () => {
    const pending = after([work], { type: "add", key: 1, tag: home, provisional: false });
    expect(names([work], pendingStep(pending, { type: "over", key: 1 }))).toEqual(["Work"]);
  });

  it("bring a tag back whose removal was refused, in the place it had", () => {
    const pending = after([work, home, ideas], { type: "remove", key: 1, id: home.id });
    const then = pendingStep(pending, { type: "over", key: 1 });
    expect(names([work, home, ideas], then)).toEqual(["Work", "Home", "Ideas"]);
  });

  it("stay in the order they were added in when the server sorts them by name", () => {
    const typed = after(
      [work],
      { type: "add", key: 1, tag: ideas, provisional: false },
      { type: "add", key: 2, tag: home, provisional: false },
    );
    // The server has both by now, and lists them by name.
    const sorted = [home, ideas, work];
    const pending = step(sorted, typed, { type: "over", key: 1 }, { type: "over", key: 2 });
    expect(names(sorted, pending)).toEqual(["Work", "Ideas", "Home"]);
  });

  it("put a tag that somebody else added after those that were there", () => {
    const pending = after([work, ideas]);
    expect(names([home, ideas, work], pending)).toEqual(["Work", "Ideas", "Home"]);
  });
});

describe("a tag that is made on the way", () => {
  const draft = tag(90, "Garden");
  const made = tag(4, "Garden");

  it("is shown before the server knows it, and is marked as not there yet", () => {
    const pending = after([work], { type: "add", key: 1, tag: draft, provisional: true });
    expect(shownTags([work], pending).map(({ provisional }) => provisional)).toEqual([false, true]);
  });

  it("keeps its place when the server has given it an id", () => {
    const pending = after(
      [work],
      { type: "add", key: 1, tag: draft, provisional: true },
      { type: "add", key: 2, tag: home, provisional: false },
      { type: "made", key: 1, tag: made },
    );
    const shown = shownTags([work], pending);
    expect(shown.map(({ tag: { id } }) => id)).toEqual([work.id, made.id, home.id]);
    expect(shown.map(({ provisional }) => provisional)).toEqual([false, false, false]);
  });

  it("is taken off under its new id when that was asked for before the id was known", () => {
    const pending = after(
      [work],
      { type: "add", key: 1, tag: draft, provisional: true },
      { type: "remove", key: 2, id: draft.id },
      { type: "made", key: 1, tag: made },
      { type: "over", key: 1 },
    );
    // The server has it by now. The removal that waits still hides it.
    expect(names([work, made], pending)).toEqual(["Work"]);
  });
});
