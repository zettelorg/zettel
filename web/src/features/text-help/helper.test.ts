import { QueryClient } from "@tanstack/react-query";
import { waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { AiStanding, TextHelpNow } from "@/api/types";
import type { Suggestion } from "@/editor";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";

import { Helper } from "./helper";

const lost = vi.hoisted(() => ({ times: 0 }));
/** The code that is fetched with the first help, which a lost connection keeps away as often as a test says. */
vi.mock("@/lib/fetched-code", async (importActual) => ({
  ...(await importActual<object>()),
  fetched:
    <Code>(fetch: () => Promise<Code>) =>
    () =>
      lost.times-- > 0 ? Promise.reject(new Error("the connection is lost")) : fetch(),
}));
afterEach(() => {
  lost.times = 0;
});

const HELP = "/api/workspaces/{workspace_id}/pages/{page_id}/text-help";
const ONE = `${HELP}/{help_id}` as const;
const STANDING = "GET /api/workspaces/{workspace_id}/assistant";
const AGREE = "PUT /api/workspaces/{workspace_id}/assistant/agreement";

const on = (agreement: Extract<AiStanding, { state: "on" }>["agreement"]): AiStanding => ({
  state: "on",
  model: "large",
  destination: { origin: "https://api.example.org", place: "outside" },
  agreement,
});
const given = on({ state: "given", at: testTime("2026-12-28T10:00:00Z") });

const now = (text: string, state: TextHelpNow["state"], revision: number): TextHelpNow => ({
  id: testId("TextHelpId", 1),
  state,
  blocks:
    text === ""
      ? []
      : [
          {
            id: null,
            indent: 0,
            content: { type: "paragraph", text: [{ type: "text", text, marks: [] }] },
          },
        ],
  revision,
});

function helped(handlers: MockHandlers) {
  const api = mockApi({ [STANDING]: () => given, ...handlers });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const help = new Helper(client, testId("WorkspaceId", 1), testId("PageId", 2));
  const heard: Suggestion[] = [];
  return { api, help, heard, hear: (one: Suggestion) => heard.push(one) };
}

const text = { blocks: now("Teh plan", { state: "done" }, 0).blocks };

describe("whether there is help", () => {
  it("is asked when somebody could want it, and once", async () => {
    const { api, help } = helped({});
    expect(help.standing()).toEqual({ is: "off" });
    expect(api.calls(STANDING)).toHaveLength(0);
    help.want();
    help.want();
    await waitFor(() => expect(help.standing()).toEqual({ is: "ready" }));
    expect(api.calls(STANDING)).toHaveLength(1);
    help.end();
  });

  it("is there once the person has agreed", async () => {
    let standing = on({ state: "missing" });
    const { api, help } = helped({
      [STANDING]: () => standing,
      [AGREE]: () => {
        standing = given;
        return null;
      },
    });
    help.want();
    await waitFor(() =>
      expect(help.standing()).toMatchObject({ is: "asks", host: "api.example.org" }),
    );
    expect(await help.agree()).toBeNull();
    await waitFor(() => expect(help.standing()).toEqual({ is: "ready" }));
    expect(api.calls(AGREE)[0]?.body).toEqual({ origin: "https://api.example.org" });
    help.end();
  });

  it.each([
    ["it is wanted again", (help: Helper) => help.want()],
    ["the connection is back", () => window.dispatchEvent(new Event("online"))],
  ])("is fetched once more when %s", async (_when, again) => {
    const { api, help } = helped({ [STANDING]: () => on({ state: "missing" }) });
    lost.times = 1;
    help.want();
    await waitFor(() => expect(lost.times).toBe(0));
    await waitFor(() => expect(api.calls(STANDING)).toHaveLength(1));
    expect(help.standing()).toEqual({ is: "off" });
    again(help);
    await waitFor(() => expect(help.standing()).toMatchObject({ is: "asks" }));
    help.end();
  });

  it("asks the server once more when that did not answer", async () => {
    let isAway = true;
    const { help, api } = helped({
      [STANDING]: () => (isAway ? apiFailure("unavailable") : given),
    });
    help.want();
    await waitFor(() => expect(api.calls(STANDING).length).toBeGreaterThan(0));
    isAway = false;
    await waitFor(() => {
      help.want();
      expect(help.standing()).toEqual({ is: "ready" });
    });
    help.end();
  });

  it("does not wait for how it stands after the person has agreed", async () => {
    let asked = 0;
    const { help } = helped({
      // The first answer comes, and then none.
      [STANDING]: () => (asked++ === 0 ? on({ state: "missing" }) : new Promise(() => undefined)),
      [AGREE]: () => null,
    });
    help.want();
    await waitFor(() => expect(help.standing()).toMatchObject({ is: "asks" }));
    expect(await help.agree()).toBeNull();
    expect(help.standing()).toEqual({ is: "ready" });
    help.end();
  });
});

describe("a suggestion", () => {
  it("is told as it comes, each time from the state before", async () => {
    const states = [now("The", { state: "running" }, 2), now("The plan", { state: "done" }, 3)];
    const { api, help, heard, hear } = helped({
      [`POST ${HELP}`]: () => now("", { state: "running" }, 1),
      [`GET ${ONE}`]: () => states.shift() ?? apiFailure("not_found"),
    });
    help.ask({ task: "translate", language: "French" }, text, hear);
    await waitFor(() => expect(heard.at(-1)?.is).toBe("whole"));
    expect(heard.map(({ is, blocks }) => [is, blocks.length])).toEqual([
      ["writing", 1],
      ["whole", 1],
    ]);
    expect(api.calls(`POST ${HELP}`)[0]?.body).toEqual({
      task: "translate",
      language: "French",
      blocks: text.blocks,
      before: [],
    });
    expect(api.calls(`GET ${ONE}`).map(({ query }) => query["seen"])).toEqual(["1", "2"]);
  });

  it("says why there is none", async () => {
    for (const [handlers, why] of [
      [{ [`POST ${HELP}`]: () => apiFailure("rate_limited", { retryAfter: 7200 }) }, /in 2 hours/],
      [
        {
          [`POST ${HELP}`]: () => now("", { state: "running" }, 1),
          [`GET ${ONE}`]: () => now("", { state: "failed", why: "too_long" }, 2),
        },
        /Mark less of it/,
      ],
      [
        {
          [`POST ${HELP}`]: () => now("", { state: "running" }, 1),
          [`GET ${ONE}`]: () =>
            now("", { state: "over_limit", resets_at: testTime("2026-12-29T00:00:00Z") }, 2),
        },
        /used what there is for a day/,
      ],
      [
        {
          [`POST ${HELP}`]: () => now("", { state: "running" }, 1),
          [`GET ${ONE}`]: () => apiFailure("not_found"),
        },
        /does not have this suggestion any more/,
      ],
    ] satisfies [MockHandlers, RegExp][]) {
      const { help, heard, hear } = helped(handlers);
      help.ask({ task: "improve" }, text, hear);
      await waitFor(() => expect(heard.at(-1)?.is).toBe("ended"));
      const last = heard.at(-1);
      expect(last?.is === "ended" ? last.why : "").toMatch(why);
    }
  });

  it.each(["pressed again", "left"] as const)(
    "is stopped after a request for that was lost, when Stop is %s",
    async (how) => {
      let isStopped = false;
      let asked = 0;
      const { api, help, heard, hear } = helped({
        [`POST ${HELP}`]: () => now("", { state: "running" }, 1),
        [`GET ${ONE}`]: () => now("The", { state: isStopped ? "stopped" : "running" }, 2),
        [`POST ${ONE}/stop`]: () => {
          asked += 1;
          if (asked === 1) return apiFailure("unavailable");
          isStopped = true;
          return null;
        },
      });
      const running = help.ask({ task: "improve" }, text, hear);
      await waitFor(() => expect(heard.length).toBeGreaterThan(0));
      running.stop();
      await waitFor(() => expect(api.calls(`POST ${ONE}/stop`).length).toBeGreaterThan(0));
      if (how === "left") running.leave();
      else running.stop();
      await waitFor(() => expect(isStopped).toBe(true));
      expect(asked).toBe(2);
      running.leave();
    },
  );

  it("is stopped on the server when nobody wants it any more, and nobody hears of it", async () => {
    let isStopped = false;
    const { api, help, heard, hear } = helped({
      [`POST ${HELP}`]: () => now("", { state: "running" }, 1),
      [`GET ${ONE}`]: () => now("The", { state: isStopped ? "stopped" : "running" }, 2),
      [`POST ${ONE}/stop`]: () => {
        isStopped = true;
        return null;
      },
    });
    const running = help.ask({ task: "improve" }, text, hear);
    await waitFor(() => expect(heard.length).toBeGreaterThan(0));
    running.leave();
    const count = heard.length;
    await waitFor(() => expect(api.calls(`POST ${ONE}/stop`)).toHaveLength(1));
    expect(heard).toHaveLength(count);
  });
});
