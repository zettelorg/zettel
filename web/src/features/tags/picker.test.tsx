import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { Tag } from "@/api/types";
import { whenTestEnds } from "@/test/rest";

import type { Offer } from "./offers";
import { TagPicker } from "./TagPicker";
import { aTag, home, ideas, work } from "./testing";

interface Calls {
  onPick: ReturnType<typeof vi.fn<(offer: Offer) => void>>;
  onBackspace: ReturnType<typeof vi.fn<() => void>>;
  onElse: ReturnType<typeof vi.fn<() => void>>;
}

function Field({ tags, calls }: { tags: readonly Tag[]; calls: Calls }) {
  return (
    <TagPicker
      label="Add a tag"
      placeholder="Add a tag"
      tags={tags}
      taken={[]}
      may="make"
      {...calls}
    />
  );
}

function open(onPick = vi.fn<(offer: Offer) => void>(), onBackspace = vi.fn<() => void>()) {
  const onEscape = vi.fn<() => void>();
  const onElse = vi.fn<() => void>();
  // Stands for a dialog around the field, which closes on Escape.
  const around = (event: KeyboardEvent) => {
    if (event.key === "Escape") onEscape();
  };
  document.body.addEventListener("keydown", around);
  whenTestEnds(() => document.body.removeEventListener("keydown", around));
  const calls = { onPick, onBackspace, onElse };
  const { rerender } = render(<Field tags={[home, ideas, work]} calls={calls} />);
  const field = screen.getByRole("combobox", { name: "Add a tag" });
  /** The tags that the person knows change, as when somebody else makes one. */
  const know = (tags: readonly Tag[]) => rerender(<Field tags={tags} calls={calls} />);
  return { field, ...calls, onEscape, know, user: userEvent.setup() };
}

const active = (field: HTMLElement) => {
  const id = field.getAttribute("aria-activedescendant");
  return id === null ? null : (document.getElementById(id)?.textContent ?? null);
};

