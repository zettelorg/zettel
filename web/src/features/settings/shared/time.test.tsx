import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { testTime } from "@/test/ids";

import { fromNow, When } from "./time";

const now = testTime("2026-12-25T12:00:00Z");

describe("fromNow", () => {
  it.each([
    ["2026-12-25T11:59:40Z", "just now"],
    ["2026-12-25T12:00:20Z", "just now"],
    ["2026-12-25T11:55:00Z", "5 minutes ago"],
    ["2026-12-25T09:00:00Z", "3 hours ago"],
    ["2026-12-24T12:00:00Z", "yesterday"],
    ["2026-12-22T12:00:00Z", "3 days ago"],
    ["2026-12-26T12:00:00Z", "tomorrow"],
    ["2027-01-01T12:00:00Z", "in 7 days"],
    ["2026-10-25T12:00:00Z", "2 months ago"],
    ["2027-03-25T12:00:00Z", "in 3 months"],
    ["2024-12-25T12:00:00Z", "2 years ago"],
  ])("%s is %s", (at, text) => {
    expect(fromNow(testTime(at), now)).toBe(text);
  });
});

describe("When", () => {
  it("is a time element that carries the exact moment", () => {
    render(<When at={testTime("2026-12-18T09:30:00Z")} form="date" />);
    const time = screen.getByText(/2026/);
    expect(time.tagName).toBe("TIME");
    expect(time).toHaveAttribute("datetime", "2026-12-18T09:30:00.000000Z");
  });

  it("says how long ago, and keeps the date for whoever asks", () => {
    render(<When at={testTime("2020-01-01T00:00:00Z")} form="relative" />);
    const time = screen.getByText(/years ago/);
    expect(time).toHaveAttribute("title", expect.stringContaining("20"));
  });
});
