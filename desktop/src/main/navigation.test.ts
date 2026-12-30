import { describe, expect, it } from "vitest";

import {
  arrivedAt,
  asks,
  asksForWindow,
  beginsSignIn,
  begun,
  endsSession,
  moved,
  pressed,
  sentOn,
  showsServer,
  stopped,
  titleAt,
  told as toldBy,
  type Asker,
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
const JOURNEYS: readonly Journey[] = ["nowhere", "home", "armed", "leaving", "away"];
const HOME = "https://notes.example.org/w/family";
const PROVIDER = "https://login.example.com/authorize?x=1";

/** A step in few words, for a table. */
function said(step: Step): string {
  return step.kind === "outside" ? `outside ${step.link.href}` : step.kind;
}

/** What becomes of a navigation that the page begins, and where the window is then. */
const asked = (target: string, journey: Journey, by: Asker = "page"): string => {
  const { step, then } = asks(target, SERVER, journey, by);
  return `${said(step)}, then ${then}`;
};

describe("a navigation that the page of the window begins", () => {
  it.each<[Journey, string]>([
    ["nowhere", "stay, then nowhere"],
    ["home", "stay, then home"],
    // The word of the server is used up by it, and so is a navigation that was leaving.
    ["armed", "stay, then home"],
    ["leaving", "stay, then home"],
    ["away", "stay, then away"],
  ])("stays on the server (%s): %s", (journey, verdict) => {
    expect(asked(HOME, journey)).toBe(verdict);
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
    expect(asked(target, "home")).toBe(`${step}, then home`);
    // A navigation that was leaving is over as soon as the page begins another: this one is like any.
    expect(asked(target, "leaving")).toBe(`${step}, then home`);
  });

  it.each([
    "https://example.com/garden",
    PROVIDER,
    "http://notes.example.org/",
    "mailto:ana@example.org",
    "file:///etc/passwd",
  ])("to %s before the window has shown anything leaves it with nothing to show", (target) => {
    // Nothing is opened in the system's browser: nobody pressed a link.
    expect(asked(target, "nowhere")).toBe("lost, then nowhere");
  });

  it("leaves for a provider once, with the word of the server, which it takes along", () => {
    expect(asked(PROVIDER, "armed")).toBe("stay, then leaving");
    expect(asked("http://localhost:9000/authorize", "armed")).toBe("stay, then leaving");
    // Never over plain `http` to another machine, and never to something that is no page. The word is
    // used up all the same.
    expect(asked("http://login.example.com/authorize", "armed")).toBe(
      "outside http://login.example.com/authorize, then home",
    );
    expect(asked("file:///etc/passwd", "armed")).toBe("nothing, then home");
    expect(asked("about:blank", "armed")).toBe("nothing, then home");
    expect(asked("mailto:ana@example.org", "armed")).toBe(
      "outside mailto:ana@example.org, then home",
    );
  });

  it("never leaves for a frame, which has no word of the server and takes none away", () => {
    expect(asked(PROVIDER, "armed", "frame")).toBe(`outside ${PROVIDER}, then armed`);
    expect(asked(HOME, "armed", "frame")).toBe("stay, then armed");
    expect(asked("about:blank", "armed", "frame")).toBe("nothing, then armed");
    // The page's own navigation is still the one that the server answered.
    expect(asked(PROVIDER, "armed", "page")).toBe("stay, then leaving");
    // Elsewhere a frame is answered as the page is.
    for (const journey of ["nowhere", "home", "leaving", "away"] as const) {
      expect(asked(PROVIDER, journey, "frame")).toBe(asked(PROVIDER, journey, "page"));
      expect(asked(HOME, journey, "frame")).toBe(asked(HOME, journey, "page"));
    }
  });

  it("goes on at a provider while it is there", () => {
    expect(asked(PROVIDER, "away")).toBe("stay, then away");
    expect(asked("http://login.example.com/authorize", "away")).toBe(
      "outside http://login.example.com/authorize, then away",
    );
    expect(asked("javascript:alert(1)", "away")).toBe("nothing, then away");
  });
});

describe("a navigation that a server sends on", () => {
  it.each(JOURNEYS)("stays on the server, whatever came before (%s)", (journey) => {
    expect(said(sentOn(HOME, SERVER, journey))).toBe("stay");
  });

  it.each<[Journey, string]>([
    ["nowhere", "lost"],
    ["home", `outside ${PROVIDER}`],
    // The word of the server is for a navigation that the page begins. Being sent on is none.
    ["armed", `outside ${PROVIDER}`],
    ["leaving", "stay"],
    ["away", "stay"],
  ])("to a provider (%s) is: %s", (journey, step) => {
    expect(said(sentOn(PROVIDER, SERVER, journey))).toBe(step);
  });

  it.each<Journey>(["leaving", "away"])("never goes to what no provider is (%s)", (journey) => {
    expect(said(sentOn("http://login.example.com/authorize", SERVER, journey))).toBe(
      "outside http://login.example.com/authorize",
    );
    expect(said(sentOn("file:///etc/passwd", SERVER, journey))).toBe("nothing");
    expect(said(sentOn("about:blank", SERVER, journey))).toBe("nothing");
  });
});

describe("a page that asks for a new window", () => {
  it.each([
    ["https://example.com/garden", "outside https://example.com/garden"],
    ["mailto:ana@example.org", "outside mailto:ana@example.org"],
    ["file:///etc/passwd", "nothing"],
    ["javascript:alert(1)", "nothing"],
    ["blob:https://notes.example.org/1", "nothing"],
    ["about:blank", "nothing"],
    ["", "nothing"],
    // A page of the server is loaded for nobody: the shell cannot tell which frame asked.
    ["https://notes.example.org/w/family/p/1?x=1#top", "nothing"],
    ["https://notes.example.org/", "nothing"],
  ])("gets none for %j: %s", (target, step) => {
    expect(said(asksForWindow(target, SERVER))).toBe(step);
  });
});

describe("the word of the server", () => {
  it.each<[Journey, Journey]>([
    ["nowhere", "nowhere"],
    ["home", "armed"],
    ["armed", "armed"],
    ["leaving", "armed"],
    ["away", "away"],
  ])("is heard where its page is (%s): %s", (journey, then) => {
    expect(toldBy(journey)).toBe(then);
  });

  it.each<[string, (journey: Journey) => Journey, readonly Journey[]]>([
    [
      "when a navigation begins, it stays, and one that was leaving is over",
      begun,
      ["nowhere", "home", "armed", "home", "away"],
    ],
    [
      "when the page moves within itself, it is gone",
      moved,
      ["nowhere", "home", "home", "home", "away"],
    ],
    [
      "when the window stops loading, it stays, and one that was leaving is over",
      stopped,
      ["nowhere", "home", "armed", "home", "away"],
    ],
    [
      "when the person presses something, it is gone, and one that is leaving goes on",
      pressed,
      ["nowhere", "home", "home", "leaving", "away"],
    ],
  ])("%s", (_what, change, then) => {
    expect(JOURNEYS.map(change)).toEqual(then);
  });
});

describe("a window that shows its server", () => {
  it("is one that is on the server, with or without a word of it, and not one that is elsewhere", () => {
    expect(JOURNEYS.map(showsServer)).toEqual([false, true, true, true, false]);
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

describe("an address of the server that is for the app", () => {
  const start = "https://notes.example.org/app-sign-in?provider=oidc&purpose=sign_in&next=%2Fw%2Fa";
  const stop = "https://notes.example.org/app-sign-in/stop";

  it.each<Journey>(["home", "armed", "leaving"])(
    "is never shown when the page goes there from the server, and says what it wants (%s)",
    (journey) => {
      expect(asked(start, journey)).toBe("sign_in, then home");
      // This one is said by asking for a window (below), and is no place to go to.
      expect(asked(stop, journey)).toBe("nothing, then home");
      // It says something, and nothing that the app understands.
      expect(asked("https://notes.example.org/app-sign-in?purpose=x", journey)).toBe(
        "nothing, then home",
      );
    },
  );

  it.each(JOURNEYS)("is nothing when a frame sends the window there (%s)", (journey) => {
    const then = journey === "leaving" ? "home" : journey;
    const step = showsServer(journey) ? "nothing" : "stay";
    expect(asked(start, journey, "frame")).toBe(`${step}, then ${then}`);
    expect(asked(stop, journey, "frame")).toBe(`${step}, then ${then}`);
  });

  it("ends a sign-in when a new window is asked for there, and begins none", () => {
    expect(said(asksForWindow(stop, SERVER))).toBe("no_sign_in");
    expect(said(asksForWindow(start, SERVER))).toBe("nothing");
    const elsewhere = "https://example.com/app-sign-in/stop";
    expect(said(asksForWindow(elsewhere, SERVER))).toBe(`outside ${elsewhere}`);
  });

  it.each([
    "https://example.com/app-sign-in?provider=oidc&purpose=sign_in",
    "http://notes.example.org/app-sign-in?provider=oidc&purpose=sign_in",
  ])("is not one of another server: %s", (target) => {
    expect(asked(target, "home")).toBe(`outside ${target}, then home`);
  });

  it.each([
    "https://notes.example.org/app-sign-in/question",
    "https://notes.example.org/app-sign-in/stop/x",
    "https://notes.example.org/w/app-sign-in",
    "https://notes.example.org/?/app-sign-in",
  ])("is not one beside it: %s", (target) => {
    expect(asked(target, "home")).toBe("stay, then home");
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

describe("where the window has arrived", () => {
  it.each(JOURNEYS)("is home at a page of the server, whatever came before (%s)", (journey) => {
    expect(arrivedAt(HOME, SERVER, journey)).toBe("home");
  });

  it.each<Journey>(["leaving", "away"])(
    "is away at a provider that it was let out to (%s)",
    (journey) => {
      expect(arrivedAt("https://login.example.com/authorize", SERVER, journey)).toBe("away");
      expect(arrivedAt("http://localhost:9000/authorize", SERVER, journey)).toBe("away");
    },
  );

  it.each<Journey>(["home", "armed", "leaving", "away"])(
    "is astray at any other address, which nothing asked about (%s)",
    (journey) => {
      // The browser begins this one without a question.
      expect(arrivedAt("about:blank", SERVER, journey)).toBe("astray");
      expect(arrivedAt("blob:https://notes.example.org/1", SERVER, journey)).toBe("astray");
      expect(arrivedAt("http://login.example.com/authorize", SERVER, journey)).toBe("astray");
      expect(arrivedAt("", SERVER, journey)).toBe("astray");
    },
  );

  it.each<Journey>(["home", "armed"])(
    "is astray at a provider that nothing let it out to (%s)",
    (journey) => {
      expect(arrivedAt("https://login.example.com/authorize", SERVER, journey)).toBe("astray");
    },
  );

  it("has nothing to show if that is its first page", () => {
    expect(arrivedAt("about:blank", SERVER, "nowhere")).toBe("lost");
    expect(arrivedAt("https://login.example.com/authorize", SERVER, "nowhere")).toBe("lost");
  });
});

describe("the title of a window", () => {
  it.each<Journey>(["nowhere", "home", "armed", "leaving"])(
    "is the page's own on the server (%s)",
    (journey) => {
      expect(titleAt(journey, "https://login.example.com/authorize")).toBeNull();
    },
  );

  it.each([
    ["https://login.example.com/authorize?x=1", "Not your Zettel server · login.example.com"],
    ["https://login.example.com:8443/", "Not your Zettel server · login.example.com:8443"],
    ["http://localhost:9000/authorize", "Not your Zettel server · localhost:9000"],
    // A name in other letters is shown as the address really has it.
    ["https://nоtes.example.org/", "Not your Zettel server · xn--ntes-55d.example.org"],
    ["https://ana:secret@login.example.com/", "Not your Zettel server · login.example.com"],
    ["about:blank", "Not your Zettel server · another place"],
    ["", "Not your Zettel server · another place"],
  ])("says whose page it is while the window is away: %s", (address, title) => {
    expect(titleAt("away", address)).toBe(title);
  });

  it("begins with the warning, so that no host is long enough to take it out of sight", () => {
    const long = `accounts.example.com.${"a".repeat(180)}.example.net`;
    const title = titleAt("away", `https://${long}/sign-in`) ?? "";
    expect(title.startsWith("Not your Zettel server")).toBe(true);
    expect(title.endsWith(long)).toBe(true);
  });
});
