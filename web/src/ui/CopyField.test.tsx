import { fireEvent, render, screen } from "@testing-library/react";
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
    await user.click(screen.getByRole("button", { name: "Copy" }));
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
    await user.click(screen.getByRole("button", { name: "Copy" }));
    expect(screen.getByRole("status")).toHaveTextContent(/press ctrl\+c/i);
    const input = screen.getByRole("textbox", { name: "Invite link" });
    expect(input).toHaveFocus();
    expect(selection(input)).toBe(link);
  });
});
