import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { setThemePreference } from "@/ui/theme";

import { caretAt, closePagesAfterEach, typeText } from "../../testing";
import { isSourceShown, mermaid, openShown } from "../testing";
import { draw } from "./draw";
import { mistakeOf } from "./library";

closePagesAfterEach();

const FLOW = "flowchart LR\nA[Start] --> B[Done]";

const picture = async (): Promise<string> => {
  const button = await screen.findByRole("button", { name: /Show it large/ });
  return decodeURIComponent(button.querySelector("img")?.getAttribute("src") ?? "");
};

describe("a diagram", () => {
  it("is shown for code in the language Mermaid, with the source closed", async () => {
    const page = openShown(mermaid(FLOW));
    expect(await picture()).toContain(">Start<");
    expect(isSourceShown(page)).toBe(false);
  });

  it("stays while there is a mistake in it, which is said in words", async () => {
    const page = openShown(mermaid(FLOW));
    await picture();
    caretAt(page, [1, FLOW.length]);
    typeText(page, " -->");
    const mistake = await screen.findByText(/^Line 2: Expected a node id/);
    expect(mistake).toHaveAttribute("role", "status");
    expect(await picture()).toContain(">Start<");
    typeText(page, " C[End]");
    await waitFor(() => expect(screen.queryByText(/^Line 2/)).not.toBeInTheDocument());
    expect(await picture()).toContain(">End<");
  });

  it("is drawn anew for another theme", async () => {
    document.documentElement.style.setProperty("--ink", "#111111");
    openShown(mermaid(FLOW));
    expect(await picture()).toContain("#111111");
    document.documentElement.style.setProperty("--ink", "#eeeeee");
    act(() => setThemePreference("dark"));
    await waitFor(async () => expect(await picture()).toContain("#eeeeee"));
    act(() => setThemePreference("system"));
    document.documentElement.removeAttribute("style");
  });

  it("is made large by a click, and small again", async () => {
    openShown(mermaid(`${FLOW}\naccTitle: The way`));
    await userEvent.click(await screen.findByRole("button", { name: "The way. Show it large." }));
    const dialog = await screen.findByRole("dialog", { name: "The way" });
    expect(dialog.querySelector("img")).toHaveAttribute("alt", "The way");
    await userEvent.click(screen.getByRole("button", { name: "The way. Show it larger." }));
    expect(screen.getByRole("button", { name: "The way. Show all of it." })).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("is copied as SVG", async () => {
    const write = vi.fn(() => Promise.resolve());
    const user = userEvent.setup();
    vi.spyOn(navigator.clipboard, "writeText").mockImplementation(write);
    openShown(mermaid(FLOW));
    await picture();
    await user.click(screen.getByRole("button", { name: "Diagram actions" }));
    await user.click(await screen.findByRole("menuitem", { name: "Copy as SVG" }));
    await waitFor(() => expect(write).toHaveBeenCalledWith(expect.stringMatching(/^<svg /)));
  });
});

describe("what a source could smuggle in", () => {
  it("is not in the picture, whatever the source asks for", async () => {
    const drawn = await draw(
      `%%{init: {"securityLevel": "loose", "themeCSS": "@import url(https://evil.example)"}}%%
flowchart LR
A["<img src=x onerror=alert(1)>"] --> B["<script>alert(1)</script>"]
click A call alert()
click B href "javascript:alert(1)"`,
      "light",
    );
    const svg = new DOMParser().parseFromString(drawn.svg, "image/svg+xml");
    expect(svg.querySelectorAll("script, foreignObject, image, style, parsererror")).toHaveLength(
      0,
    );
    for (const element of svg.querySelectorAll("*")) {
      for (const { name, value } of element.attributes) {
        expect(name).not.toMatch(/^on/);
        expect(value).not.toMatch(/javascript:|evil/);
      }
    }
  });

  it.each([
    ["not a diagram", /first line does not name a kind/],
    ["sequenceDiagram\nAna->>Bob Hi", /^Line 2: Expected a message text/],
  ])("%s is a mistake of the source", async (source, words) => {
    const mistake = await draw(source, "light").then(() => null, mistakeOf);
    expect(mistake?.is === "source" && mistake.words).toMatch(words);
  });

  it("another failure is none of the source", async () => {
    expect(await mistakeOf(new TypeError("Failed to fetch"))).toEqual({ is: "lost" });
  });
});
