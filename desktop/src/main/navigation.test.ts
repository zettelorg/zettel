import { describe, expect, it } from "vitest";

import {
  arrivedAt,
  beginsSignIn,
  endsSession,
  decide,
  decideNewWindow,
  type Journey,
  type Step,
} from "./navigation.ts";
import { ServerAddress } from "./server.ts";

function server(origin: string): ServerAddress {
  const read = ServerAddress.remembered(origin);
  if (read === null) throw new Error(`${origin} is no origin`);
  return read;
}

const SERVER = server("https://notes.example.org");
const JOURNEYS: readonly Journey[] = ["nowhere", "home", "armed", "away"];

/** A step in few words, for a table. */
function told(step: Step): string {
  switch (step.kind) {
    case "stay":
    case "nothing":
    case "lost":
      return step.kind;
    case "outside":
      return `outside ${step.link.href}`;
    case "inside":
      return `inside ${step.at.path}`;
  }
}

describe("a navigation of the window", () => {
  it.each(JOURNEYS)("stays on the server, whatever came before (%s)", (journey) => {
    expect(told(decide("https://notes.example.org/w/family", SERVER, journey))).toBe("stay");
  });

  it.each([
    ["https://example.com/garden", "outside https://example.com/garden"],
    ["http://notes.example.org/", "outside http://notes.example.org/"],
    ["https://notes.example.org:8443/", "outside https://notes.example.org:8443/"],
    ["https://notes.example.org.example.com/", "outside https://notes.example.org.example.com/"],
    ["mailto:ana@example.org", "outside mailto:ana@example.org"],
    ["file:///etc/passwd", "nothing"],
    ["javascript:alert(1)", "nothing"],
    ["data:text/html,<p>x</p>", "nothing"],
    ["blob:https://notes.example.org/1", "nothing"],
    ["smb://example.org/share", "nothing"],
    ["zettel-app://picker/index.html", "nothing"],
    ["about:blank", "nothing"],
    ["not an address", "nothing"],
  ])("to %s from the server is: %s", (target, step) => {
    expect(told(decide(target, SERVER, "home"))).toBe(step);
  });

  it.each([
    "https://example.com/garden",
    "https://login.example.com/authorize?x=1",
    "http://notes.example.org/",
    "mailto:ana@example.org",
    "file:///etc/passwd",
  ])("to %s before the window has shown anything leaves it with nothing to show", (target) => {
    // Nothing is opened in the system's browser: nobody pressed a link.
    expect(told(decide(target, SERVER, "nowhere"))).toBe("lost");
  });

  it("goes to the server's own first page, and where that page sends it on the server", () => {
    expect(told(decide("https://notes.example.org/login", SERVER, "nowhere"))).toBe("stay");
  });

  it.each<Journey>(["armed", "away"])("may go on at a provider of a sign-in (%s)", (journey) => {
    expect(told(decide("https://login.example.com/authorize?x=1", SERVER, journey))).toBe("stay");
    expect(told(decide("http://localhost:9000/authorize", SERVER, journey))).toBe("stay");
    // Never over plain `http` to another machine, and never to something that is no page.
    expect(told(decide("http://login.example.com/authorize", SERVER, journey))).toBe(
      "outside http://login.example.com/authorize",
    );
    expect(told(decide("file:///etc/passwd", SERVER, journey))).toBe("nothing");
    expect(told(decide("javascript:alert(1)", SERVER, journey))).toBe("nothing");
    expect(told(decide("mailto:ana@example.org", SERVER, journey))).toBe(
      "outside mailto:ana@example.org",
    );
  });
});

describe("a page that asks for a new window", () => {
  it("shows a page of the server in the main window", () => {
    const step = decideNewWindow("https://notes.example.org/w/family/p/1?x=1#top", SERVER, "home");
    expect(told(step)).toBe("inside /w/family/p/1?x=1#top");
    expect(told(decideNewWindow("https://notes.example.org/", SERVER, "armed"))).toBe("inside /");
  });

  it.each([
    ["https://example.com/garden", "outside https://example.com/garden"],
    ["mailto:ana@example.org", "outside mailto:ana@example.org"],
    ["file:///etc/passwd", "nothing"],
    ["javascript:alert(1)", "nothing"],
    ["blob:https://notes.example.org/1", "nothing"],
    ["about:blank", "nothing"],
    ["", "nothing"],
  ])("gets no window for %j: %s", (target, step) => {
    for (const journey of JOURNEYS)
      expect(told(decideNewWindow(target, SERVER, journey))).toBe(step);
  });

  it("is no way for a provider's page to show something in the window of the server", () => {
    const step = decideNewWindow("https://notes.example.org/w/family", SERVER, "away");
    expect(told(step)).toBe("outside https://notes.example.org/w/family");
  });
});

describe("the beginning of a sign-in at a provider", () => {
  const start = {
    method: "POST",
    statusCode: 200,
    url: "https://notes.example.org/api/auth/sso/main/start",
  };

  it("is the server's own answer to the one route", () => {
    expect(beginsSignIn(start, SERVER)).toBe(true);
  });

  it.each([
    ["another method", { ...start, method: "GET" }],
    ["a refusal", { ...start, statusCode: 404 }],
    ["being sent on", { ...start, statusCode: 302 }],
    ["another server", { ...start, url: "https://example.com/api/auth/sso/main/start" }],
    ["another route", { ...start, url: "https://notes.example.org/api/auth/sso/main/callback" }],
    ["a longer path", { ...start, url: "https://notes.example.org/api/auth/sso/main/start/x" }],
    [
      "a path with two names",
      { ...start, url: "https://notes.example.org/api/auth/sso/a/b/start" },
    ],
    [
      "the path in a query",
      { ...start, url: "https://notes.example.org/x?/api/auth/sso/main/start" },
    ],
    ["no address", { ...start, url: "" }],
  ])("is not %s", (_what, request) => {
    expect(beginsSignIn(request, SERVER)).toBe(false);
  });
});

describe("the end of a session", () => {
  const out = { method: "POST", statusCode: 204, url: "https://notes.example.org/api/auth/logout" };

  it("is the server's own answer to the one route", () => {
    expect(endsSession(out, SERVER)).toBe(true);
    expect(endsSession({ ...out, url: `${out.url}?from=menu` }, SERVER)).toBe(true);
  });

  it.each([
    ["another method", { ...out, method: "GET" }],
    ["a refusal", { ...out, statusCode: 403 }],
    ["a failure", { ...out, statusCode: 503 }],
    ["another server", { ...out, url: "https://example.com/api/auth/logout" }],
    ["a longer path", { ...out, url: "https://notes.example.org/api/auth/logout/x" }],
    ["the route of a provider", { ...out, url: "https://notes.example.org/api/auth/sso/a/logout" }],
    ["the path in a query", { ...out, url: "https://notes.example.org/x?/api/auth/logout" }],
    ["no address", { ...out, url: "" }],
  ])("is not %s", (_what, request) => {
    expect(endsSession(request, SERVER)).toBe(false);
  });
});

it("knows where the window is from the page that it has loaded", () => {
  expect(arrivedAt("https://notes.example.org/w/family", SERVER)).toBe("home");
  expect(arrivedAt("https://login.example.com/authorize", SERVER)).toBe("away");
  expect(arrivedAt("about:blank", SERVER)).toBe("away");
});
