import { describe, expect, it } from "vitest";

import { bytes, counted, estimate, many, timeLeft, type Sample } from "./numbers";

describe("numbers in a sentence", () => {
  it("groups the digits of a large one", () => {
    expect(counted(4212)).toBe(new Intl.NumberFormat().format(4212));
    expect(counted(7)).toBe("7");
  });

  it("names one thing in the singular and any other number in the plural", () => {
    expect(many(1, "note", "notes")).toBe("1 note");
    expect(many(0, "note", "notes")).toBe("0 notes");
    expect(many(2, "note", "notes")).toBe("2 notes");
  });
});

describe("the size of a file", () => {
  it("is said in the unit that a file manager would use", () => {
    expect(bytes(0)).toBe("0 kB");
    expect(bytes(950)).toBe("1 kB");
    expect(bytes(312_400_000)).toBe("312 MB");
    expect(bytes(2_040_000_000)).toBe("2.0 GB");
  });

  it("never rounds up to the whole while a part is missing", () => {
    // 1,999,960,000 of 2,000,000,000 bytes is not "2.0 GB of 2.0 GB".
    expect(bytes(1_999_960_000)).toBe("1.9 GB");
    expect(bytes(999_999)).toBe("999 kB");
  });
});

describe("the time that is left", () => {
  it("is said roughly, as it is known roughly", () => {
    expect(timeLeft(20)).toBe("less than a minute");
    expect(timeLeft(90)).toBe("about 2 minutes");
    expect(timeLeft(60 * 59)).toBe("about 59 minutes");
    expect(timeLeft(60 * 60 * 1.4)).toBe("about 1 hour");
    expect(timeLeft(60 * 60 * 5)).toBe("about 5 hours");
  });
});

describe("how long an upload still takes", () => {
  const at = (seconds: number, sent: number): Sample => ({ at: seconds * 1000, sent });

  it("is not guessed from the first seconds", () => {
    expect(estimate([at(0, 0), at(3, 3_000_000)], 100_000_000)).toEqual({ is: "measuring" });
    expect(estimate([], 100)).toEqual({ is: "measuring" });
  });

  it("follows from what has gone through lately", () => {
    // A megabyte a second, 90 to go.
    const samples = [at(0, 0), at(5, 5_000_000), at(10, 10_000_000)];
    expect(estimate(samples, 100_000_000)).toEqual({
      is: "moving",
      perSecond: 1_000_000,
      seconds: 90,
    });
  });

  it("says that nothing goes through instead of counting up for ever", () => {
    const samples = [at(0, 5_000_000), at(6, 5_000_000), at(12, 5_000_000)];
    expect(estimate(samples, 100_000_000)).toEqual({ is: "stalled" });
  });

  it("is over when every byte has gone: the server's answer is what is waited for", () => {
    const samples = [at(0, 0), at(10, 100)];
    expect(estimate(samples, 100)).toEqual({ is: "sent" });
  });
});
