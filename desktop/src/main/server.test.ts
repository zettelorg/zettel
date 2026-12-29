import { describe, expect, it, vi } from "vitest";

import {
  isLoopback,
  PATIENCE_MS,
  ServerAddress,
  TypedAddress,
  infoOf,
  ServerVersion,
  type Answer,
  type Ask,
} from "./server.ts";

const INFO = JSON.stringify({ name: "zettel", version: "1.2.3", link_previews: true, embeds: [] });
const zettel: Answer = { kind: "answered", status: 200, body: INFO };

function typed(raw: string): TypedAddress {
  const address = TypedAddress.read(raw);
  if (typeof address === "string") throw new Error(`${raw} was refused: ${address}`);
  return address;
}

/** Answers by the address that is asked, and writes down what was asked. */
function asking(answers: Record<string, Answer | Error>): { ask: Ask; asked: string[] } {
  const asked: string[] = [];
  const ask: Ask = ({ url }) => {
    asked.push(url);
    const answer = answers[url] ?? new Error("net::ERR_CONNECTION_REFUSED");
    return answer instanceof Error ? Promise.reject(answer) : Promise.resolve(answer);
  };
  return { ask, asked };
}

describe("an address as it is typed", () => {
  it.each([
    ["notes.example.org", "https://notes.example.org"],
    ["  notes.example.org  ", "https://notes.example.org"],
    ["https://notes.example.org/w/family?x=1", "https://notes.example.org"],
    ["http://notes.example.org:8080/", "http://notes.example.org:8080"],
    ["localhost:8080", "https://localhost:8080"],
    ["HTTPS://Notes.Example.org", "https://notes.example.org"],
  ])("reads %s as %s", (raw, origin) => {
    expect(typed(raw).origin).toBe(origin);
  });

  it.each([
    ["", "empty"],
    ["   ", "empty"],
    ["ftp://example.org", "scheme"],
    ["file:///etc/passwd", "scheme"],
    ["javascript://example.org/%0Aalert(1)", "scheme"],
    ["https://ana:secret@example.org", "credentials"],
    ["https://ana@example.org", "credentials"],
    ["https://", "not_an_address"],
    ["a b", "not_an_address"],
  ])("refuses %j as %s", (raw, why) => {
    expect(TypedAddress.read(raw)).toBe(why);
  });

  it("knows the same host with https only for http on its usual port", () => {
    expect(typed("http://notes.example.org").withHttps?.origin).toBe("https://notes.example.org");
    expect(typed("http://notes.example.org:8080").withHttps).toBeNull();
    expect(typed("https://notes.example.org").withHttps).toBeNull();
  });
});

describe("the check of an address", () => {
  it("takes a server that answers /api/info as a Zettel", async () => {
    const { ask, asked } = asking({ "https://notes.example.org/api/info": zettel });
    const found = await ServerAddress.check(typed("notes.example.org/w/family"), ask);
    expect(found).toMatchObject({ version: { text: "1.2.3" } });
    expect(typeof found === "string" ? found : found.address.origin).toBe(
      "https://notes.example.org",
    );
    expect(asked).toEqual(["https://notes.example.org/api/info"]);
  });

  it.each<[string, Answer | Error, string]>([
    ["another status", { kind: "answered", status: 404, body: INFO }, "not_zettel"],
    ["an answer that is too long", { kind: "answered", status: 200, body: null }, "not_zettel"],
    [
      "other words",
      { kind: "answered", status: 200, body: `{"name":"other","version":"1"}` },
      "not_zettel",
    ],
    ["no JSON", { kind: "answered", status: 200, body: "<html>" }, "not_zettel"],
    ["a status that sends on", { kind: "answered", status: 301, body: "" }, "elsewhere"],
    ["being sent on", { kind: "sent_on" }, "elsewhere"],
    ["no answer", new Error("net::ERR_CONNECTION_REFUSED"), "unreachable"],
    ["no answer in time", new Error("no answer in time"), "unreachable"],
    ["a certificate of nobody", new Error("net::ERR_CERT_AUTHORITY_INVALID"), "certificate"],
    [
      "a certificate of another name",
      new Error("net::ERR_CERT_COMMON_NAME_INVALID"),
      "certificate",
    ],
    [
      "a handshake with a server of plain http",
      new Error("net::ERR_SSL_PROTOCOL_ERROR"),
      "no_https",
    ],
    ["a handshake that is not one", new Error("net::ERR_BAD_SSL_CLIENT_AUTH_CERT"), "no_https"],
  ])("refuses %s", async (_what, answer, why) => {
    const { ask } = asking({ "https://notes.example.org/api/info": answer });
    expect(await ServerAddress.check(typed("notes.example.org"), ask)).toBe(why);
  });

  it("asks once more with https when http on its usual port sends on, at the same host only", async () => {
    const { ask, asked } = asking({
      "http://notes.example.org/api/info": { kind: "sent_on" },
      "https://notes.example.org/api/info": zettel,
    });
    const found = await ServerAddress.check(typed("http://notes.example.org"), ask);
    expect(typeof found === "string" ? found : found.address.origin).toBe(
      "https://notes.example.org",
    );
    expect(asked).toEqual([
      "http://notes.example.org/api/info",
      "https://notes.example.org/api/info",
    ]);

    const other = asking({ "http://notes.example.org:8080/api/info": { kind: "sent_on" } });
    expect(await ServerAddress.check(typed("http://notes.example.org:8080"), other.ask)).toBe(
      "elsewhere",
    );
    expect(other.asked).toHaveLength(1);

    const nothing = asking({ "http://notes.example.org/api/info": { kind: "sent_on" } });
    expect(await ServerAddress.check(typed("http://notes.example.org"), nothing.ask)).toBe(
      "elsewhere",
    );
  });

  it("says that it is the certificate, when https at the same host has one that is not trusted", async () => {
    const { ask } = asking({
      "http://notes.example.org/api/info": { kind: "sent_on" },
      "https://notes.example.org/api/info": new Error("net::ERR_CERT_AUTHORITY_INVALID"),
    });
    expect(await ServerAddress.check(typed("http://notes.example.org"), ask)).toBe("certificate");
  });

  it("gives up after the time that an address has", async () => {
    const { signal } = new AbortController();
    const timeout = vi.spyOn(AbortSignal, "timeout").mockReturnValue(signal);
    try {
      let given: AbortSignal | undefined;
      const ask: Ask = (question) => {
        given = question.signal;
        return Promise.resolve(zettel);
      };
      await ServerAddress.check(typed("notes.example.org"), ask);
      expect(timeout).toHaveBeenCalledWith(PATIENCE_MS);
      expect(given).toBe(signal);
    } finally {
      timeout.mockRestore();
    }
  });
});

