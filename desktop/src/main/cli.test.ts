import { describe, expect, it } from "vitest";

import { refusedSwitches, startHandedOver, startOf } from "./cli.ts";

describe("what a start asks for", () => {
  it.each([
    [["/opt/Zettel/zettel-desktop"], "open"],
    [["/opt/Zettel/zettel-desktop", "--capture"], "capture"],
    [["/opt/Zettel/zettel-desktop", "--enable-features=X", "--capture"], "capture"],
    [["/opt/Zettel/zettel-desktop", "--version"], "version"],
    [["/opt/Zettel/zettel-desktop", "--version", "--capture"], "version"],
    [["/opt/Zettel/zettel-desktop", "--capture=1", "capture", "--Capture"], "open"],
    [["/opt/Zettel/zettel-desktop", "--constructor", "--toString"], "open"],
    [[], "open"],
  ] as const)("reads %j as %s", (argv, start) => {
    expect(startOf(argv)).toBe(start);
  });

  it("is read again when another process hands it over", () => {
    expect(startHandedOver({ start: "capture" })).toBe("capture");
    expect(startHandedOver({ start: "open" })).toBe("open");
    // A second start never makes the first one print its version, or do anything that is not on the list.
    for (const given of [
      { start: "version" },
      { start: "quit" },
      { start: 7 },
      {},
      "capture",
      null,
      undefined,
    ]) {
      expect(startHandedOver(given), JSON.stringify(given)).toBe("open");
    }
  });
});

describe("the switches that the app does not start with", () => {
  const given =
    (...names: string[]) =>
    (name: string): boolean =>
      names.includes(name);

  it("are none for a start without them", () => {
    expect(refusedSwitches(given(), true)).toEqual([]);
    expect(refusedSwitches(given("enable-features", "proxy-server"), true)).toEqual([]);
  });

  it.each([
    "no-sandbox",
    "disable-seccomp-filter-sandbox",
    "disable-gpu-sandbox",
    "disable-web-security",
    "ignore-certificate-errors",
    "ignore-certificate-errors-spki-list",
    "allow-running-insecure-content",
    "disable-site-isolation-trials",
  ])("are --%s, packaged or not", (name) => {
    expect(refusedSwitches(given(name), true)).toEqual([name]);
    expect(refusedSwitches(given(name), false)).toEqual([name]);
  });

  it.each(["remote-debugging-port", "remote-debugging-pipe"])(
    "are --%s for a packaged app, which no program steers",
    (name) => {
      expect(refusedSwitches(given(name), true)).toEqual([name]);
      expect(refusedSwitches(given(name), false)).toEqual([]);
    },
  );

  it("are all that were given", () => {
    expect(refusedSwitches(given("no-sandbox", "remote-debugging-port", "lang"), true)).toEqual([
      "no-sandbox",
      "remote-debugging-port",
    ]);
  });
});
