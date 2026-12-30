import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { PublicBlock } from "@/api/types";
import { mockApi } from "@/test/api-mock";
import {
  drawnIn,
  FLOW,
  NOT_AN_IMAGE,
  partsOf,
  picture,
  pictures,
  stillLoading,
  watchAdded,
} from "@/test/diagrams";
import { MERMAID } from "@/ui/shown/diagram/language";
import { setThemePreference } from "@/ui/theme";

import { open, S, secret, shared } from "./testing";

const diagram = (text: string): PublicBlock => ({
  indent: 0,
  content: { type: "code", language: MERMAID, long_lines: "scroll", text },
});

/** Somebody without an account opens a page with these blocks. The server is asked for the page alone. */
function visit(...blocks: PublicBlock[]) {
  const api = mockApi({ [`GET ${S}`]: () => shared({ shows: "page", blocks }) });
  return { api, ...open(`/shared/${secret}`) };
}

const article = (container: HTMLElement): HTMLElement => {
  const found = container.querySelector("article");
  if (!found) throw new Error("There is no text");
  return found;
};

describe("a diagram on the page of a public link", () => {
  it("is drawn as in the editor, and its source is never shown on the way", async () => {
    const sources = watchAdded("pre");
    const { api, container } = visit(diagram(FLOW));
    // A place for it while it is on its way.
    expect(await screen.findByRole("status", { name: "Loading the diagram" })).toBeVisible();
    expect(await picture()).toContain(">Start<");
    expect(stillLoading()).not.toBeInTheDocument();
    expect(sources()).toEqual([]);
    // An image and nothing else: no part of the picture is a part of the page.
    const images = [...article(container).querySelectorAll("img")];
    expect(images.map((image) => image.src.slice(0, 19))).toEqual(["data:image/svg+xml;"]);
    expect(article(container).querySelector("svg, a, iframe")).toBeNull();
    // Nothing to edit, and nothing asked of the server but the page.
    expect(screen.queryByRole("button", { name: "Diagram actions" })).not.toBeInTheDocument();
    expect(api.calls(`GET ${S}`)).toHaveLength(1);
  });

  it("has a name for a screen reader, its own or its kind, and a press shows it large", async () => {
    visit(diagram(`${FLOW}\naccTitle: The way`), diagram(FLOW));
    await waitFor(() => expect(pictures()).toHaveLength(2));
    expect(pictures()[1]).toHaveAccessibleName("Diagram (flowchart). Show it large.");
    await userEvent.click(screen.getByRole("button", { name: "The way. Show it large." }));
    const dialog = await screen.findByRole("dialog", { name: "The way" });
    expect(within(dialog).getByRole("img", { name: "The way" })).toBeInTheDocument();
    expect(dialog.querySelector(NOT_AN_IMAGE)).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "The way. Show it larger." }));
    expect(screen.getByRole("button", { name: "The way. Show all of it." })).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("is drawn anew in the theme of the reader when that changes", async () => {
    document.documentElement.style.setProperty("--ink", "#111111");
    visit(diagram(FLOW));
    expect(await picture()).toContain("#111111");
    document.documentElement.style.setProperty("--ink", "#eeeeee");
    act(() => setThemePreference("dark"));
    await waitFor(async () => expect(await picture()).toContain("#eeeeee"));
    act(() => setThemePreference("system"));
    document.documentElement.removeAttribute("style");
  });

  it("is its source, with one line that says so, when there is a mistake in it", async () => {
    const wrong = `${FLOW} -->`;
    const { container } = visit(diagram(wrong));
    const said = await screen.findByText(
      "This diagram has a mistake in it, so it cannot be drawn.",
    );
    expect(said).toHaveAttribute("role", "status");
    const sources = [...container.querySelectorAll("pre code")].map((code) => code.textContent);
    expect(sources).toEqual([wrong]);
    expect(pictures()).toEqual([]);
    expect(stillLoading()).not.toBeInTheDocument();
    // The reader cannot change it: nothing about the line of the mistake, and nothing to try.
    expect(article(container)).not.toHaveTextContent(/Line \d/);
    expect(screen.queryByRole("button", { name: "Try again" })).not.toBeInTheDocument();
  });

  it("is code like any other while nothing is written in it, or in another language", () => {
    const { container } = visit(diagram("  \n"), {
      indent: 0,
      content: { type: "code", language: "mermaids", long_lines: "scroll", text: FLOW },
    });
    return waitFor(() => expect(container.querySelectorAll("pre code")).toHaveLength(2)).then(
      () => {
        expect(stillLoading()).not.toBeInTheDocument();
        expect(pictures()).toEqual([]);
      },
    );
  });
});

/** A source that asks for everything a picture could do to the page it is on. */
const SMUGGLING = `%%{init: {"securityLevel": "loose", "htmlLabels": true, "themeCSS": "@import url(https://evil.example/s.css)"}}%%
flowchart LR
A["<img src=https://evil.example/p.png onerror=alert(1)>"] --> B["<script>alert(1)</script>"]
B --> C["<foreignObject><iframe src=https://evil.example/f></iframe></foreignObject>"]
D@{ img: "https://evil.example/a.png", label: "D" } --> A
click A call alert()
click B href "javascript:alert(1)"
click C href "https://evil.example/b" _blank`;

describe("what the source of a stranger could smuggle into the page", () => {
  it("is in no element of the page: the picture is an image, which runs, loads and leads nowhere", async () => {
    const alerted = vi.spyOn(window, "alert").mockImplementation(() => undefined);
    const smuggled = watchAdded(`${NOT_AN_IMAGE}, [onerror], [onclick], [onload]`);
    const { container } = visit(diagram(SMUGGLING));
    await waitFor(() => expect(pictures()).toHaveLength(1));
    expect(smuggled()).toEqual([]);
    expect(alerted).not.toHaveBeenCalled();
    const images = [...article(container).querySelectorAll("img")];
    expect(images.map((image) => image.src.slice(0, 19))).toEqual(["data:image/svg+xml;"]);
    // Nothing in the text leads anywhere or fetches anything.
    expect(
      article(container).querySelector("[href], [srcset], [style*='url'], style, link"),
    ).toBeNull();

    // And the picture itself names no other site, for whoever saves it and opens the file.
    const parts = partsOf(drawnIn(pictures()[0]));
    expect(parts.querySelectorAll("script, foreignObject, iframe, parsererror")).toHaveLength(0);
    for (const element of parts.querySelectorAll("*")) {
      for (const { name, value } of element.attributes) {
        expect(name).not.toMatch(/^on/);
        expect(value).not.toMatch(/javascript:|evil/);
      }
    }
    // A press shows the same image large, and leads nowhere.
    await userEvent.click(pictures()[0] ?? document.body);
    const dialog = await screen.findByRole("dialog");
    expect(dialog.querySelector("img")?.src).toMatch(/^data:image\/svg\+xml;/);
    expect(smuggled()).toEqual([]);
  });
});
