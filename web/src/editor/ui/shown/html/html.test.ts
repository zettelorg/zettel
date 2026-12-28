import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { writeStored } from "@/lib/storage";
import { testId } from "@/test/ids";

import { madeId } from "../../../schema/ids";
import { hashOf, keep, lose, newYes, saysAbout, type Source, sourceOf, type Yes } from "./agreed";
import { askBrowser, forgetBrowser, holding } from "./holding";
import { librariesFor, usesJquery } from "./libraries";
import { begins, isNoted, PATIENCE, settle } from "./running";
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

/** The line between the pages of a browser, on which the pages that are alive answer. */
class Tabs {
  static alive: string[] = [];
  onmessage: ((event: { data: unknown }) => void) | null = null;
  postMessage(): void {
    for (const alive of Tabs.alive) this.onmessage?.({ data: { alive } });
  }
}

const page = testId("PageId", 1);
const SCRIPT = "<script>1</script>";

/** A source in a block of that page. */
function sourceIn(block: string, html = SCRIPT, on = page): Source {
  const source = sourceOf({ page: on, id: madeId(block) }, html);
  if (!source) throw new Error("The block has a name");
  return source;
}

describe("scripts that were running when their page stopped", () => {
  /** Whether it is known at once what became of the scripts of a source. */
  const isSettled = (source: Source): boolean => {
    let isDone = false;
    settle(source, () => (isDone = true));
    return isDone;
  };
  /** Another page has noted that it runs the scripts of a source, and is gone or alive. */
  const noted = (tab: string, source: Source, by: Yes) =>
    writeStored(`html-running:${tab}`, JSON.stringify({ ...source, tab, yes: by.yes }));
  const notes = () => Object.keys(localStorage).filter((name) => name.includes("html-running"));

  beforeEach(() => {
    vi.useFakeTimers();
    Tabs.alive = [];
    vi.stubGlobal("BroadcastChannel", Tabs);
  });

  it("are noted before they start, for as long as they run, also while nobody looks at the page", () => {
    const a = sourceIn("a");
    expect(isSettled(a)).toBe(true);
    const ends = begins(a, newYes());
    expect(isNoted(a)).toBe(true);
    vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    document.dispatchEvent(new Event("visibilitychange"));
    vi.advanceTimersByTime(60_000);
    expect(isNoted(a)).toBe(true);
    ends();
    expect(isNoted(a)).toBe(false);
    expect(notes()).toEqual([]);
  });

  it("lose their yes, and the note goes with it", () => {
    const [a, yes] = [sourceIn("a"), newYes()];
    keep(a, yes);
    noted("gone", a, yes);
    expect(isSettled(a)).toBe(false);
    expect(saysAbout(a)).toEqual(yes);
    vi.advanceTimersByTime(PATIENCE);
    expect(saysAbout(a)).toBe("endless");
    expect(notes()).toEqual([]);
    // Somebody says yes again, knowing that: nothing takes that away.
    const again = newYes();
    keep(a, again);
    expect(isSettled(a)).toBe(true);
    expect(saysAbout(a)).toEqual(again);
  });

  it("do not take away a yes that was given since", () => {
    const [a, old, since] = [sourceIn("a"), newYes(), newYes()];
    keep(a, since);
    noted("gone", a, old);
    expect(isSettled(a)).toBe(false);
    vi.advanceTimersByTime(PATIENCE);
    expect(saysAbout(a)).toEqual(since);
    expect(notes()).toEqual([]);
  });

  it("keep their yes when every page that has a note of them is alive", () => {
    const [a, yes] = [sourceIn("a"), newYes()];
    keep(a, yes);
    noted("one", a, yes);
    Tabs.alive = ["one"];
    expect(isSettled(a)).toBe(true);
    expect(saysAbout(a)).toEqual(yes);
    expect(notes()).toHaveLength(1);
    noted("gone", a, yes);
    expect(isSettled(a)).toBe(false);
    vi.advanceTimersByTime(PATIENCE);
    expect(saysAbout(a)).toBe("endless");
    expect(notes()).toEqual(["zettel:html-running:one"]);
  });

  it("are those of one block of one page: nothing is waited for elsewhere", () => {
    const [a, yes] = [sourceIn("a"), newYes()];
    keep(a, yes);
    noted("gone", a, yes);
    expect(isSettled(sourceIn("b"))).toBe(true);
    expect(isSettled(sourceIn("a", SCRIPT, testId("PageId", 2)))).toBe(true);
    expect(saysAbout(a)).toEqual(yes);
    // Another source of the same block: its note goes, and the yes of that other source with it.
    expect(isSettled(sourceIn("a", "<script>2</script>"))).toBe(false);
    vi.advanceTimersByTime(PATIENCE);
    expect(saysAbout(a)).toBe("endless");
  });

  it("leave nothing behind that nobody can read", () => {
    writeStored("html-running:gone:p/a", "runs");
    writeStored(
      "html-running:x",
      JSON.stringify({ ...sourceIn("a"), block: "a b", tab: "x", yes: "y" }),
    );
    writeStored("html-running:y", "{");
    expect(isSettled(sourceIn("a"))).toBe(true);
    expect(notes()).toEqual([]);
  });

  it("leave no note when the page is left or put to sleep, which only a page that lives can do", () => {
    const a = sourceIn("a");
    const ends = begins(a, newYes());
    for (const [leaves, comes] of [
      ["pagehide", "pageshow"],
      ["freeze", "resume"],
    ] as const) {
      window.dispatchEvent(new Event(leaves));
      expect(isNoted(a)).toBe(false);
      window.dispatchEvent(new Event(comes));
      expect(isNoted(a)).toBe(true);
    }
    ends();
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
  const block = { page, id: madeId("a") };
  const html = SCRIPT;
  const kept = () => localStorage.getItem("zettel:html-scripts");

  it("is about exactly one source of one block of one page", () => {
    const yes = newYes();
    keep(sourceOf(block, html), yes);
    expect(saysAbout(sourceOf(block, html))).toEqual(yes);
    expect(saysAbout(sourceOf(block, `${html} `))).toBeNull();
    expect(saysAbout(sourceOf({ ...block, id: madeId("b") }, html))).toBeNull();
    expect(saysAbout(sourceOf({ ...block, page: testId("PageId", 2) }, html))).toBeNull();
    keep(sourceOf(block, html), null);
    expect(saysAbout(sourceOf(block, html))).toBeNull();
    expect(kept()).toBeNull();
  });

  it("is about every unit of the source: half a character is not the same as another half", () => {
    const [high, other] = [String.fromCharCode(0xd800), String.fromCharCode(0xd801)];
    const hashes = [`a${high}`, `a${other}`, `a${String.fromCharCode(0xfffd)}`, "a"].map(hashOf);
    expect(new Set(hashes).size).toBe(4);
    expect(hashOf("abc")).toMatch(/^[0-9a-f]{64}$/);
    expect(hashOf("abc")).toBe(hashOf("abc"));
  });

  it("is not kept for a block without a name", () => {
    for (const nameless of [
      { page: null, id: madeId("a") },
      { page, id: null },
    ]) {
      expect(sourceOf(nameless, html)).toBeNull();
    }
    keep(null, newYes());
    expect(saysAbout(null)).toBeNull();
    expect(kept()).toBeNull();
  });

  // Each part is a field of its own, and is read by its own rule: nothing that somebody writes into one
  // of them, an id above all, is ever taken for another.
  it("is found by comparing every part, and nothing that is kept is taken apart", () => {
    const [other, evil] = [testId("PageId", 2), hashOf("<script>evil()</script>")];
    const yes = { yes: "y" };
    // What an id with spaces once made of a yes for a harmless block.
    writeStored("html-scripts", `${page}/a ${other}/victim/${evil} z/${hashOf(html)}`);
    expect(saysAbout({ page: other, block: madeId("victim"), hash: evil })).toBeNull();
    const wrong = [
      { page, block: `a ${other}/victim/${evil} z`, hash: hashOf(html), says: yes },
      { page: "another", block: "victim", hash: evil, says: yes },
      { page: other, block: "victim", hash: evil.slice(1), says: yes },
      { page: other, block: "victim", hash: evil, says: "yes" },
      { page: other, block: "victim", hash: evil, says: { yes: 1 } },
      { page: other, block: ["victim"], hash: evil, says: yes },
      [other, "victim", evil, yes],
      "yes",
      null,
    ];
    writeStored("html-scripts", JSON.stringify(wrong));
    expect(saysAbout({ page: other, block: madeId("victim"), hash: evil })).toBeNull();
    expect(saysAbout(sourceOf(block, html))).toBeNull();
    writeStored(
      "html-scripts",
      JSON.stringify({ page: other, block: "victim", hash: evil, says: yes }),
    );
    expect(saysAbout({ page: other, block: madeId("victim"), hash: evil })).toBeNull();
    writeStored(
      "html-scripts",
      JSON.stringify([{ page: other, block: "victim", hash: evil, says: yes }]),
    );
    expect(saysAbout({ page: other, block: madeId("victim"), hash: evil })).toEqual(yes);
  });

  it("is gone when its scripts are stopped, and the next one is not", () => {
    const [source, yes, later] = [sourceIn("a"), newYes(), newYes()];
    keep(source, yes);
    lose(source, later, "flooded");
    expect(saysAbout(source)).toEqual(yes);
    lose(source, yes, "flooded");
    expect(saysAbout(source)).toBe("flooded");
    keep(source, later);
    lose(source, yes, "greedy");
    expect(saysAbout(source)).toEqual(later);
  });

  it("is forgotten when there are too many, the oldest first", () => {
    const first = sourceIn("first");
    keep(first, newYes());
    for (let n = 0; n < 499; n++) keep(sourceIn(`b${n}`), newYes());
    expect(saysAbout(first)).not.toBeNull();
    keep(sourceIn("last"), newYes());
    expect(saysAbout(first)).toBeNull();
    expect(saysAbout(sourceIn("b0"))).not.toBeNull();
    expect(saysAbout(sourceIn("last"))).not.toBeNull();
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
