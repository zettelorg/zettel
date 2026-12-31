import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import type * as Editor from "@/editor";
import { useSaveState, type UnsentText } from "@/editor";
import { reload } from "@/lib/leave";
import { apiFailure } from "@/test/api-mock";
import { listOf } from "@/test/lists";
import { W } from "@/test/workspace";

import { lastGood, noClipboard, openDamaged, plan, point, RECOVER, RECOVERY } from "./testing";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));
// The door of the editor as it is, with what a page says of its changes open to a test: text
// that was typed and never stored is made by an editor on a socket, which other tests are about.
vi.mock("@/editor", async (original) => {
  const editor = await original<typeof Editor>();
  return { ...editor, useSaveState: vi.fn(editor.useSaveState) };
});

afterEach(() => {
  vi.mocked(useSaveState).mockReset();
});

describe("text that was typed and not saved", () => {
  const unsent: UnsentText = { text: "A line I typed\nand another", others: 2 };

  it("comes first: the page is not recovered before it is copied", async () => {
    const { view, user, api } = await openDamaged(
      { unsent },
      { [RECOVER]: () => ({ version: point("b") }) },
    );
    await user.click(within(view).getByRole("button", { name: "Recover this version…" }));
    const dialog = await screen.findByRole("dialog", {
      name: "First, what you typed and was not saved",
    });
    expect(within(dialog).getByRole("textbox", { name: "Text that was not saved" })).toHaveValue(
      unsent.text,
    );
    expect(dialog).toHaveTextContent(
      "2 other changes of yours were not saved either: text that was moved, deleted or formatted.",
    );
    const recover = within(dialog).getByRole("button", { name: "Recover the page" });
    expect(recover).toBeDisabled();
    await user.click(within(dialog).getByRole("button", { name: "Copy text" }));
    expect(await within(dialog).findByText("Copied")).toBeInTheDocument();
    expect(await navigator.clipboard.readText()).toBe(unsent.text);
    expect(recover).toBeEnabled();
    await user.click(recover);
    await waitFor(() => expect(reload).toHaveBeenCalledTimes(1));
    expect(api.calls(RECOVER)).toHaveLength(1);
  });

  it("stays copied when the person ticks that they do not need it, and unticks it again", async () => {
    const { view, user } = await openDamaged({ unsent });
    await user.click(within(view).getByRole("button", { name: "Recover this version…" }));
    const dialog = await screen.findByRole("dialog");
    const recover = within(dialog).getByRole("button", { name: "Recover the page" });
    await user.click(within(dialog).getByRole("button", { name: "Copy text" }));
    await within(dialog).findByText("Copied");
    const waive = within(dialog).getByRole("checkbox", { name: "I do not need this" });
    await user.click(waive);
    await user.click(waive);
    expect(waive).not.toBeChecked();
    // The copy is in the clipboard all the same.
    expect(recover).toBeEnabled();
  });

  it("is selected where the browser cannot copy, and that is not taken for a copy", async () => {
    const { view, user } = await openDamaged({ unsent });
    noClipboard();
    await user.click(within(view).getByRole("button", { name: "Recover this version…" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "Copy text" }));
    expect(
      await within(dialog).findByText("Press Ctrl+C, or Cmd+C on a Mac, to copy."),
    ).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Recover the page" })).toBeDisabled();
  });

  it("counts as copied when it is copied with the keys, where the button cannot", async () => {
    const { view, user } = await openDamaged({ unsent });
    noClipboard();
    await user.click(within(view).getByRole("button", { name: "Recover this version…" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "Copy text" }));
    const recover = within(dialog).getByRole("button", { name: "Recover the page" });
    expect(recover).toBeDisabled();
    fireEvent.copy(within(dialog).getByRole("textbox", { name: "Text that was not saved" }));
    expect(recover).toBeEnabled();
  });

  it("is still asked about when somebody else recovers the page first", async () => {
    let recovered = false;
    const { view, user, say } = await openDamaged(
      { unsent },
      {
        [RECOVERY]: () => (recovered ? apiFailure("conflict") : lastGood),
        [`GET ${W}/pages`]: () => listOf([plan]),
      },
    );
    await user.click(within(view).getByRole("button", { name: "Recover this version…" }));
    await screen.findByRole("dialog");
    recovered = true;
    say({ type: "pages_changed", page_ids: [plan.id] });
    // The question goes, since there is nothing left to recover. Her text does not.
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    const said = await within(view).findByText(/somebody has recovered it in the meantime/);
    expect(said).toHaveAttribute("role", "status");
    expect(said).toHaveTextContent(
      "somebody has recovered it in the meantime. What you typed here and was not saved is not on it.",
    );
    await waitFor(() => expect(said).toHaveFocus());
    expect(within(view).getByRole("textbox", { name: "Text that was not saved" })).toHaveValue(
      unsent.text,
    );
    const again = within(view).getByRole("button", { name: "Reload page" });
    expect(again).toBeDisabled();
    await user.click(within(view).getByRole("checkbox", { name: "I do not need this" }));
    await user.click(again);
    expect(reload).toHaveBeenCalledTimes(1);
  });

  it("says after the recovery why the browser may ask before the page is loaded anew", async () => {
    const { view, user } = await openDamaged(
      { unsent },
      { [RECOVER]: () => ({ version: point("b") }) },
    );
    await user.click(within(view).getByRole("button", { name: "Recover this version…" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("checkbox", { name: "I do not need this" }));
    await user.click(within(dialog).getByRole("button", { name: "Recover the page" }));
    const done = await screen.findByRole("dialog", { name: "The page is recovered" });
    expect(done).toHaveTextContent("You have dealt with that text: leave.");
    // Whoever stays after all has the way on in front of them.
    await user.click(within(done).getByRole("button", { name: "Reload page" }));
    expect(reload).toHaveBeenCalledTimes(2);
  });

  it("can be given up on purpose, and only on purpose", async () => {
    const { view, user, api } = await openDamaged(
      { unsent },
      { [RECOVER]: () => ({ version: point("b") }) },
    );
    await user.click(within(view).getByRole("button", { name: "Recover this version…" }));
    const dialog = await screen.findByRole("dialog");
    const recover = within(dialog).getByRole("button", { name: "Recover the page" });
    expect(recover).toBeDisabled();
    await user.click(within(dialog).getByRole("checkbox", { name: "I do not need this" }));
    await user.click(recover);
    await waitFor(() => expect(api.calls(RECOVER)).toHaveLength(1));
  });

  it("is named when it has no words: changes that moved, deleted or formatted text", async () => {
    const { view, user } = await openDamaged({ unsent: { text: "", others: 1 } });
    await user.click(within(view).getByRole("button", { name: "Recover this version…" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).queryByRole("textbox")).not.toBeInTheDocument();
    expect(dialog).toHaveTextContent("1 change of yours was not saved either");
    expect(within(dialog).getByRole("button", { name: "Recover the page" })).toBeDisabled();
  });
});
