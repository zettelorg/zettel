import { describe, expect, it } from "vitest";

import { timestamp } from "@/api/boundary";
import { daysFromNow } from "@/test/ids";

import { dayOf, endOf, isOver, today } from "./end-day";

describe("the day on which a link ends", () => {
  it("is the last moment of the day that was picked, where the person is", () => {
    expect(endOf("2030-05-17")).toBe(timestamp(new Date(2030, 4, 17, 23, 59, 59, 999)));
    expect(dayOf(timestamp(new Date(2030, 4, 17, 23, 59, 59, 999)))).toBe("2030-05-17");
    expect(dayOf(timestamp(new Date(2030, 4, 17, 0, 0, 0, 0)))).toBe("2030-05-17");
  });

  it.each(["", "2030-5-17", "2030-02-31", "17.05.2030", "2030-13-01"])(
    "is none for %j, which is no day",
    (text) => {
      expect(endOf(text)).toBeNull();
    },
  );

  it("can be today, and is over only once its moment has come", () => {
    const end = endOf(today());
    expect(end !== null && end > timestamp(new Date())).toBe(true);
    expect(isOver(end)).toBe(false);
    expect(isOver(null)).toBe(false);
    expect(isOver(daysFromNow(-1))).toBe(true);
  });
});
