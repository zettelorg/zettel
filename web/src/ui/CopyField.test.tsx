import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { CopyField } from "./CopyField";

const link = "https://notes.example/invite#0a1b";

const selection = (input: HTMLElement) => {
  if (!(input instanceof HTMLInputElement)) throw new Error("not an input");
  return input.value.slice(input.selectionStart ?? 0, input.selectionEnd ?? 0);
};

describe("CopyField", () => {
  it("copies the value and says so", async () => {
    const user = userEvent.setup();
    render(<CopyField label="Invite link" value={link} />);
    // The button names what it copies, for whoever hears several of them in a row.
    await user.click(screen.getByRole("button", { name: "Copy Invite link" }));
    expect(await navigator.clipboard.readText()).toBe(link);
    expect(screen.getByRole("status")).toHaveTextContent("Copied");
  });

  it("can be selected, but not changed", async () => {
    const user = userEvent.setup();
    render(<CopyField label="Invite link" value={link} />);
    const input = screen.getByRole("textbox", { name: "Invite link" });
    await user.click(input);
    await user.keyboard("x");
    expect(input).toHaveValue(link);
    fireEvent.focus(input);
    expect(selection(input)).toBe(link);
  });

  // The browser gives a page no clipboard over plain HTTP, as on a server at home.
  it("selects the value and says how to copy it when there is no clipboard", async () => {
    const user = userEvent.setup();
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: undefined });
    render(<CopyField label="Invite link" value={link} />);
    await user.click(screen.getByRole("button", { name: "Copy Invite link" }));
    expect(screen.getByRole("status")).toHaveTextContent(/press ctrl\+c/i);
    const input = screen.getByRole("textbox", { name: "Invite link" });
    expect(input).toHaveFocus();
    expect(selection(input)).toBe(link);
  });

  // After the first press the button has the focus, and the hint still says which keys copy.
  it("selects the value again each time, as long as there is no clipboard", async () => {
    const user = userEvent.setup();
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: undefined });
    render(<CopyField label="Invite link" value={link} />);
    const button = screen.getByRole("button", { name: "Copy Invite link" });
    const input = screen.getByRole("textbox", { name: "Invite link" });
    await user.click(button);
    await waitFor(() => expect(input).toHaveFocus());

    // Somebody clicks elsewhere, or moves on with Tab, and then asks again.
    button.focus();
    if (input instanceof HTMLInputElement) input.setSelectionRange(0, 0);
    expect(selection(input)).toBe("");
    await user.click(button);
    await waitFor(() => expect(input).toHaveFocus());
    expect(selection(input)).toBe(link);
    expect(screen.getByRole("status")).toHaveTextContent(/press ctrl\+c/i);
  });

  describe("with something else to show than what it copies", () => {
    const header = "Authorization: Bearer ztl_pat_0a1b";
    const masked = "Authorization: Bearer ztl_pat_…";

    it("shows that, and copies the value", async () => {
      const user = userEvent.setup();
      render(<CopyField label="Header" value={header} shown={masked} />);
      const input = screen.getByRole("textbox", { name: "Header" });
      expect(input).toHaveValue(masked);

      await user.click(screen.getByRole("button", { name: "Copy Header" }));
      expect(await navigator.clipboard.readText()).toBe(header);
      // Copied on purpose, and still not on the screen.
      expect(input).toHaveValue(masked);
      expect(document.body.innerHTML).not.toContain("0a1b");
    });

    it("shows the value, selected, only when there is no clipboard to copy it with", async () => {
      const user = userEvent.setup();
      Object.defineProperty(navigator, "clipboard", { configurable: true, value: undefined });
      render(<CopyField label="Header" value={header} shown={masked} />);
      await user.click(screen.getByRole("button", { name: "Copy Header" }));
      const input = screen.getByRole("textbox", { name: "Header" });
      await waitFor(() => expect(input).toHaveFocus());
      expect(input).toHaveValue(header);
      expect(selection(input)).toBe(header);
      expect(screen.getByRole("status")).toHaveTextContent(/press ctrl\+c/i);
    });
  });
});
