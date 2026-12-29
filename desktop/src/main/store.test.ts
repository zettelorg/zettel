import { mkdtempSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { ServerAddress } from "./server.ts";
import {
  choose,
  chosen,
  find,
  forget,
  load,
  NONE,
  parse,
  print,
  remember,
  save,
  ServerId,
  STORE_FILE,
  type Servers,
} from "./store.ts";

function address(origin: string): ServerAddress {
  const read = ServerAddress.remembered(origin);
  if (read === null) throw new Error(`${origin} is no origin`);
  return read;
}

const HOME = address("https://notes.example.org");
const WORK = address("https://work.example.org");
const ID = "0b0e6f0a-3c1d-4f6e-9a55-2f4f3f0c8a11";

function origins(servers: Servers): string[] {
  return servers.list.map((server) => server.address.origin);
}

describe("the list of servers", () => {
  it("remembers an address and chooses it", () => {
    const [first, home] = remember(NONE, HOME);
    const [both, work] = remember(first, WORK);
    expect(origins(both)).toEqual([HOME.origin, WORK.origin]);
    expect(chosen(first)?.id.is(home.id)).toBe(true);
    expect(chosen(both)?.id.is(work.id)).toBe(true);
    expect(home.id.is(work.id)).toBe(false);
  });

  it("keeps the name of an address that it knows already, so that its session stays", () => {
    const [first, home] = remember(NONE, HOME);
    const [both] = remember(first, WORK);
    const [again, known] = remember(both, address(HOME.origin));
    expect(origins(again)).toEqual([HOME.origin, WORK.origin]);
    expect(known.id.is(home.id)).toBe(true);
    expect(chosen(again)?.id.is(home.id)).toBe(true);
  });

  it("chooses only a server of the list", () => {
    const [first, home] = remember(NONE, HOME);
    const [both] = remember(first, WORK);
    expect(chosen(choose(both, home.id))?.address.origin).toBe(HOME.origin);
    const stranger = ServerId.make();
    expect(choose(both, stranger)).toBe(both);
    expect(find(both, stranger)).toBeNull();
  });

  it("forgets a server, and chooses none if it was the chosen one", () => {
    const [first, home] = remember(NONE, HOME);
    const [both, work] = remember(first, WORK);
    const withoutHome = forget(both, home.id);
    expect(origins(withoutHome)).toEqual([WORK.origin]);
    expect(chosen(withoutHome)?.id.is(work.id)).toBe(true);
    const withoutWork = forget(both, work.id);
    expect(origins(withoutWork)).toEqual([HOME.origin]);
    expect(chosen(withoutWork)).toBeNull();
  });
});

describe("the file of the servers", () => {
  it("is read back as it was written", () => {
    const [first] = remember(NONE, HOME);
    const [both, work] = remember(first, WORK);
    const read = parse(print(both));
    expect(origins(read)).toEqual([HOME.origin, WORK.origin]);
    expect(chosen(read)?.id.is(work.id)).toBe(true);
    expect(print(read)).toBe(print(both));
  });

  it.each([
    ["no JSON", "{"],
    ["nothing", ""],
    ["a list", "[]"],
    ["null", "null"],
    ["another version", JSON.stringify({ version: 2, servers: [], chosen: null })],
    ["no list", JSON.stringify({ version: 1, servers: "none", chosen: null })],
    ["a missing part", JSON.stringify({ version: 1, servers: [] })],
  ])("is empty when it holds %s", (_what, text) => {
    expect(parse(text)).toEqual(NONE);
  });

  it("drops an entry that is no id with an address of http or https", () => {
    const entries = [
      { id: ID, origin: "https://notes.example.org" },
      { id: "../../etc", origin: "https://one.example.org" },
      { id: ID.toUpperCase(), origin: "https://two.example.org" },
      { id: "1b0e6f0a-3c1d-4f6e-9a55-2f4f3f0c8a11", origin: "file:///etc/passwd" },
      { id: "2b0e6f0a-3c1d-4f6e-9a55-2f4f3f0c8a11", origin: "https://notes.example.org/w" },
      { id: "3b0e6f0a-3c1d-4f6e-9a55-2f4f3f0c8a11", origin: "javascript:alert(1)" },
      { id: "4b0e6f0a-3c1d-4f6e-9a55-2f4f3f0c8a11" },
      "https://notes.example.org",
      null,
    ];
    const read = parse(JSON.stringify({ version: 1, servers: entries, chosen: ID }));
    expect(origins(read)).toEqual(["https://notes.example.org"]);
    expect(chosen(read)?.id.text).toBe(ID);
  });

  it("chooses none when the chosen one is not on the list", () => {
    const servers = [{ id: ID, origin: "https://notes.example.org" }];
    for (const wrong of ["5b0e6f0a-3c1d-4f6e-9a55-2f4f3f0c8a11", "home", 7, null]) {
      const read = parse(JSON.stringify({ version: 1, servers, chosen: wrong }));
      expect(read.chosen, String(wrong)).toBeNull();
      expect(origins(read)).toEqual(["https://notes.example.org"]);
    }
  });

  it("is written whole, for its owner alone, and read from the disk", () => {
    const folder = mkdtempSync(join(tmpdir(), "zettel-desktop-store-"));
    const path = join(folder, "data", STORE_FILE);
    expect(load(path)).toEqual(NONE);

    const [servers] = remember(NONE, HOME);
    save(path, servers);
    save(path, servers);
    expect(readdirSync(join(folder, "data"))).toEqual([STORE_FILE]);
    expect(readFileSync(path, "utf8")).toBe(print(servers));
    if (process.platform !== "win32") expect(statSync(path).mode & 0o777).toBe(0o600);
    expect(origins(load(path))).toEqual([HOME.origin]);

    writeFileSync(path, "not what was written");
    expect(load(path)).toEqual(NONE);
  });
});

describe("the name of a server", () => {
  it("is read only if it is what the app makes", () => {
    expect(ServerId.read(ServerId.make().text)).not.toBeNull();
    for (const wrong of ["", "home", "../x", `${ID}/..`, ` ${ID}`, 7, null, undefined]) {
      expect(ServerId.read(wrong), String(wrong)).toBeNull();
    }
  });
});
