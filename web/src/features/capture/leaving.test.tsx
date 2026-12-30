import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { closeDesktopWindow } from "@/lib/windows";
import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { aPageVersion } from "@/test/history";
import { renderApp } from "@/test/render-app";

import { BODY, family, keptDraft, open, PAGES, saveButton, serve, SPACES } from "./capture-setup";

// The desktop app is around the page when this says so: only `lib/desktop.ts` knows how it is asked.
vi.mock("@/lib/windows", () => ({ closeDesktopWindow: vi.fn(() => false) }));

/** The desktop app around the page, and how often its window was told to close. */
function inDesktopApp() {
  return vi.mocked(closeDesktopWindow).mockReturnValue(true);
}

describe("leaving the quick note", () => {
  afterEach(() => {
    vi.mocked(closeDesktopWindow).mockReset().mockReturnValue(false);
  });

  it("leads to the app on Escape and on Close, and keeps what was typed", async () => {
    serve();
    const { user, note, router } = await open();
    const navigate = vi.spyOn(router, "navigate").mockResolvedValue();
    await user.type(note, "Half a thought{Escape}");
    expect(navigate).toHaveBeenCalledExactlyOnceWith({ to: "/" });
    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(navigate).toHaveBeenCalledTimes(2);
    expect(keptDraft()).toMatchObject({ text: "Half a thought" });
  });

  it("closes the window of the desktop app on Escape, and goes nowhere", async () => {
    serve();
    const close = inDesktopApp();
    const { user, note, router } = await open();
    const navigate = vi.spyOn(router, "navigate");
    await user.type(note, "Half a thought{Escape}");
    expect(close).toHaveBeenCalledOnce();
    expect(navigate).not.toHaveBeenCalled();
    expect(keptDraft()).toMatchObject({ text: "Half a thought" });
  });

  it("closes the window of the desktop app once the note is saved, and not before", async () => {
    const text = deferred();
    const api = serve([family], {
      [BODY]: async () => {
        await text.promise;
        return { version: aPageVersion("1"), undo_version_id: null };
      },
    });
    const close = inDesktopApp();
    const { user, note } = await open();
    await user.type(note, "Call the plumber");
    await user.click(saveButton());
    await waitFor(() => expect(api.calls(BODY)).toHaveLength(1));
    expect(close).not.toHaveBeenCalled();

    text.resolve();
    await waitFor(() => expect(close).toHaveBeenCalledOnce());
    // The window may be shown again for the next note, which begins empty and says nothing.
    expect(note).toHaveValue("");
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    // With the cursor where the next one is written, though it was on the button.
    expect(note).toHaveFocus();
  });

  it("does not close the window for a note that was not saved", async () => {
    serve([family], { [PAGES]: () => apiFailure("forbidden") });
    const close = inDesktopApp();
    const { user, note } = await open();
    await user.type(note, "Call the plumber");
    await user.keyboard("{Control>}{Enter}{/Control}");
    expect(await screen.findByRole("alert")).toHaveTextContent(/^Not saved\./);
    expect(close).not.toHaveBeenCalled();
  });

  it("is told in words by somebody who is in no workspace, and leaves on Escape too", async () => {
    const api = serve([]);
    const { router } = renderApp("/capture");
    expect(
      await screen.findByText(/You are in no workspace yet, so a note has no place\./),
    ).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Open Zettel" })).toHaveAttribute("href", "/");
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    const navigate = vi.spyOn(router, "navigate").mockResolvedValue();
    await userEvent.setup().keyboard("{Escape}");
    expect(navigate).toHaveBeenCalledExactlyOnceWith({ to: "/" });
    expect(api.calls(SPACES)).toEqual([]);
  });
});
