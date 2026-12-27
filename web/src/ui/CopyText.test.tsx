import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { CopyText } from "./CopyText";

const words = "A line I typed\nand another";

describe("CopyText", () => {
  it("copies all of it with its button, says so, and tells its owner", async () => {
    const user = userEvent.setup();
    const onCopied = vi.fn<() => void>();
    render(<CopyText label="Text that was not saved" value={words} onCopied={onCopied} />);
    expect(screen.getByRole("textbox", { name: "Text that was not saved" })).toHaveValue(words);
    await user.click(screen.getByRole("button", { name: "Copy text" }));
    expect(await navigator.clipboard.readText()).toBe(words);
    expect(screen.getByRole("status")).toHaveTextContent("Copied");
    expect(onCopied).toHaveBeenCalledTimes(1);
  });

  // The browser gives a page no clipboard over plain HTTP, as on a server at home.
  it("selects the text where the button cannot copy, and does not take that for a copy", async () => {
    const user = userEvent.setup();
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: undefined });
    const onCopied = vi.fn<() => void>();
    render(<CopyText label="Text" value={words} onCopied={onCopied} />);
    await user.click(screen.getByRole("button", { name: "Copy text" }));
    expect(screen.getByRole("status")).toHaveTextContent(/press ctrl\+c/i);
    const box = screen.getByRole("textbox", { name: "Text" });
    if (!(box instanceof HTMLTextAreaElement)) throw new Error("no text area");
    expect(box.value.slice(box.selectionStart, box.selectionEnd)).toBe(words);
    expect(onCopied).not.toHaveBeenCalled();
  });

  it("takes a copy with the keys in the box for a copy", () => {
    const onCopied = vi.fn<() => void>();
    render(<CopyText label="Text" value={words} onCopied={onCopied} />);
    fireEvent.copy(screen.getByRole("textbox", { name: "Text" }));
    expect(onCopied).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("status")).toHaveTextContent("Copied");
  });
});