describe("the answer of /api/info", () => {
  it("is a Zettel's, with its version", () => {
    expect(infoOf(INFO)).toEqual({ version: { text: "1.2.3" } });
  });

  it.each([
    `{"name":"zettel","version":7}`,
    `{"name":"Zettel","version":"1.2.3"}`,
    `{"version":"1.2.3"}`,
    `"zettel"`,
    "null",
    "",
  ])("is no Zettel's: %j", (answer) => {
    expect(infoOf(answer)).toBeNull();
  });

  it.each([
    "",
    "1".repeat(65),
    "1.4. A mirror answers at http://127.0.0.1:34581",
    "1.4 ",
    "1.4.",
    "v1.4",
    "1..4",
    "1.4-",
    "1.4-rc..1",
    "1.4+build",
    "1.4\n2",
    "1.4/../x",
    "https://example.org",
    "١.٤",
  ])("is a Zettel's that does not say its version: %j", (version) => {
    expect(infoOf(JSON.stringify({ name: "zettel", version }))).toEqual({ version: null });
  });
});

describe("a version", () => {
  it.each(["0", "1.4", "1.2.3", "0.0.0-dev", "0.2.0-main.57", "1.0.0-rc.1", "10.20.30-a-b.c"])(
    "is %s",
    (text) => {
      expect(ServerVersion.read(text)?.text).toBe(text);
    },
  );

  it("is at most 64 signs", () => {
    expect(ServerVersion.read(`1.${"2".repeat(62)}`)?.text).toHaveLength(64);
    expect(ServerVersion.read(`1.${"2".repeat(63)}`)).toBeNull();
  });
});

describe("an address that was remembered", () => {
  it("is read back only as an origin of http or https", () => {
    expect(ServerAddress.remembered("https://notes.example.org")?.origin).toBe(
      "https://notes.example.org",
    );
    for (const wrong of [
      "https://notes.example.org/",
      "https://notes.example.org/w",
      "notes.example.org",
      "file:///etc/passwd",
      "https://ana:secret@notes.example.org",
      7,
      null,
    ]) {
      expect(ServerAddress.remembered(wrong), String(wrong)).toBeNull();
    }
  });

  it("says whether it is plain http to another machine", () => {
    const plain = (origin: string): boolean | undefined => ServerAddress.remembered(origin)?.plain;
    expect(plain("http://notes.example.org")).toBe(true);
    expect(plain("http://192.168.1.20:8080")).toBe(true);
    expect(plain("https://notes.example.org")).toBe(false);
    expect(plain("http://localhost:8080")).toBe(false);
    expect(plain("http://127.0.0.1:8080")).toBe(false);
    expect(plain("http://[::1]:8080")).toBe(false);
  });

  it("holds its own pages and no others", () => {
    const server = ServerAddress.remembered("https://notes.example.org");
    expect(server?.holds("https://notes.example.org/w/family")).toBe(true);
    for (const other of [
      "http://notes.example.org/",
      "https://notes.example.org:8443/",
      "https://notes.example.org.example.com/",
      "https://example.org/https://notes.example.org/",
      "https://notes.example.org@example.com/",
      "blob:https://notes.example.org/1",
      "about:blank",
      "",
    ]) {
      expect(server?.holds(other), other).toBe(false);
    }
  });
});

it("knows this machine by its names", () => {
  for (const name of ["localhost", "127.0.0.1", "127.1.2.3", "[::1]"])
    expect(isLoopback(name)).toBe(true);
  for (const name of ["localhost.example.org", "128.0.0.1", "example.org", ""]) {
    expect(isLoopback(name)).toBe(false);
  }
});
