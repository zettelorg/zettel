import { describe, expect, expectTypeOf, it } from "vitest";

import { pageServerMessage, parseId, parseText, restored, timestamp } from "./boundary";
import source from "./boundary.ts?raw";
import { limits } from "./limits";
import type { PageServerMessage, WorkspaceId, WorkspaceSummary } from "./types";

/** The generated types that are text with a name ending in "Id". `PagesById` is no id but a list. */
const ids = Object.entries(
  import.meta.glob<string>("./generated/*Id.ts", { query: "?raw", import: "default", eager: true }),
).flatMap(([path, text]) => {
  const name = path.replace(/^\.\/generated\//, "").replace(/\.ts$/, "");
  return text.includes(`export type ${name} = { "__brand": "${name}" } & string;`) ? [name] : [];
});

describe("WireIds", () => {
  it("lists every generated id under its own name", () => {
    expect(ids.length).toBeGreaterThan(0);
    const missing = ids.filter((id) => !source.includes(`\n  ${id}: ${id};\n`));
    const advice = "add a UUID to WireIds, and other text to WireTexts, in web/src/api/boundary.ts";
    expect(missing, advice).toEqual([]);
  });
});

describe("parseId", () => {
  const id = "0190b2f0-7c3a-7e4b-9a51-0242ac120002";

  it("accepts a UUID and normalizes its case", () => {
    expect(parseId("WorkspaceId", id)).toBe(id);
    expect(parseId("WorkspaceId", id.toUpperCase())).toBe(id);
  });

  // The server reads some of these all the same: see `crates/api/src/id_text.rs`.
  it.each([
    undefined,
    "",
    "42",
    `${id}0`,
    ` ${id}`,
    "../../admin",
    id.replaceAll("-", ""),
    `{${id}}`,
    `urn:uuid:${id}`,
  ])("refuses %j", (raw) => {
    expect(parseId("WorkspaceId", raw)).toBeNull();
  });

  it("returns the brand it was asked for, the one responses carry", () => {
    expectTypeOf(parseId("WorkspaceId", id)).toEqualTypeOf<WorkspaceId | null>();
    expectTypeOf<WorkspaceSummary["id"]>().toEqualTypeOf<WorkspaceId>();
  });
});

// The same rules as `is_hex_secret` and `WorkspaceSlug` in `crates/api`.
describe("parseText", () => {
  const token = "ab".repeat(32);

  it("accepts a token of a link", () => {
    expect(parseText("InviteToken", token)).toBe(token);
  });

  it.each([undefined, "", token.toUpperCase(), token.slice(1), `${token}0`, `#${token}`])(
    "refuses the token %j",
    (raw) => {
      expect(parseText("ResetToken", raw)).toBeNull();
    },
  );

  it.each(["a", "smith-family", "a--9", "a".repeat(48)])("accepts the address %j", (raw) => {
    expect(parseText("WorkspaceSlug", raw)).toBe(raw);
  });

  it.each(["", "-a", "a-", "-", "A", "a_b", "a b", "é", "a".repeat(49)])(
    "refuses the address %j",
    (raw) => {
      expect(parseText("WorkspaceSlug", raw)).toBeNull();
    },
  );
});

describe("a place in the trash", () => {
  const page = "01900000-0000-7000-8000-00000000000a";

  it("is read as the server writes it: microseconds and a page", () => {
    expect(parseText("TrashCursor", `1766674800500001_${page}`)).toBe(`1766674800500001_${page}`);
  });

  it.each([`_${page}`, `+1_${page}`, "1766674800500001", `1766674800500001_${page.slice(1)}`])(
    "is not %s",
    (raw) => {
      expect(parseText("TrashCursor", raw)).toBeNull();
    },
  );
});

describe("a version of a page", () => {
  it("is read as the server writes it: 24 bytes in hex", () => {
    expect(parseText("PageVersion", "0a".repeat(24))).toBe("0a".repeat(24));
  });

  it.each(["", "0a".repeat(23), "0a".repeat(25), "0A".repeat(24), "zz".repeat(24)])(
    "is not %j",
    (raw) => {
      expect(parseText("PageVersion", raw)).toBeNull();
    },
  );
});

// The same rule as `Position` in `crates/api`.
describe("a position", () => {
  it.each(["a0", "Zz", "0".repeat(200)])("is read from %j", (raw) => {
    expect(parseText("Position", raw)).toBe(raw);
  });

  it.each([undefined, "", "a", "a ", "a-", "aé", "0".repeat(201)])("is not read from %j", (raw) => {
    expect(parseText("Position", raw)).toBeNull();
  });
});

// The rule of `BlockId` in `crates/api`, from the characters and the length that the server gives with its
// limits.
describe("an id in a document", () => {
  const brands = ["BlockId"] as const;

  it("is made of the characters of the server, and of no other", () => {
    for (let code = 0; code < 0x300; code++) {
      const character = String.fromCharCode(code);
      const isOne = limits.id_alphabet.includes(character);
      for (const brand of brands) {
        expect(parseText(brand, character) !== null, `${brand} of character ${code}`).toBe(isOne);
        expect(parseText(brand, `a${character}a`) !== null, `${brand} with ${code}`).toBe(isOne);
      }
    }
  });

  it("is as long as the server lets it be", () => {
    for (const brand of brands) {
      expect(parseText(brand, "")).toBeNull();
      expect(parseText(brand, "x".repeat(limits.id_chars))).not.toBeNull();
      expect(parseText(brand, "x".repeat(limits.id_chars + 1))).toBeNull();
      expect(parseText(brand, `${"x".repeat(limits.id_chars)}\n`)).toBeNull();
    }
  });
});

describe("timestamp", () => {
  it("writes a moment as the server does, so that the two compare as text", () => {
    const at = timestamp(new Date("2026-12-25T15:00:00.500Z"));
    expect(at).toBe("2026-12-25T15:00:00.500000Z");
    expect(at < timestamp(new Date("2026-12-25T15:00:00.501Z"))).toBe(true);
    expect(at > timestamp(new Date("2026-12-25T14:59:59.999Z"))).toBe(true);
  });
});

describe("restored", () => {
  const saved = { timestamp: 1, buster: "v1", clientState: { mutations: [], queries: [] } };

  it("accepts what the query cache saved", () => {
    expect(restored(saved)).toBe(saved);
  });

  it.each([
    undefined,
    null,
    "text",
    {},
    { ...saved, timestamp: "1" },
    { ...saved, buster: undefined },
    { ...saved, clientState: null },
    { ...saved, clientState: { mutations: [] } },
  ])("drops anything else: %j", (other) => {
    expect(restored(other)).toBeNull();
  });
});

describe("pageServerMessage", () => {
  const known = [
    { type: "ready", level: "edit" },
    { type: "level", level: "view" },
    { type: "refused", first: 3, reason: "not_allowed" },
    { type: "storage", state: "degraded" },
  ] as const satisfies PageServerMessage[];

  it.each(known)("reads $type", (message) => {
    expect(pageServerMessage(JSON.stringify(message))).toEqual(message);
  });

  it.each([
    "",
    "{",
    "null",
    "[]",
    '"ready"',
    "{}",
    '{"type":"toString"}',
    '{"type":"greeting"}',
    '{"type":"ready"}',
    '{"type":"ready","level":"owner"}',
    '{"type":"refused","first":"3","reason":"invalid"}',
    '{"type":"refused","first":3,"reason":"tired"}',
    '{"type":"storage","state":"full"}',
  ])("does not know %s", (text) => {
    expect(pageServerMessage(text)).toBeNull();
  });
});
