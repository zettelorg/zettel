import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { draw, inert, mistakeOf } from "@/ui/shown/diagram";
import { setThemePreference } from "@/ui/theme";

import { caretAt, closePagesAfterEach, typeText } from "../../testing";
import { isSourceShown, mermaid, openShown } from "../testing";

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

  it("names no other site, shown or copied: no picture to fetch and no link to follow", async () => {
    const drawn = await draw(
      `flowchart LR
A@{ img: "https://evil.example/a.png", label: "A" } --> B[there]
click B href "https://evil.example/b" _blank`,
      "light",
    );
    expect(drawn.svg).not.toMatch(/evil|target=/);
    expect(drawn.svg).toMatch(/^<svg /);
    expect(drawn.svg).toContain("<image");
  });

  it("keeps of the addresses in a picture only those that are in it", () => {
    const made = inert(
      `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">
<style>@import url(https://a.example/s.css);</style><style>.a{fill:red}</style>
<a href="https://a.example/" target="_blank"><text>go</text></a><a xlink:href="//a.example"><text>go</text></a>
<image href="http://a.example/p.png"/><image href="data:image/png;base64,AAAA"/><a href="data:image/png;base64,AAAA"/>
<use href="#mark"/><path marker-end="url(#head)" style="fill:url('https://a.example/f')"/>
<rect fill="url( https://a.example/g )"/><image src="https://a.example/q"/></svg>`,
    );
    expect(made).not.toMatch(/a\.example|target/);
    const kept = new DOMParser().parseFromString(made, "image/svg+xml");
    expect(kept.querySelectorAll("style")).toHaveLength(1);
    expect(kept.querySelectorAll("a, image, text")).toHaveLength(8);
    const addresses = [...kept.querySelectorAll("*")].flatMap((one) =>
      [...one.attributes].filter(({ localName }) => localName === "href").map(({ value }) => value),
    );
    expect(addresses).toEqual(["data:image/png;base64,AAAA", "#mark"]);
    expect(made).toContain('marker-end="url(#head)"');
    expect(() => inert("<svg><a></svg>")).toThrow();
  });

  // By hand, since the library writes none of it today: what holds is not that it never will.
  it("has nothing in it that runs or holds another document, whatever the library writes", () => {
    const made = inert(
      `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" onload="alert(1)">
<script>alert(2)</script><script href="data:text/javascript,alert(3)"/>
<g onclick="alert(4)" ONMOUSEOVER="alert(5)"><text id="kept">stays</text></g>
<foreignObject width="10" height="10"><body xmlns="http://www.w3.org/1999/xhtml"><iframe src="/"></iframe><p id="inside">in</p></body></foreignObject>
<iframe xmlns="http://www.w3.org/1999/xhtml" srcdoc="x"></iframe><object xmlns="http://www.w3.org/1999/xhtml" data="/"></object>
<embed xmlns="http://www.w3.org/1999/xhtml" type="image/svg+xml"></embed>
<a id="link"><animate attributeName="href" to="javascript:alert(6)"/><set attributeName="xlink:href" to="javascript:alert(7)"/><text>go</text></a>
<rect id="moves"><animate attributeName="opacity" from="0" to="1" dur="1s"/></rect></svg>`,
    );
    expect(made).not.toMatch(/alert|script|foreignObject|iframe|object|embed|srcdoc/i);
    const kept = new DOMParser().parseFromString(made, "image/svg+xml");
    for (const element of kept.querySelectorAll("*")) {
      for (const { name } of element.attributes) expect(name).not.toMatch(/^on/i);
    }
    // What only draws stays: the text, the link without its address, and what moves no address.
    expect(kept.querySelector("#kept")?.textContent).toBe("stays");
    expect(kept.querySelector("#inside")).toBeNull();
    expect(kept.querySelector("#link")?.children).toHaveLength(1);
    expect(kept.querySelector("#moves animate")?.getAttribute("attributeName")).toBe("opacity");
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
