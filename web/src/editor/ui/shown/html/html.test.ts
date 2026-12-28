import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { writeStored } from "@/lib/storage";
import { testId } from "@/test/ids";

import { answerFor } from "./agreed";
import { askBrowser, forgetBrowser, holding } from "./holding";
import { librariesFor, usesJquery } from "./libraries";
import { begins, ends, forgive, isNoted, mayStart, PATIENCE } from "./running";
import { follow, MOST_BY_ITSELF } from "./useHeight";

describe("jQuery", () => {
  it.each([
    [`<script>$("p").hide()</script>`, true],
    [`<script>$(function () {})</script>`, true],
    [`<script>jQuery.each([], f)</script>`, true],
    [`<script>\n$.trim(" ")</script>`, true],
    ["<script>let a = `${b}`; const c = `$${d}`</script>", false],
    [`<script>a$(1); my.$(2)</script>`, false],
    [`<p>It costs $(5)</p>`, false],
    [`<p>nothing</p>`, false],
  ])("%s", (html, expected) => {
    expect(usesJquery(html)).toBe(expected);
  });

  it("is given as its own text, and only to a source that uses it", async () => {
    expect(await librariesFor("<script>1</script>")).toEqual([]);
    const [jquery] = await librariesFor("<script>$('p')</script>");
    expect(jquery).toContain("jQuery v3.8.0");
  });
});

/** The line between the tabs of a browser, on which one other tab answers if it is alive. */
class Tabs {
  static alive: string[] = [];
  onmessage: ((event: { data: unknown }) => void) | null = null;
  postMessage(): void {
    for (const alive of Tabs.alive) this.onmessage?.({ data: { alive } });
  }
}

describe("a block that stopped a page", () => {
  const answered = (block: string): boolean[] => {
    const said: boolean[] = [];
    mayStart(block, (may) => said.push(may));
    return said;
  };
  beforeEach(() => {
    vi.useFakeTimers();
    Tabs.alive = [];
    vi.stubGlobal("BroadcastChannel", Tabs);
  });
  afterEach(() => {
    ends("p/a");
  });

  it("is noted before it runs, for as long as it runs", () => {
    expect(answered("p/a")).toEqual([true]);
    begins("p/a");
    expect(isNoted("p/a")).toBe(true);
    vi.advanceTimersByTime(60_000);
    expect(isNoted("p/a")).toBe(true);
    ends("p/a");
    expect(isNoted("p/a")).toBe(false);
  });

  it("does not start by itself in whatever tab, until somebody wants it to", () => {
    writeStored("html-running:gone:p/a", "runs");
    const said = answered("p/a");
    expect(said).toEqual([]);
    vi.advanceTimersByTime(PATIENCE);
    expect(said).toEqual([false]);
    expect(answered("p/b")).toEqual([true]);
    expect(answered("q/a")).toEqual([true]);
    forgive("p/a");
    expect(answered("p/a")).toEqual([true]);
  });

  it("starts when every tab that has a note of it is alive", () => {
    writeStored("html-running:one:p/a", "runs");
    Tabs.alive = ["one"];
    expect(answered("p/a")).toEqual([true]);
    writeStored("html-running:gone:p/a", "runs");
    const said = answered("p/a");
    vi.advanceTimersByTime(PATIENCE);
    expect(said).toEqual([false]);
  });

  it("leaves no note when the page is left, or is hidden and lives on", () => {
    const seen = (state: DocumentVisibilityState) => {
      vi.spyOn(document, "visibilityState", "get").mockReturnValue(state);
      document.dispatchEvent(new Event("visibilitychange"));
    };
    begins("p/a");
    window.dispatchEvent(new Event("pagehide"));
    expect(isNoted("p/a")).toBe(false);
    window.dispatchEvent(new Event("pageshow"));
    expect(isNoted("p/a")).toBe(true);
    // A block can stop the page in just that moment.
    seen("hidden");
    expect(isNoted("p/a")).toBe(true);
    vi.advanceTimersByTime(PATIENCE);
    expect(isNoted("p/a")).toBe(false);
    seen("visible");
    expect(isNoted("p/a")).toBe(true);
  });
});

describe("whether the browser holds a script in", () => {
  beforeEach(() => forgetBrowser());
  afterEach(() => forgetBrowser());

  it("is no without an answer in time, and an answer that comes late still counts", () => {
    vi.useFakeTimers();
    askBrowser();
    askBrowser();
    const [probe, ...others] = document.querySelectorAll("iframe");
    expect(others).toEqual([]);
    expect(holding.get()).toBe("unknown");
    vi.runAllTimers();
    expect(holding.get()).toBe("no");
    const says = (data: unknown, source: MessageEventSource | null | undefined) =>
      window.dispatchEvent(new MessageEvent("message", { data, source: source ?? null }));
    says({ is: "held" }, window);
    says("held", probe?.contentWindow);
    says({ is: "yes" }, probe?.contentWindow);
    expect(holding.get()).toBe("no");
    says({ is: "held" }, probe?.contentWindow);
    expect(holding.get()).toBe("yes");
    // A connection that works after all takes back what was said before, for good.
    says({ is: "open" }, probe?.contentWindow);
    says({ is: "held" }, probe?.contentWindow);
    expect(holding.get()).toBe("no");
  });
});

describe("a yes", () => {
  const block = { page: testId("PageId", 1), id: "a" };
  const html = "<script>1</script>";

  it("is about exactly one source of one block of one page", () => {
    answerFor(block, html).keep(true);
    expect(answerFor(block, html).isYes()).toBe(true);
    expect(answerFor(block, `${html} `).isYes()).toBe(false);
    expect(answerFor({ ...block, id: "b" }, html).isYes()).toBe(false);
    expect(answerFor({ ...block, page: testId("PageId", 2) }, html).isYes()).toBe(false);
    answerFor(block, html).keep(false);
    expect(answerFor(block, html).isYes()).toBe(false);
  });

  it("is not kept for a block without a name", () => {
    for (const nameless of [
      { page: null, id: "a" },
      { ...block, id: "" },
    ]) {
      answerFor(nameless, html).keep(true);
      expect(answerFor(nameless, html).isYes()).toBe(false);
    }
  });
});

describe("the height that a block has by itself", () => {
  it("follows what it shows within limits, and stands still under one that jumps", () => {
    expect(follow(null, 1e9).height).toBe(MOST_BY_ITSELF);
    let own = follow(null, 100);
    const seen: number[] = [];
    for (let n = 0; n < 20; n++) {
      own = follow(own, n % 2 === 0 ? 400 : 100);
      seen.push(own.height);
    }
    expect(seen.slice(0, 4)).toEqual([400, 100, 400, 100]);
    expect(new Set(seen.slice(-10))).toEqual(new Set([400]));
    expect(follow(own, 500).height).toBe(500);
  });
});
