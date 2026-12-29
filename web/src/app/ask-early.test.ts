import { afterEach, describe, expect, it, vi } from "vitest";

import { mockApi } from "@/test/api-mock";

import { askEarly, type EarlyCode } from "./ask-early";

/** The chunks, as functions that only note that they were asked for. */
function chunks() {
  const asked: string[] = [];
  const chunk = (name: string) => () => {
    asked.push(name);
    return Promise.resolve();
  };
  const code: EarlyCode = {
    auth: chunk("auth"),
    shell: chunk("shell"),
    tree: chunk("tree"),
    page: chunk("page"),
    finder: chunk("finder"),
    capture: chunk("capture"),
  };
  return { code, asked };
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("the code that is asked for with the first request", () => {
  it("includes the screen of a page for the address of a page, for a browser that is somebody's", () => {
    window.localStorage.setItem("zettel:person", "somebody");
    const { code, asked } = chunks();
    askEarly("/w/family/p/plan-0190000000007000800000000000000a", code);
    expect(asked).toEqual(["shell", "tree", "finder", "page"]);
  });

  it("leaves the screen of a page out for every other address of a workspace", () => {
    window.localStorage.setItem("zettel:person", "somebody");
    const { code, asked } = chunks();
    askEarly("/w/family", code);
    askEarly("/w/family/settings/members", code);
    expect(asked).not.toContain("page");
  });

  it("asks for the entrance alone in a browser that is nobody's, whatever the address", () => {
    mockApi({});
    const { code, asked } = chunks();
    askEarly("/w/family/p/plan-0190000000007000800000000000000a", code);
    askEarly("/capture", code);
    expect(asked).toEqual(["auth", "auth"]);
  });

  it("asks for the quick note alone at its address, and for nothing of the shell", () => {
    window.localStorage.setItem("zettel:person", "somebody");
    const { code, asked } = chunks();
    askEarly("/capture", code);
    expect(asked).toEqual(["capture"]);
  });
});
