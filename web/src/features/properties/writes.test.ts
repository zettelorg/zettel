import { describe, expect, it, vi } from "vitest";

import { ApiError } from "@/api/errors";
import type { PropertyOption, PropertyValue } from "@/api/types";
import { runErasers } from "@/lib/erasers";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";
import { fakeLocks } from "@/test/locks";

import { type CellAt, cellOf, type Change } from "./change";
import { draftOf, keep } from "./kept";
import { type Sending, ValueWrites } from "./writes";

const page = testId("PageId", 1);
const other = testId("PageId", 3);
const column = testId("PropertyId", 2);
const words = (text: string): PropertyValue => ({ kind: "text", text });
const change = (from: string, to: string): Change => ({
  page,
  column,
  kind: "text",
  base: words(from),
  next: words(to),
});
const cell: CellAt = { page, column, kind: "text", base: words("a") };
const refusal = (code: "value_changed" | "forbidden") =>
  new ApiError(409, "no", { code, message: "no such thing", field: null, made: null });
const lost = () => Promise.reject(new TypeError("fetch failed"));

function writes(sending: Partial<Sending> = {}, scope = "a") {
  const send = vi.fn<Sending["send"]>(sending.send ?? (() => Promise.resolve()));
  const look = sending.look ?? (() => Promise.resolve(words("theirs")));
  const here = new ValueWrites(scope, page, { ...sending, send, look });
  // Somebody looks at it.
  here.subscribe(() => undefined);
  return { send, writes: here };
}

/** The tab is loaded anew: what is in memory is gone, and what the browser keeps is there. */
const reload = () => runErasers();

/** What is there again after a reload. */
async function again(sending: Partial<Sending> = {}, scope = "a") {
  await reload();
  const { writes: here, send } = writes(sending, scope);
  await here.restore();
  return { writes: here, send };
}

describe("a value that somebody has typed", () => {
  it("is shown at once, and no longer once the server has it", async () => {
    const { writes: here } = writes();
    const sent = here.write(change("a", "b"));
    expect(here.view().pending.get(cellOf(page, column))).toEqual(words("b"));
    await sent;
    expect(here.view()).toEqual({ pending: new Map(), unsaved: [] });
    expect((await again()).writes.view().unsaved).toEqual([]);
  });

  it("goes over what somebody else has written only if they were shown that, and over that alone", async () => {
    let theirs = "theirs";
    const send: Sending["send"] = ([asked]) =>
      asked?.base?.kind === "text" && asked.base.text === theirs
        ? Promise.resolve()
        : Promise.reject(refusal("value_changed"));
    const { writes: here } = writes({ send, look: () => Promise.resolve(words(theirs)) });
    await here.write(change("a", "mine"));
    const [unsaved] = here.view().unsaved;
    expect(unsaved).toMatchObject({
      change: change("a", "mine"),
      why: { is: "taken", theirs: words("theirs") },
    });
    theirs = "another one";
    await here.again(change("a", "mine"));
    expect(here.view().unsaved[0]?.why).toEqual({ is: "taken", theirs: words("another one") });
    await here.again(change("a", "mine"));
    expect(here.view().unsaved).toEqual([]);
  });

  it("is never sent over another one because the answer was lost", async () => {
    let answers: () => Promise<void> = lost;
    const { writes: here, send } = writes({ send: () => answers() });
    await here.write(change("a", "mine"));
    expect(here.view().unsaved[0]?.why).toEqual({ is: "lost" });
    answers = () => Promise.resolve();
    await here.again(change("a", "mine"));
    expect(here.view().unsaved[0]?.why).toEqual({ is: "taken", theirs: words("theirs") });
    expect(send).toHaveBeenCalledTimes(1);
  });

  it("is stored if the answer that was lost would have said so", async () => {
    const { writes: here } = writes({ send: lost, look: () => Promise.resolve(words("mine")) });
    await here.write(change("a", "mine"));
    await here.again(change("a", "mine"));
    expect(here.view().unsaved).toEqual([]);
  });

  it("is kept with its reason when the server refuses it, also after a reload", async () => {
    const { writes: here } = writes({ send: () => Promise.reject(refusal("forbidden")) });
    await here.write(change("a", "b"));
    expect(here.view().unsaved).toMatchObject([
      { change: change("a", "b"), why: { is: "refused", why: "No such thing" } },
    ]);
    // It is there after the second one as well, until somebody has decided.
    await again();
    const { writes: later } = await again();
    expect(later.view().unsaved).toMatchObject([{ change: change("a", "b"), why: { is: "left" } }]);
    later.drop(change("a", "b"));
    expect((await again()).writes.view().unsaved).toEqual([]);
  });

  it("is kept from its first letter on, and given up with Escape", async () => {
    const { writes: here } = writes();
    here.typing(cell, "hal");
    const { writes: later } = await again();
    expect(later.view().unsaved).toMatchObject([
      { change: change("a", "hal"), why: { is: "left" } },
    ]);
    later.drop(change("a", "hal"));
    later.typing(cell, "hal");
    later.typing(cell, null);
    expect((await again()).writes.view().unsaved).toEqual([]);
  });

  it("is not dropped by another screen of the same page that does not know its cell", async () => {
    const { writes: rows } = writes({ send: lost }, "rows.1");
    await rows.write(change("a", "5"));
    const { writes: properties } = await again({}, "page.1");
    expect(properties.view().unsaved).toEqual([]);
    expect((await again({}, "rows.1")).writes.view().unsaved).toHaveLength(1);
  });

  it("waits for the one before it on the same page", async () => {
    const order: string[] = [];
    const { writes: here } = writes({
      send: ([asked]) => {
        order.push(asked?.next?.kind === "text" ? asked.next.text : "");
        return Promise.resolve();
      },
    });
    const first = here.write(change("a", "b"));
    await vi.waitFor(() => expect(order).toEqual(["b"]));
    await Promise.all([first, here.write(change("b", "c"))]);
    expect(order).toEqual(["b", "c"]);
  });
});

