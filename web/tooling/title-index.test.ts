import { readFileSync } from "node:fs";

import { beforeAll, expect, it } from "vitest";

import { runErasers } from "../src/lib/erasers.ts";
import { PART, TitleSearch, type Titled } from "../src/lib/title-index/client.ts";
import { Engine } from "../src/lib/title-index/engine.ts";
import type { FromWorker, IndexPort, ToWorker } from "../src/lib/title-index/protocol.ts";
import { initSync, TitleIndex, TitleRow, Visit } from "../src/lib/title-index/wasm/zettel_find.js";

/** The page's side and the worker's side of the title index, with the matcher the browser gets. */
const compiled = new URL("../src/lib/title-index/wasm/zettel_find_bg.wasm", import.meta.url);

beforeAll(() => {
  initSync({ module: readFileSync(compiled) });
});

const NOW = Date.parse("2026-12-25T12:00:00Z");
const page = (
  id: string,
  title: string,
  above: string | null = null,
  updated_at = "2026-12-01T09:00:00.000000Z",
  names: readonly string[] = [],
): Titled<string> => ({ id, title, updated_at, above, names });
/** The rows are what the index is told already. */
const asIs = (row: Titled<string>) => row;

/**
 * A worker in this thread. Like a real one it answers later, in the order the messages came, and
 * `hold()` keeps its answers back until `release()`, as a busy one would.
 */
function fakeWorker() {
  const engine = new Engine({ TitleIndex, TitleRow, Visit }, () => NOW);
  const sent: ToWorker<string>[] = [];
  const held: FromWorker<string>[] = [];
  let holding = false;
  let closed = false;
  let hear: (message: FromWorker<string>) => void = () => undefined;
  let failed: () => void = () => undefined;
  const deliver = (message: FromWorker<string>) => {
    if (holding) held.push(message);
    else if (!closed) hear(message);
  };
  const port: IndexPort<string> = {
    post: (message) => {
      sent.push(message);
      queueMicrotask(() => {
        for (const answer of engine.handle(message)) deliver(answer);
      });
    },
    listen: (on, onFailed) => {
      hear = on;
      failed = onFailed;
    },
    close: () => {
      closed = true;
    },
  };
  return {
    port,
    sent,
    hold: () => (holding = true),
    /** Lets the answers go, or only the first `count` of them. */
    release: (count = Infinity) => {
      const going = held.splice(0, count);
      holding = held.length > 0;
      for (const message of going) hear(message);
    },
    say: (message: FromWorker<string>) => {
      hear(message);
    },
    breakDown: () => {
      failed();
    },
    isClosed: () => closed,
  };
}

/** Lets the worker answer, and the page send its next part: some turns of the event loop, and no time. */
async function settle(): Promise<void> {
  for (let turn = 0; turn < 5; turn += 1) {
    await new Promise<void>((resolve) => setTimeout(resolve, 0));
  }
}

async function opened(rows: readonly Titled<string>[]) {
  const worker = fakeWorker();
  const titles = new TitleSearch<string>(() => worker.port);
  titles.load(rows, asIs);
  await settle();
  return { worker, titles };
}

const found = (titles: TitleSearch<string>) => titles.state().answer?.hits.map(({ id }) => id);

const family = [page("a", "Budget 2026"), page("b", "Apple pie"), page("c", "Budget plan")];

it("finds titles, and says what to mark in them", async () => {
  const { titles } = await opened(family);
  expect(titles.state()).toMatchObject({ status: "ready", titles: 3, answer: null });
  titles.ask("aple");
  await settle();
  expect(titles.state().answer).toEqual({
    text: "aple",
    // A letter is missing in what was typed: the title is a guess, and says so.
    hits: [{ id: "b", name: null, marks: [0, 5], guessed: true }],
  });
});

