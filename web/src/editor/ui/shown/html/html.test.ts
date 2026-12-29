import { describe, expect, it } from "vitest";

import { follow, MOST_BY_ITSELF } from "@/ui/shown/html";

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
