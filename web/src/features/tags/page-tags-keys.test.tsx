import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { W } from "@/test/workspace";

import { chipNames, home, ideas, openPlan, slowHands, tagField, tagServer, work } from "./testing";

const P = `${W}/pages/{page_id}`;
const field = tagField;
const chips = chipNames;

describe("taking a tag off a page with a key", () => {
  it("marks the last tag on Backspace in the empty field, and takes it off on the next", async () => {
    const server = tagServer([home, ideas, work], [work, home]);
    const { tags, user, api } = await openPlan(server);
    const pause = slowHands();
    await waitFor(() => expect(chips(tags)).toEqual(["Home", "Work"]));
    await user.click(await field());
    await user.keyboard("x{Backspace}");
    expect(chips(tags)).toEqual(["Home", "Work"]);
    await user.keyboard("{Backspace}");
    // Marked, and said: nothing is taken off yet.
    expect(chips(tags)).toEqual(["Home", "Work"]);
    expect(
      await screen.findByText("Press Backspace again to remove the tag Work."),
    ).toBeInTheDocument();
    expect(api.calls(`DELETE ${P}/tags/{tag_id}`)).toHaveLength(0);
    pause();
    await user.keyboard("{Backspace}");
    expect(chips(tags)).toEqual(["Home"]);
    await waitFor(() => expect(server.onPage()).toEqual(["Home"]));
    expect(await screen.findByText("Removed the tag Work.")).toBeInTheDocument();
    expect(await field()).toHaveFocus();
    // The next one is not marked by the press that took the last one.
    await user.keyboard("a{Backspace}");
    expect(screen.queryByText(/^Press Backspace again/)).not.toBeInTheDocument();
  });

  it("takes no tag off while Backspace is held, however many there are", async () => {
    const server = tagServer([home, ideas, work], [work, home, ideas]);
    const { tags, user, api } = await openPlan(server);
    await waitFor(() => expect(chips(tags)).toHaveLength(3));
    const input = await field();
    await user.click(input);
    await user.keyboard("xy");
    fireEvent.keyDown(input, { key: "Backspace" });
    fireEvent.change(input, { target: { value: "" } });
    for (let n = 0; n < 12; n += 1) fireEvent.keyDown(input, { key: "Backspace", repeat: true });
    expect(chips(tags)).toHaveLength(3);
    expect(screen.queryByText(/^Press Backspace again/)).not.toBeInTheDocument();
    expect(api.calls(`DELETE ${P}/tags/{tag_id}`)).toHaveLength(0);
  });

  it("takes one tag for a key that is held and arrives as presses of its own, and marks no more", async () => {
    const server = tagServer([home, ideas, work], [work, home, ideas]);
    const { tags, user, api } = await openPlan(server);
    await waitFor(() => expect(chips(tags)).toHaveLength(3));
    const input = await field();
    await user.click(input);
    await user.keyboard("xy");
    // No press says that it repeats, as from a remote desktop: what was typed goes first.
    fireEvent.keyDown(input, { key: "Backspace" });
    fireEvent.change(input, { target: { value: "" } });
    for (let n = 0; n < 12; n += 1) {
      fireEvent.keyDown(input, { key: "Backspace" });
      fireEvent.keyUp(input, { key: "Backspace" });
    }
    // The first of them in the empty field marks the last tag. None of the rest is a new press.
    expect(await screen.findByText(/^Press Backspace again/)).toBeInTheDocument();
    expect(chips(tags)).toHaveLength(3);
    expect(api.calls(`DELETE ${P}/tags/{tag_id}`)).toHaveLength(0);
  });

  it("takes one tag off for Enter that is held on its button, and not its neighbours too", async () => {
    const server = tagServer([home, ideas, work], [work, home, ideas]);
    const { tags, user, api } = await openPlan(server);
    await waitFor(() => expect(chips(tags)).toEqual(["Home", "Ideas", "Work"]));
    within(tags).getByRole("button", { name: "Remove the tag Home" }).focus();
    // The focus moves to the button beside it, which the key that is still down would press.
    await user.keyboard("{Enter>8/}");
    expect(chips(tags)).toEqual(["Ideas", "Work"]);
    await waitFor(() => expect(api.calls(`DELETE ${P}/tags/{tag_id}`)).toHaveLength(1));
    expect(within(tags).getByRole("button", { name: "Remove the tag Ideas" })).toHaveFocus();
  });

  it("takes one tag off for a double click, though the next one has moved under the pointer", async () => {
    const { tags, user, api } = await openPlan(tagServer([home, ideas, work], [work, home, ideas]));
    const pause = slowHands();
    await waitFor(() => expect(chips(tags)).toEqual(["Home", "Ideas", "Work"]));
    // Both presses in one turn, as fast as a double click is on any machine.
    const first = within(tags).getByRole("button", { name: "Remove the tag Home" });
    const second = within(tags).getByRole("button", { name: "Remove the tag Ideas" });
    act(() => {
      fireEvent.click(first);
      fireEvent.click(second);
    });
    expect(chips(tags)).toEqual(["Ideas", "Work"]);
    // A press of its own takes the next one.
    pause();
    await user.click(within(tags).getByRole("button", { name: "Remove the tag Ideas" }));
    expect(chips(tags)).toEqual(["Work"]);
    await waitFor(() => expect(api.calls(`DELETE ${P}/tags/{tag_id}`)).toHaveLength(2));
  });

  it("does not say old news again when the mark is dropped", async () => {
    const { tags, user } = await openPlan(tagServer([home, work], [home]));
    await user.click(await field());
    await user.keyboard("wor{Enter}");
    const said = await screen.findByText("Added the tag Work.");
    await waitFor(() => expect(chips(tags)).toEqual(["Home", "Work"]));
    await user.keyboard("{Backspace}");
    expect(said).toHaveTextContent("Press Backspace again to remove the tag Work.");
    await user.keyboard("{ArrowDown}");
    expect(said).toBeEmptyDOMElement();
  });

  it("forgets the mark when the person does anything else", async () => {
    const { tags, user, api } = await openPlan(tagServer([home, work], [work, home]));
    const pause = slowHands();
    await waitFor(() => expect(chips(tags)).toEqual(["Home", "Work"]));
    await user.click(await field());
    await user.keyboard("{Backspace}");
    await screen.findByText(/^Press Backspace again/);
    await user.keyboard("{ArrowDown}{Escape}");
    expect(screen.queryByText(/^Press Backspace again/)).not.toBeInTheDocument();
    // So this one marks again, and takes nothing.
    pause();
    await user.keyboard("{Backspace}");
    expect(chips(tags)).toEqual(["Home", "Work"]);
    expect(api.calls(`DELETE ${P}/tags/{tag_id}`)).toHaveLength(0);
  });
});