it("says of each title whether it has all that was typed", async () => {
  const { titles } = await opened(family);
  titles.ask("budget plan");
  await settle();
  const told = titles.state().answer?.hits.map(({ id, guessed }) => [id, guessed]);
  // "Budget 2026" has one of the two words: whoever shows it waits for the server first.
  expect(told).toEqual([
    ["c", false],
    ["a", true],
  ]);
});

it("finds a page by another of its names, and says which, with what to mark in it", async () => {
  const leave = page("l", "Annual leave", null, undefined, ["Time off", "Vacation"]);
  const { titles } = await opened([...family, leave]);
  titles.ask("vacat");
  await settle();
  const [hit] = titles.state().answer?.hits ?? [];
  expect(hit).toMatchObject({ id: "l", name: 1 });
  // What is marked is in "Vacation", and begins where it does.
  expect(hit?.marks[0]).toBe(0);
  expect(hit?.marks[1]).toBeLessThanOrEqual("Vacation".length);
  // A name that is taken away finds the page no longer.
  titles.patch([{ ...leave, names: ["Time off"] }], []);
  await settle();
  expect(found(titles)).toEqual([]);
});

it("drops the answer to an older question, whenever it comes", async () => {
  const { worker, titles } = await opened(family);
  worker.hold();
  titles.ask("apple");
  titles.ask("budget");
  await settle();
  expect(titles.state().answer).toBeNull();
  // The older answer alone: it says nothing about what is asked now.
  worker.release(1);
  expect(titles.state().answer).toBeNull();
  worker.release();
  expect(titles.state().answer?.text).toBe("budget");
  expect(found(titles)).toEqual(["a", "c"]);
  // And one that comes after the newer one does not take its place.
  worker.say({
    type: "hits",
    number: 1,
    hits: [{ id: "b", name: null, marks: [], guessed: false }],
  });
  expect(found(titles)).toEqual(["a", "c"]);
});

it("never returns a page that was removed", async () => {
  const { titles } = await opened(family);
  titles.ask("budget");
  await settle();
  expect(found(titles)).toEqual(["a", "c"]);
  // What was asked is asked again, so the list on screen loses the page by itself.
  titles.patch([], ["a"]);
  await settle();
  expect(found(titles)).toEqual(["c"]);
  // Its row goes to the next new page, which is found under its own id and not the old one.
  titles.patch([page("d", "Budget review")], []);
  await settle();
  expect(found(titles)?.toSorted()).toEqual(["c", "d"]);
});

it("finds a page by its new title, and no longer by the old one", async () => {
  const { titles } = await opened(family);
  titles.patch([page("b", "Plum cake")], []);
  titles.ask("apple");
  await settle();
  expect(found(titles)).toEqual([]);
  titles.ask("plum");
  await settle();
  expect(found(titles)).toEqual(["b"]);
});

it("answers a question asked while the titles are loading once they are in", async () => {
  const worker = fakeWorker();
  const titles = new TitleSearch<string>(() => worker.port);
  const many = Array.from({ length: PART * 2 + 10 }, (_, n) => page(`p${n}`, `Note ${n}`));
  titles.load([...many, page("x", "Rhubarb")], asIs);
  titles.ask("rhubarb");
  await Promise.resolve();
  // The first part is in, the question is asked, and nothing is said yet.
  expect(worker.sent.map(({ type }) => type)).toEqual(["replace", "query"]);
  expect(titles.state()).toMatchObject({ status: "loading", answer: null });
  await settle();
  await settle();
  expect(worker.sent.filter(({ type }) => type === "replace")).toHaveLength(3);
  expect(titles.state().status).toBe("ready");
  expect(found(titles)).toEqual(["x"]);
});

it("keeps a change that comes while the titles are being sent", async () => {
  const worker = fakeWorker();
  const titles = new TitleSearch<string>(() => worker.port);
  titles.load(
    Array.from({ length: PART + 1 }, (_, n) => page(`p${n}`, `Note ${n}`)),
    asIs,
  );
  titles.patch([page("x", "Rhubarb")], ["p3"]);
  titles.ask("rhubarb");
  await settle();
  expect(worker.sent.map(({ type }) => type).slice(-2)).toEqual(["patch", "query"]);
  expect(found(titles)).toEqual(["x"]);
  expect(titles.state().titles).toBe(PART + 1);
});