describe("an option that was pressed, whose answer never came", () => {
  const option = (n: number): PropertyOption => ({
    id: testId("OptionId", n),
    name: `Option ${n}`,
    color: "blue",
  });
  const options = (...ns: number[]): PropertyValue | null =>
    ns.length === 0 ? null : { kind: "multi_select", options: ns.map(option) };
  const press = (from: number[], to: number[]): Change => ({
    page,
    column,
    kind: "multi_select",
    base: options(...from),
    next: options(...to),
  });

  it("goes along with the next one", async () => {
    const first = deferred();
    const sent: Change[] = [];
    const { writes: here } = writes({
      send: ([asked]) => {
        if (asked !== undefined) sent.push(asked);
        return sent.length === 1 ? first.promise : Promise.resolve();
      },
      look: () => Promise.resolve(null),
    });
    const one = here.write(press([], [1]));
    await vi.waitFor(() => expect(sent).toHaveLength(1));
    const two = here.write(press([1], [1, 2]));
    first.reject(new TypeError("fetch failed"));
    await Promise.all([one, two]);
    expect(sent.at(-1)).toMatchObject({ base: null, next: options(1, 2) });
    expect(here.view().unsaved).toEqual([]);
  });

  it("is carried on by a press that comes later", async () => {
    let answers = lost;
    const { writes: here } = writes({ send: () => answers(), look: () => Promise.resolve(null) });
    await here.write(press([], [1]));
    answers = lost;
    await here.write(press([], [2]));
    expect(here.view().unsaved[0]?.change.next).toEqual(options(2, 1));
  });
});

describe("many values as one", () => {
  const second: Change = { ...change("c", "d"), page: other };

  it("are kept after a reload, each of them", async () => {
    const { writes: here } = writes({ send: lost });
    await here.writeMany([change("a", "b"), second], null);
    expect((await again()).writes.view().unsaved).toHaveLength(2);
  });

  it("are stored but for the one that somebody else has changed", async () => {
    const { writes: here, send } = writes({
      send: (changes) =>
        changes.some((one) => one.page === other)
          ? Promise.reject(refusal("value_changed"))
          : Promise.resolve(),
    });
    await here.writeMany([change("a", "b"), second], null);
    expect(here.view().unsaved).toMatchObject([
      { change: second, why: { is: "taken", theirs: words("theirs") } },
    ]);
    expect(send).toHaveBeenCalledTimes(3);
  });
});

