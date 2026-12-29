import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { settle } from "@/test/rest";

import { announcePerson, ANSWER_WITHIN_MS, askTabs, joinTabs, UNMARK_AFTER_MS } from "./tabs";
import { forgetMarks, markWork, tabsWithWork } from "./work-mark";

/** Another tab of the browser, played by the test: what it hears, and a way to say something. */
function otherTab() {
  const channel = new BroadcastChannel("zettel");
  const heard: Record<string, unknown>[] = [];
  channel.addEventListener("message", ({ data }: MessageEvent<Record<string, unknown>>) => {
    heard.push(data);
  });
  return {
    heard,
    say: (message: unknown) => channel.postMessage(message),
    close: () => channel.close(),
  };
}

/** A message is at the other channel when it is sent. This waits for what the tab makes of it. */
const delivered = () => settle();

let other: ReturnType<typeof otherTab>;
let stop: () => void;
const person = vi.fn();
let work = { pages: 0, uploads: 0 };
/** Tells the tabs that what this one has may have changed. */
let changed: () => void = () => undefined;

beforeEach(() => {
  other = otherTab();
  person.mockClear();
  work = { pages: 0, uploads: 0 };
  stop = joinTabs({
    person,
    work: () => work,
    onWork: (listener) => ((changed = listener), () => undefined),
  });
});

afterEach(() => {
  vi.useRealTimers();
  stop();
  other.close();
});

describe("tabs of one browser", () => {
  it("tell each other who is signed in from now on", async () => {
    announcePerson("ana");
    other.say({ person: null });
    await delivered();
    expect(other.heard).toContainEqual({ person: "ana" });
    expect(person).toHaveBeenCalledExactlyOnceWith(null);
  });

  it("say that they are there, and answer one that says so", async () => {
    await delivered();
    const [hello] = other.heard;
    expect(hello).toMatchObject({ is: "roll", says: "hello" });
    other.say({ is: "roll", tab: "other", says: "hello" });
    await delivered();
    expect(other.heard.at(-1)).toMatchObject({ is: "roll", says: "here", tab: hello?.["tab"] });
  });

  it("pass over what they cannot read", async () => {
    for (const message of [null, 7, "x", {}, { is: "roll" }, { is: "roll", tab: "t", says: "?" }]) {
      other.say(message);
    }
    await delivered();
    expect(person).not.toHaveBeenCalled();
    expect(await askTabs()).toEqual({ pages: 0, uploads: 0, silent: 0 });
  });
});

describe("a tab that has something unsaved and does not answer", () => {
  afterEach(() => forgetMarks());

  it("is known by the mark it left, and counted as silent", async () => {
    // A tab that the browser put to sleep: it has said that it has work, and says nothing now.
    markWork("asleep", true);
    const before = Date.now();
    expect(await askTabs()).toEqual({ pages: 0, uploads: 0, silent: 1 });
    expect(Date.now() - before).toBeGreaterThanOrEqual(ANSWER_WITHIN_MS - 100);
  });

  it("is not silent when it answers", async () => {
    markWork("awake", true);
    other.say({ is: "roll", tab: "awake", says: "hello" });
    await delivered();
    const answer = askTabs();
    await delivered();
    const ask = other.heard.find((message) => message["is"] === "ask");
    other.say({
      is: "answer",
      tab: "awake",
      to: ask?.["tab"],
      question: ask?.["question"],
      work: { pages: 1, uploads: 0 },
    });
    expect(await answer).toEqual({ pages: 1, uploads: 0, silent: 0 });
  });

  it("is this tab itself for the others, for as long as it has something", async () => {
    work = { pages: 1, uploads: 0 };
    changed();
    expect([...(await tabsWithWork("somebody else"))]).toHaveLength(1);
    // Its own mark is no other tab's.
    expect(await askTabs()).toEqual({ pages: 0, uploads: 0, silent: 0 });
    work = { pages: 0, uploads: 0 };
    vi.useFakeTimers();
    changed();
    await vi.advanceTimersByTimeAsync(UNMARK_AFTER_MS);
    vi.useRealTimers();
    expect([...(await tabsWithWork("somebody else"))]).toEqual([]);
  });
});

