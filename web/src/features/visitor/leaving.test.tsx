import { screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { PublicInline } from "@/api/types";
import { mockApi } from "@/test/api-mock";

import { leadsInside, leavingOf } from "./address";
import { open, S, secret, shared } from "./testing";

/** Addresses, and whether each leads into the app of the server at `origin`. The server's test reads the file too. */
const sharedCases = import.meta.glob<unknown>("./leads-inside.json", {
  eager: true,
  import: "default",
});

const field = (of: unknown, name: string): unknown =>
  Object.entries(of ?? {}).find(([key]) => key === name)?.[1];

function insideCases() {
  const file = sharedCases["./leads-inside.json"];
  const [origin, cases] = [field(file, "origin"), field(file, "cases")];
  if (typeof origin !== "string" || !Array.isArray(cases)) throw new Error("not the cases");
  const read = cases.map((one: unknown) => {
    const [address, inside] = [field(one, "address"), field(one, "inside")];
    if (typeof address !== "string" || typeof inside !== "boolean") throw new Error("not a case");
    return { address, inside };
  });
  return { origin, cases: read };
}

describe("where a link in a visitor's page leads", () => {
  it("leads into the app of this server by the server's own rule, case for case", () => {
    // The server's test reads the same file (`crates/server/src/public/text_tests.rs`).
    const { origin, cases } = insideCases();
    expect(cases.length).toBeGreaterThan(40);
    const ours = cases.map(({ address }) => ({ address, inside: leadsInside(address, origin) }));
    expect(ours).toEqual(cases);
  });

  it("is told as leaving for every other site, and not for another public link of this one", () => {
    const origin = "https://notes.example.org";
    expect(leavingOf("https://example.org/sign-in", origin)).toBe("marked");
    // The same name by another way to it is another site to the browser.
    expect(leavingOf("http://notes.example.org/sign-in", origin)).toBe("marked");
    expect(leavingOf("https://notes.example.org.example.net/", origin)).toBe("marked");
    expect(leavingOf(`${origin}/shared/${"cd".repeat(32)}`, origin)).toBe("plain");
    expect(leavingOf(`${origin}/sign-in`, origin)).toBe("refused");
    expect(leavingOf(`${origin}/w/family`, origin)).toBe("refused");
  });

  it("marks a link to another site as leaving, and draws one into the app of this site as its words", async () => {
    const linked = (text: string, href: string): PublicInline => ({
      type: "text",
      text,
      marks: [{ type: "link", href }],
    });
    const { origin } = window.location;
    mockApi({
      [`GET ${S}`]: () =>
        shared({
          shows: "page",
          blocks: [
            {
              indent: 0,
              content: {
                type: "paragraph",
                text: [
                  linked("Sign in again", "https://example.org/sign-in"),
                  // The server sends neither of these two. They are not drawn if they come.
                  linked("Your session", `${origin}/sign-in`),
                  linked("The workspace", `${origin}/w/family`),
                  linked("Another shared page", `${origin}/shared/${"cd".repeat(32)}`),
                  linked("Write to us", "mailto:ana@example.org"),
                ],
              },
            },
          ],
        }),
    });
    open(`/shared/${secret}`);
    const leaving = await screen.findByRole("link", { name: /^Sign in again/ });
    expect(leaving).toHaveTextContent("Sign in again (leaves this site for example.org)", {
      normalizeWhitespace: false,
    });
    expect(leaving).toHaveAttribute("href", "https://example.org/sign-in");
    expect(leaving).toHaveAttribute("rel", "noopener noreferrer nofollow");
    expect(leaving.querySelector("svg")).toHaveAttribute("aria-hidden", "true");
    // Their words are there, and lead nowhere.
    expect(leaving.parentElement).toHaveTextContent("Your sessionThe workspace");
    for (const name of [/Your session/, /The workspace/]) {
      expect(screen.queryByRole("link", { name })).not.toBeInTheDocument();
    }
    // Another public link of this server is a page like this one: no way into the app, and
    // nothing that leaves.
    const other = screen.getByRole("link", { name: "Another shared page" });
    expect(other).toHaveAttribute("rel", "noopener noreferrer nofollow");
    expect(other.querySelector("svg")).toBeNull();
    expect(screen.getByRole("link", { name: "Write to us" })).not.toHaveAttribute("target");
  });
});