describe("the field that finds a tag", () => {
  it("opens its list when it is clicked, and not when the focus arrives by itself", async () => {
    const { field, user } = open();
    expect(field).toHaveAttribute("aria-expanded", "false");
    act(() => field.focus());
    expect(field).toHaveAttribute("aria-expanded", "false");
    await user.click(field);
    expect(field).toHaveAttribute("aria-expanded", "true");
    expect(screen.getAllByRole("option").map((option) => option.textContent)).toEqual([
      "Home",
      "Ideas",
      "Work",
    ]);
  });

  it("is on no offer before something is typed, so that Enter alone adds nothing", async () => {
    const { field, user, onPick } = open();
    await user.click(field);
    expect(active(field)).toBeNull();
    await user.keyboard("{Enter}");
    expect(onPick).not.toHaveBeenCalled();
  });

  it("goes through the offers with the arrow keys, around the ends", async () => {
    const { field, user } = open();
    await user.click(field);
    await user.keyboard("{ArrowDown}");
    expect(active(field)).toBe("Home");
    await user.keyboard("{ArrowUp}");
    expect(active(field)).toBe("Work");
    await user.keyboard("{ArrowDown}{ArrowDown}");
    expect(active(field)).toBe("Ideas");
  });

  it("takes the offer the arrows are on, empties itself and keeps the focus", async () => {
    const { field, user, onPick } = open();
    await user.click(field);
    await user.keyboard("o{ArrowDown}{Enter}");
    expect(onPick).toHaveBeenCalledWith({ kind: "tag", tag: work });
    expect(field).toHaveValue("");
    expect(field).toHaveFocus();
  });

  it("takes an offer that is clicked, without losing the focus", async () => {
    const { field, user, onPick } = open();
    await user.click(field);
    await user.click(screen.getByRole("option", { name: "Ideas" }));
    expect(onPick).toHaveBeenCalledWith({ kind: "tag", tag: ideas });
    expect(field).toHaveFocus();
  });

  it("gives up on Escape: the text goes and the list closes, and the dialog around it stays", async () => {
    const { field, user, onEscape } = open();
    await user.click(field);
    await user.keyboard("wor{Escape}");
    expect(field).toHaveValue("");
    expect(field).toHaveAttribute("aria-expanded", "false");
    expect(onEscape).not.toHaveBeenCalled();
    // With nothing left to give up, Escape is the dialog's.
    await user.keyboard("{Escape}");
    expect(onEscape).toHaveBeenCalledTimes(1);
  });

  it("leaves Enter to the input method while a word is being composed", async () => {
    const { field, user, onPick } = open();
    await user.click(field);
    await user.keyboard("wor");
    fireEvent.keyDown(field, { key: "Enter", isComposing: true });
    expect(onPick).not.toHaveBeenCalled();
  });

  it("tells of Backspace only while it is empty", async () => {
    const { field, user, onBackspace } = open();
    await user.click(field);
    await user.keyboard("a{Backspace}");
    expect(onBackspace).not.toHaveBeenCalled();
    await user.keyboard("{Backspace}");
    expect(onBackspace).toHaveBeenCalledTimes(1);
  });

  it("tells nothing of a Backspace that is held down, however long", async () => {
    const { field, user, onBackspace } = open();
    await user.click(field);
    await user.keyboard("xy");
    // The key goes down once and then repeats: twice to clear the field, and on from there.
    fireEvent.keyDown(field, { key: "Backspace" });
    fireEvent.change(field, { target: { value: "" } });
    for (let n = 0; n < 5; n += 1) fireEvent.keyDown(field, { key: "Backspace", repeat: true });
    expect(onBackspace).not.toHaveBeenCalled();
    // Let go and pressed again, it is a press.
    fireEvent.keyDown(field, { key: "Backspace" });
    expect(onBackspace).toHaveBeenCalledTimes(1);
  });

  it("says when anything else is done in it: another key, a letter, the focus leaving", async () => {
    const { field, user, onElse } = open();
    await user.click(field);
    await user.keyboard("{Backspace}");
    expect(onElse).not.toHaveBeenCalled();
    await user.keyboard("{ArrowDown}");
    expect(onElse).toHaveBeenCalledTimes(1);
    onElse.mockClear();
    await user.keyboard("a");
    expect(onElse).toHaveBeenCalled();
    onElse.mockClear();
    fireEvent.blur(field);
    expect(onElse).toHaveBeenCalledTimes(1);
  });

  it("keeps the mark on the offer it was put on when the list changes under it", async () => {
    const { field, user, onPick, know } = open();
    await user.click(field);
    await user.keyboard("{ArrowDown}{ArrowDown}");
    expect(active(field)).toBe("Ideas");
    // Somebody else makes a tag that sorts before it: every place below moves by one.
    know([aTag(7, "Garden"), home, ideas, work]);
    expect(active(field)).toBe("Ideas");
    await user.keyboard("{Enter}");
    expect(onPick).toHaveBeenCalledWith({ kind: "tag", tag: ideas });
  });

  it("marks nothing when the marked offer is gone and nothing is typed", async () => {
    const { field, user, onPick, know } = open();
    await user.click(field);
    await user.keyboard("{ArrowDown}{ArrowDown}");
    know([home, work]);
    expect(active(field)).toBeNull();
    await user.keyboard("{Enter}");
    expect(onPick).not.toHaveBeenCalled();
  });

  /** jsdom lays nothing out: this says where the field is, and how wide the window. */
  function lay(field: HTMLElement, left: number, windowWidth: number) {
    const frame = field.parentElement;
    if (frame === null) throw new Error("no frame");
    vi.spyOn(frame, "getBoundingClientRect").mockReturnValue(new DOMRect(left, 0, 120, 24));
    vi.spyOn(document.documentElement, "clientWidth", "get").mockReturnValue(windowWidth);
    return () => screen.getByRole("listbox", { name: "Tags" }).parentElement?.className ?? "";
  }

  it("hangs its list from the end of the field where the start has no room for it", async () => {
    const { field, user } = open();
    const list = lay(field, 200, 390);
    await user.click(field);
    expect(list()).toContain("end-0");
    expect(list()).not.toContain("start-0");
  });

  it("moves its list when the window changes its width while it is open", async () => {
    const { field, user } = open();
    const list = lay(field, 200, 1280);
    await user.click(field);
    expect(list()).toContain("start-0");
    lay(field, 200, 390);
    fireEvent(window, new Event("resize"));
    expect(list()).toContain("end-0");
  });

  it("closes its list when the focus leaves", async () => {
    const { field, user } = open();
    await user.click(field);
    await user.tab();
    expect(field).toHaveAttribute("aria-expanded", "false");
  });
});
