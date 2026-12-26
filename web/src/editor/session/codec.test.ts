import { describe, expect, it } from "vitest";

import {
  decodeServerFrame,
  encodeAwareness,
  encodeJoin,
  encodeRescue,
  encodeUpdate,
  type ServerFrame,
} from "./codec";
import { fromHex, toHex } from "./testing/hex";
import {
  decodeClientFrame,
  encodeServerFrame,
  readPresence,
  writePresence,
} from "./testing/server-codec";

/** `frames.json` as the server's own tests read it: every frame in bytes and in words. */
interface Case {
  name: string;
  hex: string;
  frame: Record<string, unknown>;
}

const files = import.meta.glob<{
  from_client: Case[];
  from_server: Case[];
  from_server_broken: { name: string; hex: string }[];
}>("../contract/generated/frames.json", { eager: true, import: "default" });
const [frames] = Object.values(files);
if (frames === undefined) throw new Error("frames.json is missing");

const text = (value: unknown): string => (typeof value === "string" ? value : "");
const number = (value: unknown): number => (typeof value === "number" ? value : Number.NaN);
const fields = (value: unknown) =>
  new Map<string, unknown>(
    typeof value === "object" && value !== null ? Object.entries(value) : [],
  );

/** What a client frame is in words, as bytes of this codec. */
function encoded({ frame }: Case): Uint8Array | null {
  const join = fields(frame["join"]);
  if (join.size > 0) {
    const point = join.get("point");
    return encodeJoin({
      schemaVersion: number(join.get("schema_version")),
      clientId: number(join.get("client")),
      point: typeof point === "string" ? fromHex(point) : null,
      stateVector: fromHex(text(join.get("state_vector"))),
    });
  }
  if (typeof frame["update"] === "string") return encodeUpdate(fromHex(frame["update"]));
  const rescue: unknown = frame["rescue"];
  if (Array.isArray(rescue)) {
    const pairs: unknown[] = rescue;
    return encodeRescue(
      pairs.map((range): [number, number] => {
        const pair: unknown[] = Array.isArray(range) ? range : [];
        return [number(pair[0]), number(pair[1])];
      }),
    );
  }
  return null;
}

/** A decoded server frame in the words of `frames.json`. */
function inWords(frame: ServerFrame): unknown {
  switch (frame.type) {
    case "log":
      return {
        log: {
          through: toHex(frame.point),
          received: frame.received,
          entries: frame.updates.map(toHex),
        },
      };
    case "document":
      return {
        document: {
          history: { none: 0, restored: 1, unknown: 2 }[frame.history],
          through: toHex(frame.point),
          state_vector: toHex(frame.stateVector),
          update: toHex(frame.update),
        },
      };
    case "message":
      return { message: frame.message };
    case "awareness":
      return { awareness: toHex(frame.update) };
    case "unreadable":
      return { unreadable: frame.of };
  }
}

describe("frames to the server", () => {
  const cases = frames.from_client.filter((one) => !("awareness" in one.frame));
  it.each(cases)("$name", (one) => {
    const bytes = encoded(one);
    expect(bytes === null ? null : toHex(bytes)).toBe(one.hex);
  });

  const presence = frames.from_client.filter((one) => "awareness" in one.frame);
  it.each(presence)("$name: presence is wrapped as it is", ({ hex }) => {
    // The first byte is the type, the second the length, which is under 128 in these.
    const update = fromHex(hex).subarray(2);
    expect(toHex(encodeAwareness(update))).toBe(hex);
  });

  it("there are frames of every kind among them", () => {
    const kinds = new Set(frames.from_client.flatMap(({ frame }) => Object.keys(frame)));
    expect([...kinds].sort()).toEqual(["awareness", "join", "rescue", "update"]);
  });

  it("refuses a number that the frame cannot hold", () => {
    expect(() => encodeRescue([[-1, 1]])).toThrow();
    expect(() => encodeRescue([[0.5, 1]])).toThrow();
    expect(() => encodeRescue([[Number.MAX_SAFE_INTEGER + 1, 1]])).toThrow();
  });
});

describe("frames from the server", () => {
  const plain = frames.from_server.filter((one) => !("awareness" in one.frame));
  it.each(plain)("$name", ({ hex, frame }) => {
    expect(inWords(decodeServerFrame(fromHex(hex)))).toEqual(frame);
  });

  const presence = frames.from_server.filter((one) => "awareness" in one.frame);
  it.each(presence)("$name: presence is handed on as it came", ({ hex }) => {
    const frame = decodeServerFrame(fromHex(hex));
    expect(inWords(frame)).toEqual({ awareness: hex.slice(4) });
  });

  it("there are frames of every kind among them", () => {
    const kinds = new Set(frames.from_server.flatMap(({ frame }) => Object.keys(frame)));
    expect([...kinds].sort()).toEqual(["awareness", "document", "log", "message"]);
    expect(presence.length).toBeGreaterThan(0);
  });

  it.each(frames.from_server_broken)("cannot be read: $name", ({ hex }) => {
    expect(decodeServerFrame(fromHex(hex)).type).toBe("unreadable");
  });

  it("tells a message it does not know from a frame that is broken", () => {
    const unknown = fromHex("657b2274797065223a2278227d");
    expect(decodeServerFrame(unknown)).toEqual({ type: "unreadable", of: "message" });
    expect(decodeServerFrame(fromHex("70"))).toEqual({ type: "unreadable", of: "frame" });
    expect(decodeServerFrame(new Uint8Array())).toEqual({ type: "unreadable", of: "frame" });
  });

  it("does not read a number past what JavaScript counts exactly", () => {
    // A Log whose `received` has ten bytes.
    const point = "18000000010000002a0190b2f07c3a7e4b9a510242ac120002";
    const frame = decodeServerFrame(fromHex(`64${point}ffffffffffffffffff01`));
    expect(frame.type).toBe("unreadable");
  });

  it("keeps the bytes of an entry apart from the frame they came in", () => {
    const bytes = fromHex("6418000000010000002a0190b2f07c3a7e4b9a510242ac120002000401020304020506");
    const frame = decodeServerFrame(bytes);
    bytes.fill(0);
    expect(frame.type === "log" && frame.updates.map(toHex)).toEqual(["01020304", "0506"]);
  });
});

describe("the server of the tests", () => {
  it.each(frames.from_client)("reads what this codec writes: $name", (one) => {
    const read = decodeClientFrame(fromHex(one.hex));
    const again =
      read.type === "join"
        ? encodeJoin(read)
        : read.type === "update"
          ? encodeUpdate(read.update)
          : read.type === "rescue"
            ? encodeRescue(read.clocks)
            : encodeAwareness(read.update);
    expect(toHex(again)).toBe(one.hex);
  });

  it.each(frames.from_server)("writes what the real one writes: $name", ({ hex }) => {
    const read = decodeServerFrame(fromHex(hex));
    if (read.type === "unreadable") throw new Error("it cannot be read");
    expect(toHex(encodeServerFrame(read))).toBe(hex);
  });

  it("reads presence as y-protocols writes it, and writes it the same", () => {
    const cursor = frames.from_client.find(({ name }) => name === "a cursor");
    const update = fromHex(cursor?.hex ?? "").subarray(2);
    expect(readPresence(update)).toEqual([{ client: 20708, clock: 3, state: '{"cursor":null}' }]);
    expect(toHex(writePresence(readPresence(update)))).toBe(toHex(update));
  });
});
