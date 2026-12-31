import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { PATIENCE } from "@/lib/patience";
import { eraseStored } from "@/lib/storage";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";
import { fakeLocks } from "@/test/locks";

import { DoneBefore } from "./errors";
import { SURE_MS } from "./named-once";
import { request } from "./request";
import type { PageNode } from "./types";

const workspace_id = testId("WorkspaceId", 1);
const W = "/api/workspaces/{workspace_id}";

type Reply = Response | Error | Promise<Response>;

/** Answers one request after the other, and gives the name that each was sent with. */
function serve(...replies: readonly Reply[]) {
  const left = [...replies];
  const names: (string | null)[] = [];
  vi.stubGlobal("fetch", (_url: string, init: RequestInit) => {
    names.push(new Headers(init.headers).get("Change-Key"));
    const reply = left.shift() ?? new TypeError("Failed to fetch");
    return reply instanceof Error ? Promise.reject(reply) : Promise.resolve(reply);
  });
  return names;
}

const refusal = (status: number, code: string) =>
  Response.json({ code, message: code, field: null, made: null }, { status });
const made = () => Response.json({}, { status: 201 });
const lost = () => new TypeError("Failed to fetch");

const tag = (name = "Garden") =>
  request(`POST ${W}/tags`, { path: { workspace_id }, body: { name, color: "green" } }).catch(
    () => null,
  );
const page = (title: PageNode["title"]) =>
  request(`POST ${W}/pages`, {
    path: { workspace_id },
    body: { space_id: testId("SpaceId", 1), title },
  }).catch(() => null);

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

/** How a page says that it waits: with a lock, or with a note where the browser has none. */
const browsers = [
  { browser: "a browser with locks", start: () => void fakeLocks() },
  { browser: "a browser without locks", start: () => undefined },
];

describe.each(browsers)(
  "something that is made, and sent again by hand, in $browser",
  ({ start }) => {
    beforeEach(start);

    it.each([
      ["no answer came", lost],
      ["the server could not say what became of it", () => refusal(504, "outcome_unknown")],
      ["something in between answered", () => new Response("Bad gateway", { status: 502 })],
    ])("has the same name when %s", async (_why, reply) => {
      const names = serve(reply(), made());
      await tag();
      await tag();
      expect(names[1]).toBe(names[0]);
    });

    it("has a new one once it was made, or refused", async () => {
      const names = serve(made(), refusal(409, "conflict"), made());
      await tag();
      await tag();
      await tag();
      expect(new Set(names).size).toBe(3);
    });

    it("has a new one when anything in it is another", async () => {
      const names = serve(lost(), made());
      await tag("Garden");
      await tag("Garden shed");
      expect(names[1]).not.toBe(names[0]);
    });

    it("keeps its name while the server does not look", async () => {
      const names = serve(lost(), refusal(401, "unauthenticated"), made());
      await tag();
      await tag();
      await tag();
      expect(new Set(names).size).toBe(1);
    });

    it("is a second thing while the first is still on its way", async () => {
      const names = serve(made(), made());
      await Promise.all([tag(), tag()]);
      expect(new Set(names).size).toBe(2);
    });

    it("is a new thing after a day, when the server has forgotten the name", async () => {
      const names = serve(lost(), made());
      await tag();
      vi.setSystemTime(Date.now() + 25 * 60 * 60 * 1000);
      await tag();
      expect(names[1]).not.toBe(names[0]);
    });

    it("is a page only if somebody gave it a title", async () => {
      const names = serve(lost(), made(), lost(), made());
      await page("Soup");
      await page("Soup");
      await page("");
      await page("");
      expect(names[1]).toBe(names[0]);
      expect(names[3]).not.toBe(names[2]);
    });

    it("is told from what only changes: that has a new name every time", async () => {
      const names = serve(lost(), made());
      const rename = () =>
        request("PATCH /api/me", { body: { display_name: "Ana" } }).catch(() => null);
      await rename();
      await rename();
      expect(names[1]).not.toBe(names[0]);
    });

    it("has the same name after a reload in between", async () => {
      const names = serve(lost(), made());
      await tag();
      vi.resetModules();
      const again = await import("./request");
      await again.request(`POST ${W}/tags`, {
        path: { workspace_id },
        body: { name: "Garden", color: "green" },
      });
      expect(names[1]).toBe(names[0]);
    });
  },
);

describe("something that the server has made before", () => {
  const path = { workspace_id, page_id: testId("PageId", 7), thread_id: testId("ThreadId", 3) };
  const comment_id = testId("CommentId", 5);
  const T = `${W}/pages/{page_id}/threads/{thread_id}`;
  const done = () =>
    Response.json(
      {
        code: "already_done",
        message: "done",
        field: null,
        made: { kind: "comment", comment_id },
      },
      { status: 409 },
    );
  const answer = () =>
    request(`POST ${T}/comments`, {
      path,
      body: { text: [{ type: "text", text: "Done.", marks: [] }] },
    }).catch((error: unknown) => error);
  const thread = () => Response.json({ items: [{ id: comment_id }], next: null });

  it("is answered as if nothing had happened a moment later", async () => {
    const names = serve(lost(), done(), thread(), thread());
    await answer();
    vi.setSystemTime(Date.now() + SURE_MS - 1);
    expect(await answer()).toMatchObject({ id: comment_id });
    expect(names[1]).toBe(names[0]);
  });

  it("fails and says so when it comes later, and the next one is a new thing", async () => {
    const names = serve(lost(), done(), made());
    await answer();
    vi.setSystemTime(Date.now() + SURE_MS);
    const failed = await answer();
    expect(failed).toBeInstanceOf(DoneBefore);
    expect(failed).toMatchObject({ lost: "news", code: "already_done" });
    expect(names[1]).toBe(names[0]);
    // The same words once more: she has looked, and means another one.
    await answer();
    expect(names).toHaveLength(3);
    expect(names[2]).not.toBe(names[0]);
  });
});

