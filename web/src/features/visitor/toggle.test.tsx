import { fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { PublicBlock, PublicContent } from "@/api/types";
import { mockApi } from "@/test/api-mock";

import { open, S, secret, shared } from "./testing";

const words = (text: string): Extract<PublicContent, { type: "paragraph" }>["text"] => [
  { type: "text", text, marks: [] },
];

const toggle = (text: string, indent = 0): PublicBlock => ({
  indent,
  content: { type: "toggle", text: words(text) },
});

const line = (text: string, indent = 0): PublicBlock => ({
  indent,
  content: { type: "paragraph", text: words(text) },
});

const blocks: PublicBlock[] = [
  line("Above"),
  toggle("Packing"),
  line("Shoes", 1),
  toggle("Papers", 1),
  line("Passport", 2),
  line("Below"),
  toggle("Nothing in it"),
];

async function visit() {
  mockApi({ [`GET ${S}`]: () => shared({ shows: "page", blocks }) });
  const page = open(`/shared/${secret}`);
  await screen.findByText("Above");
  return page;
}

const twists = () => screen.getAllByRole("button", { name: "Show what is below" });

/** The element that a toggle says it folds. */
function belowOf(twist: HTMLElement): HTMLElement {
  const below = document.getElementById(twist.getAttribute("aria-controls") ?? "");
  if (!below) throw new Error("The toggle names nothing below it");
  return below;
}

describe("a toggle on the page of a public link", () => {
  it("begins open, as its writer has it, and says so", async () => {
    await visit();
    // One with nothing below it has nothing to fold, and is a mark as before.
    expect(twists()).toHaveLength(2);
    for (const twist of twists()) expect(twist).toHaveAttribute("aria-expanded", "true");
    for (const word of ["Shoes", "Passport", "Below"]) expect(screen.getByText(word)).toBeVisible();
    const [packing, papers] = twists();
    if (!packing || !papers) throw new Error("There are not two toggles");
    // What is below a toggle is what is deeper than it, down to the next block that is not.
    expect(belowOf(packing)).toHaveTextContent("ShoesPapersPassport");
    expect(belowOf(packing)).not.toHaveTextContent("Below");
    expect(belowOf(papers)).toHaveTextContent(/^Passport$/);
  });

  it("is folded and unfolded by the keyboard, and what is below it is hidden from everybody meanwhile", async () => {
    await visit();
    const [packing, papers] = twists();
    if (!packing || !papers) throw new Error("There are not two toggles");
    packing.focus();
    await userEvent.keyboard("{Enter}");
    expect(packing).toHaveAttribute("aria-expanded", "false");
    expect(packing).toHaveFocus();
    for (const word of ["Shoes", "Papers", "Passport"]) {
      expect(screen.getByText(word)).not.toBeVisible();
    }
    // Hidden as an element is, and for the search of the browser to find where it can.
    expect(belowOf(packing)).toHaveAttribute("hidden", "until-found");
    expect(screen.queryByRole("button", { name: "Show what is below", expanded: true })).toBeNull();
    // The toggle itself and what follows it stay.
    expect(screen.getByText("Packing")).toBeVisible();
    expect(screen.getByText("Below")).toBeVisible();

    await userEvent.keyboard(" ");
    expect(packing).toHaveAttribute("aria-expanded", "true");
    expect(belowOf(packing)).not.toHaveAttribute("hidden");
    expect(screen.getByText("Passport")).toBeVisible();

    // One inside another is folded by itself, and stays as it is when the outer one is turned.
    await userEvent.click(papers);
    expect(screen.getByText("Shoes")).toBeVisible();
    expect(screen.getByText("Passport")).not.toBeVisible();
    await userEvent.click(packing);
    await userEvent.click(packing);
    expect(screen.getByText("Shoes")).toBeVisible();
    expect(twists()[1]).toHaveAttribute("aria-expanded", "false");
    expect(screen.getByText("Passport")).not.toBeVisible();
  });

  it("opens when the search of the browser finds a word in what it has folded", async () => {
    await visit();
    const [packing] = twists();
    if (!packing) throw new Error("There is no toggle");
    await userEvent.click(packing);
    expect(screen.getByText("Shoes")).not.toBeVisible();
    // What a browser does when it finds a word in such an element.
    fireEvent(belowOf(packing), new Event("beforematch", { bubbles: true }));
    await waitFor(() => expect(packing).toHaveAttribute("aria-expanded", "true"));
    expect(screen.getByText("Shoes")).toBeVisible();
  });
});
