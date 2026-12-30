import { describe, expect, it } from "vitest";

import { OwnScreen, TRIES } from "./own-screen.ts";

/** A window that writes down what the screen asks of it. */
function windowOf(): { screen: OwnScreen; did: string[] } {
  const did: string[] = [];
  const screen = new OwnScreen({
    load: () => {
      did.push("load");
    },
    gaveUp: (said) => {
      did.push(`gave up: ${said}`);
    },
  });
  return { screen, did };
}

const LOADS = Array.from({ length: TRIES }, () => "load");

describe("the screen that chooses a server", () => {
  it("is loaded once more for each load that failed, a few times", () => {
    const { screen, did } = windowOf();
    for (const _load of LOADS) screen.failed("ERR_FIRST");
    expect(did).toEqual(LOADS);
  });

  it("says so once when the last of them failed too, with what that one said", () => {
    const { screen, did } = windowOf();
    for (const _load of LOADS) screen.failed("ERR_FIRST");
    screen.failed("ERR_LAST");
    expect(did).toEqual([...LOADS, "gave up: ERR_LAST"]);
    // A load that fails after that is one that nobody asked for: nothing more is said, and nothing loaded.
    screen.failed("ERR_LATER");
    expect(did).toEqual([...LOADS, "gave up: ERR_LAST"]);
  });

  it("stays as it is when somebody asks for it while the app has not given up", () => {
    const { screen, did } = windowOf();
    screen.wanted();
    screen.failed("ERR_FIRST");
    screen.wanted();
    expect(did).toEqual(["load"]);
  });

  it("is loaded again when somebody asks for it after that, with all the tries anew", () => {
    const { screen, did } = windowOf();
    for (const _load of [...LOADS, "the last"]) screen.failed("ERR_FIRST");
    did.length = 0;
    screen.wanted();
    expect(did).toEqual(["load"]);
    // Asking twice loads it once.
    screen.wanted();
    for (const _load of LOADS) screen.failed("ERR_AGAIN");
    screen.failed("ERR_AGAIN");
    expect(did).toEqual(["load", ...LOADS, "gave up: ERR_AGAIN"]);
  });
});