describe("the mark that a tab has something unsaved", () => {
  afterEach(() => forgetMarks());
  const marked = async () => (await tabsWithWork("somebody else")).size;

  it("is set with the first unsaved letter, since the tab may be busy from the next moment on", async () => {
    work = { pages: 1, uploads: 0 };
    changed();
    expect(await marked()).toBe(1);
  });

  it("is one for somebody who types, not one for each letter, and goes half a second after the last", async () => {
    vi.useFakeTimers();
    const written = vi.spyOn(Storage.prototype, "setItem");
    const removed = vi.spyOn(Storage.prototype, "removeItem");
    for (let letter = 0; letter < 50; letter += 1) {
      work = { pages: 1, uploads: 0 };
      changed();
      await vi.advanceTimersByTimeAsync(100);
      work = { pages: 0, uploads: 0 };
      changed();
      await vi.advanceTimersByTimeAsync(200);
    }
    expect(written).toHaveBeenCalledTimes(1);
    expect(removed).not.toHaveBeenCalled();
    expect(await marked()).toBe(1);
    await vi.advanceTimersByTimeAsync(UNMARK_AFTER_MS);
    expect(await marked()).toBe(0);
    expect(removed).toHaveBeenCalledTimes(1);
    written.mockRestore();
    removed.mockRestore();
  });

  it("goes with the page, however that goes, and is back with a page that comes back as it was", async () => {
    work = { pages: 1, uploads: 0 };
    changed();
    expect(await marked()).toBe(1);
    // A reload that the person agreed to, with the words unsaved.
    window.dispatchEvent(new Event("pagehide"));
    expect(await marked()).toBe(0);
    window.dispatchEvent(new Event("pageshow"));
    expect(await marked()).toBe(1);
  });

  it("is taken away when the tab leaves the others", async () => {
    work = { pages: 1, uploads: 0 };
    changed();
    stop();
    expect(await marked()).toBe(0);
  });
});

describe("asking the other tabs what they have unsaved", () => {
  it("answers at once when there is no other tab", async () => {
    vi.useFakeTimers();
    const answered = vi.fn();
    void askTabs().then(answered);
    await vi.advanceTimersByTimeAsync(0);
    expect(answered).toHaveBeenCalledExactlyOnceWith({ pages: 0, uploads: 0, silent: 0 });
  });

  it("is answered by this tab with what it has", async () => {
    work = { pages: 2, uploads: 1 };
    other.say({ is: "ask", tab: "other", question: 5 });
    await delivered();
    expect(other.heard.at(-1)).toMatchObject({
      is: "answer",
      to: "other",
      question: 5,
      work: { pages: 2, uploads: 1 },
    });
  });

  /** Two other tabs that have said hello, and the question this tab asks them. */
  async function asked() {
    other.say({ is: "roll", tab: "one", says: "hello" });
    other.say({ is: "roll", tab: "two", says: "hello" });
    await delivered();
    const answer = askTabs();
    await delivered();
    const ask = other.heard.find((message) => message["is"] === "ask");
    const reply = (tab: string, has: object) =>
      other.say({ is: "answer", tab, to: ask?.["tab"], question: ask?.["question"], work: has });
    return { answer, reply };
  }

  it("adds up what all of them say, and waits no longer than for the last of them", async () => {
    const { answer, reply } = await asked();
    reply("one", { pages: 1, uploads: 0 });
    reply("two", { pages: 0, uploads: 3 });
    const before = Date.now();
    expect(await answer).toEqual({ pages: 1, uploads: 3, silent: 0 });
    expect(Date.now() - before).toBeLessThan(ANSWER_WITHIN_MS / 2);
  });

  it("counts a tab that does not answer within a second as having nothing", async () => {
    const { answer, reply } = await asked();
    reply("one", { pages: 1, uploads: 0 });
    const before = Date.now();
    expect(await answer).toEqual({ pages: 1, uploads: 0, silent: 0 });
    expect(Date.now() - before).toBeGreaterThanOrEqual(ANSWER_WITHIN_MS - 100);
    // And does not wait for that tab again, until it says that it is there.
    const again = askTabs();
    await delivered();
    const second = other.heard.filter((message) => message["is"] === "ask").at(-1);
    other.say({
      is: "answer",
      tab: "one",
      to: second?.["tab"],
      question: second?.["question"],
      work: {},
    });
    const start = Date.now();
    expect(await again).toEqual({ pages: 0, uploads: 0, silent: 0 });
    expect(Date.now() - start).toBeLessThan(ANSWER_WITHIN_MS / 2);
  });

  it("does not take an answer meant for another tab, or one that comes twice", async () => {
    const { answer, reply } = await asked();
    other.say({ is: "answer", tab: "one", to: "somebody else", question: 1, work: { pages: 9 } });
    reply("one", { pages: 1, uploads: 0 });
    reply("one", { pages: 1, uploads: 0 });
    reply("two", { pages: 0, uploads: 0 });
    expect(await answer).toEqual({ pages: 1, uploads: 0, silent: 0 });
  });

  it("forgets a tab that says goodbye", async () => {
    other.say({ is: "roll", tab: "one", says: "hello" });
    other.say({ is: "roll", tab: "one", says: "bye" });
    await delivered();
    const before = Date.now();
    expect(await askTabs()).toEqual({ pages: 0, uploads: 0, silent: 0 });
    expect(Date.now() - before).toBeLessThan(ANSWER_WITHIN_MS / 2);
  });
});