it("sends a newer set of titles in place of one it had not finished sending", async () => {
  const worker = fakeWorker();
  const titles = new TitleSearch<string>(() => worker.port);
  titles.load(
    Array.from({ length: PART + 1 }, (_, n) => page(`p${n}`, `Old ${n}`)),
    asIs,
  );
  titles.load(family, asIs);
  await settle();
  titles.ask("old");
  await settle();
  expect(found(titles)).toEqual([]);
  expect(titles.state().titles).toBe(3);
});

it("puts the pages the person opens often first among equal matches", async () => {
  const { titles } = await opened(family);
  titles.ask("budget");
  await settle();
  expect(found(titles)).toEqual(["a", "c"]);
  titles.personal(
    [{ page_id: "c", visited_at: "2026-12-25T09:00:00.000000Z", score_milli: 9000 }],
    [],
  );
  await settle();
  expect(found(titles)).toEqual(["c", "a"]);
});

it("forgets the answer when nothing is asked any more", async () => {
  const { titles } = await opened(family);
  titles.ask("budget");
  await settle();
  titles.ask("  ");
  expect(titles.state().answer).toBeNull();
});

it("ends the worker when the person's data is erased", async () => {
  const { worker, titles } = await opened(family);
  titles.ask("budget");
  await settle();
  await runErasers();
  expect(worker.isClosed()).toBe(true);
  expect(titles.state().answer).toBeNull();
  // Nothing is sent to a worker that is gone.
  const before = worker.sent.length;
  titles.ask("apple");
  titles.patch([page("z", "Zebra")], []);
  expect(worker.sent).toHaveLength(before);
});

it("says that titles cannot be searched where no worker starts", () => {
  const titles = new TitleSearch<string>(() => {
    throw new Error("no workers here");
  });
  expect(titles.state().status).toBe("unavailable");
  titles.load(family, asIs);
  titles.ask("budget");
  expect(titles.state().answer).toBeNull();
});

it.each(["a message", "an error"])("gives up after %s that the matcher broke", async (how) => {
  const { worker, titles } = await opened(family);
  titles.ask("budget");
  await settle();
  if (how === "a message") worker.say({ type: "failed" });
  else worker.breakDown();
  expect(titles.state()).toMatchObject({ status: "unavailable", answer: null });
  expect(worker.isClosed()).toBe(true);
});

it("tells whoever watches about each change", async () => {
  const { titles } = await opened(family);
  let changes = 0;
  const stop = titles.subscribe(() => (changes += 1));
  titles.ask("budget");
  await settle();
  expect(changes).toBe(1);
  stop();
  titles.ask("apple");
  await settle();
  expect(changes).toBe(1);
});

it("puts the page below what was typed before its equal somewhere else", async () => {
  const { titles } = await opened([
    page("k", "Kitchen"),
    page("w", "Website"),
    page("a", "Meeting notes", "k"),
    page("b", "Meeting notes", "w"),
    page("c", "Meeting notes", "b"),
  ]);
  titles.ask("website meeting");
  await settle();
  // Both below "Website" have both words. The others lack one.
  expect(found(titles)?.slice(0, 2)).toEqual(["c", "b"]);
  expect(found(titles)).toHaveLength(4);
  // Moved under the kitchen, a page is no longer below "Website", and neither is what is in it.
  titles.patch([page("b", "Meeting notes", "k")], []);
  await settle();
  const guesses = titles.state().answer?.hits.map(({ guessed }) => guessed);
  expect(guesses).toEqual([true, true, true, true]);
  titles.ask("kitchen meeting");
  await settle();
  expect(found(titles)).toEqual(["c", "a", "b", "k"]);
});