describe("two tabs", () => {
  it("do not write over what the other one keeps", async () => {
    writes().writes.typing(cell, "one");
    await reload();
    writes().writes.typing({ ...cell, page: other }, "two");
    const { writes: later } = await again();
    expect(later.view().unsaved).toHaveLength(2);
  });

  it("hear of each other, also of one that was opened later, and take over what it leaves", async () => {
    const locks = fakeLocks();
    const { writes: here } = writes();
    await here.restore();
    // The other tab holds a lock of its name, and writes under it.
    const other_ = "0b1c2d3e-0000-4000-8000-000000000001";
    void navigator.locks.request(
      `zettel-values:${other_}`,
      { ifAvailable: false },
      () => new Promise(() => undefined),
    );
    const draft = draftOf("a", other_, cellOf(page, column));
    keep(draft, { change: { ...cell, next: cell.base }, typed: "hal", unheard: [], wrong: null });
    const [key] = Object.keys(window.localStorage).filter((name) => name.endsWith(draft));
    window.dispatchEvent(new StorageEvent("storage", { key: key ?? null, newValue: "{}" }));
    await Promise.resolve();
    expect(here.view().unsaved).toEqual([]);
    locks.die();
    await vi.waitFor(() =>
      expect(here.view().unsaved.map(({ change: { next } }) => next)).toEqual([words("hal")]),
    );
  });

  it("each show what the other one had in the same cell, at once and each by itself", async () => {
    writes().writes.typing(cell, "one");
    await reload();
    writes().writes.typing(cell, "two");
    const { writes: later } = await again();
    const [first, second] = later.view().unsaved;
    const seen = [first?.change.next, second?.change.next];
    expect(seen).toEqual(expect.arrayContaining([words("one"), words("two")]));
    if (second === undefined) throw new Error("one of them is missing");
    later.drop(second.change, second.key);
    expect(later.view().unsaved).toEqual([first]);
  });
});

describe("a value that was typed over one that is not stored yet", () => {
  /** A server that answers when the test says so. */
  function slow() {
    const answers: ReturnType<typeof deferred>[] = [];
    const made = writes({
      send: () => {
        const answer = deferred();
        answers.push(answer);
        return answer.promise;
      },
    });
    const answer = async () => {
      await vi.waitFor(() => expect(answers).not.toHaveLength(0));
      return answers.shift();
    };
    return { ...made, answer };
  }
  const shown = (here: Pick<ValueWrites, "view">) =>
    here.view().unsaved.map(({ change: { next } }) => next);

  it("is shown when its field goes, beside that one, and stays when the screen is left as well", async () => {
    const { writes: here, answer } = slow();
    const sent = here.write(change("a", "5"));
    const first = await answer();
    here.typing({ ...cell, base: words("5") }, "6");
    here.leave(cell);
    expect(shown(here)).toEqual([words("6")]);
    first?.resolve();
    await sent;
    await here.restore();
    expect(shown(here)).toEqual([words("6")]);
    // The one below it is one's own, and nobody else's.
    expect(here.view().unsaved[0]?.change.base).toEqual(words("5"));
    expect(shown((await again()).writes)).toEqual([words("6")]);
  });

  it("does not take it away when it is no value at all", async () => {
    const { writes: here, send, answer } = slow();
    const one = here.write(change("a", "5"));
    const first = await answer();
    const two = here.write(change("5", "6"));
    here.hold({ ...cell, next: words("nonsense") }, { is: "wrong", why: "no" });
    first?.resolve();
    (await answer())?.resolve();
    await Promise.all([one, two]);
    expect(send).toHaveBeenCalledTimes(2);
    expect(shown(here)).toEqual([words("nonsense")]);
  });

  it("is over that one once it has landed, and in no conflict with it", async () => {
    const { writes: here, answer, send } = slow();
    const sent = here.write(change("a", "5"));
    here.typing(cell, "6");
    (await answer())?.resolve();
    await sent;
    void here.write(change("a", "6"));
    await answer();
    expect(send.mock.lastCall?.[0]).toMatchObject([{ base: words("5"), next: words("6") }]);
  });

  it("changes places with one that the server has refused, and neither is gone", async () => {
    let answers = () => Promise.reject<undefined>(refusal("forbidden"));
    const { writes: here } = writes({ send: () => answers() });
    await here.write(change("a", "5"));
    here.typing(cell, "6");
    here.leave(cell);
    const left = here.view().unsaved.find(({ why }) => why.is === "left");
    if (left === undefined) throw new Error("nothing is left");
    answers = () => Promise.resolve(undefined);
    await here.again(left.change, left.key);
    expect(shown(here)).toEqual([words("5")]);
  });
});