describe("a clock that was set back", () => {
  it("does not make an old request look like one of a moment ago", async () => {
    const conflict = () => refusal(409, "already_done");
    const names = serve(lost(), conflict());
    await tag();
    vi.setSystemTime(Date.now() - 3 * 60 * 60 * 1000);
    const failed = await request(`POST ${W}/tags`, {
      path: { workspace_id },
      body: { name: "Garden", color: "green" },
    }).catch((error: unknown) => error);
    expect(names).toHaveLength(2);
    expect(names[1]).toBe(names[0]);
    expect(failed).toBeInstanceOf(DoneBefore);
  });
});

/**
 * The code of the app as another page has it: with nothing in its memory, and with all that the
 * browser has kept, for the tab too. That is what a page finds after a reload, and what a tab finds
 * that was made with "Duplicate tab".
 */
async function otherPage() {
  vi.resetModules();
  const { request: ask } = await import("./request");
  return () =>
    ask(`POST ${W}/tags`, { path: { workspace_id }, body: { name: "Garden", color: "green" } });
}

/** Something that this page has sent and still waits for, for as long as a test needs that. */
async function onItsWay() {
  const { promise, resolve } = deferred();
  const names = serve(
    promise.then(() => made()),
    made(),
    made(),
  );
  const sent = tag();
  await vi.waitUntil(() => names.length === 1);
  return {
    names,
    arrives: async () => {
      resolve();
      await sent;
    },
  };
}

const leave = () => window.dispatchEvent(new Event("pagehide"));
const comeBack = () => window.dispatchEvent(new Event("pageshow"));

describe.each(browsers)("the same thing in another page, in $browser", ({ start }) => {
  beforeEach(start);

  it("is a second thing in a duplicate of the tab while the first one waits for its answer", async () => {
    const { names, arrives } = await onItsWay();
    const send = await otherPage();
    await send();
    vi.setSystemTime(Date.now() + PATIENCE / 2);
    await send();
    expect(new Set(names).size).toBe(3);
    await arrives();
  });

  it("is the same one after a reload that did not wait for the answer", async () => {
    const { names, arrives } = await onItsWay();
    leave();
    const send = await otherPage();
    await send();
    expect(names[1]).toBe(names[0]);
    await arrives();
  });

  it("is a second thing while a page waits that was left, and that the browser brought back", async () => {
    const { names, arrives } = await onItsWay();
    leave();
    comeBack();
    const send = await otherPage();
    await send();
    expect(names[1]).not.toBe(names[0]);
    await arrives();
  });

  it("is the same one once the first page has heard that nobody knows", async () => {
    const names = serve(lost(), made());
    await tag();
    const send = await otherPage();
    await send();
    expect(names[1]).toBe(names[0]);
  });

  it("stays a second thing in the page itself, however long the first takes", async () => {
    const { names, arrives } = await onItsWay();
    vi.setSystemTime(Date.now() + PATIENCE + 1);
    await tag();
    expect(names[1]).not.toBe(names[0]);
    await arrives();
  });

  it("is not noted again for a person who has signed out meanwhile", async () => {
    const { arrives } = await onItsWay();
    eraseStored();
    leave();
    comeBack();
    expect(window.localStorage).toHaveLength(0);
    await arrives();
  });
});

describe("the same thing after its page has died without a word", () => {
  it("is the same one at once where the browser has locks", async () => {
    const { die, held } = fakeLocks();
    const { names, arrives } = await onItsWay();
    expect(held()).toEqual([`zettel-unanswered:${names[0]}`]);
    die();
    const send = await otherPage();
    await send();
    expect(names[1]).toBe(names[0]);
    await arrives();
    expect(held()).toEqual([]);
  });

  it("is the same one elsewhere once no answer can come any more", async () => {
    const { names, arrives } = await onItsWay();
    const send = await otherPage();
    await send();
    expect(names[1]).not.toBe(names[0]);
    vi.setSystemTime(Date.now() + PATIENCE + 1);
    await send();
    expect(names[2]).toBe(names[0]);
    await arrives();
  });
});

describe("a browser with locks", () => {
  it("knows of a page that waits for as long as it does, and leaves nothing behind", async () => {
    const { held } = fakeLocks();
    const { names, arrives } = await onItsWay();
    const send = await otherPage();
    vi.setSystemTime(Date.now() + PATIENCE + 1);
    await send();
    expect(names[1]).not.toBe(names[0]);
    // The first page alone has one, also after it was left and brought back.
    leave();
    comeBack();
    comeBack();
    await vi.waitUntil(() => held().length === 1);
    await arrives();
    await vi.waitUntil(() => held().length === 0);
  });

  it("gives one name to one of two pages that send at once what nobody waits for", async () => {
    fakeLocks();
    const names = serve(lost(), made(), made());
    await tag();
    const send = await otherPage();
    await Promise.all([tag(), send()]);
    expect(new Set(names).size).toBe(2);
  });

  it("does with a note where it gives no lock", async () => {
    const refuse = () => Promise.reject(new DOMException("no", "SecurityError"));
    const locks = { request: refuse };
    vi.stubGlobal("navigator", Object.assign(Object.create(navigator), { locks }));
    const { names, arrives } = await onItsWay();
    const send = await otherPage();
    await send();
    expect(names[1]).not.toBe(names[0]);
    leave();
    await send();
    expect(names[2]).toBe(names[0]);
    await arrives();
  });
});
