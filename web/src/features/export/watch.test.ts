import { describe, expect, it } from "vitest";

import type { LastExport, Timestamp } from "@/api/types";
import { testTime } from "@/test/ids";

import { ExportNews } from "./watch";

const early = testTime("2026-12-31T10:00:00Z");
const late = testTime("2026-12-31T11:00:00Z");
const ended_at = testTime("2026-12-31T12:00:00Z");

const never: LastExport = { state: "never" };
const running = (began_at: Timestamp): LastExport => ({ state: "running", began_at });
const whole = (began_at: Timestamp): LastExport => ({ state: "whole", began_at, ended_at });
const broke = (began_at: Timestamp): LastExport => ({
  state: "broke_off",
  began_at,
  ended_at,
  why: "took_too_long",
});

/** What is told after `before`, answer by answer. */
const told = (before: LastExport, ...answers: LastExport[]) => {
  const news = new ExportNews(before);
  return answers.map((last) => news.hear(last));
};

describe("the news of exports", () => {
  it("is each one that breaks off, once", () => {
    expect(told(never, running(early), broke(early), broke(early))).toEqual([
      null,
      "took_too_long",
      null,
    ]);
    expect(told(whole(early), broke(late))).toEqual(["took_too_long"]);
    expect(told(running(early), broke(early), running(late), broke(late))).toEqual([
      "took_too_long",
      null,
      "took_too_long",
    ]);
  });

  it("is nothing that was so before, and nothing of one that is whole", () => {
    expect(told(broke(early), broke(early), running(late), whole(late))).toEqual([
      null,
      null,
      null,
    ]);
  });

  it("is a server that has forgotten one that was running", () => {
    expect(told(running(early), never, never)).toEqual(["server_stopped", null]);
    expect(told(whole(early), never)).toEqual([null]);
  });
});
