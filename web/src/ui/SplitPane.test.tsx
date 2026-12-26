import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { SplitPane } from "./SplitPane";

function Split({ storageKey, collapsed }: { storageKey?: string; collapsed?: boolean }) {
  return (
    <SplitPane
      pane={<nav aria-label="Pages">Tree</nav>}
      defaultSize={260}
      minSize={200}
      maxSize={400}
      collapsed={collapsed ?? false}
      {...(storageKey !== undefined && { storageKey })}
    >
      <main>Page</main>
    </SplitPane>
  );
}

function handle() {
  return screen.getByRole("slider", { name: "Resize sidebar" });
}

describe("SplitPane", () => {
  it("exposes the pane's width and limits on a focusable handle", async () => {
    const user = userEvent.setup();
    render(<Split />);

    await user.tab();

    expect(handle()).toHaveFocus();
    expect(handle()).toHaveAttribute("aria-valuenow", "260");
    expect(handle()).toHaveAttribute("aria-valuemin", "200");
    expect(handle()).toHaveAttribute("aria-valuemax", "400");
    expect(handle()).toHaveAttribute("aria-valuetext", "260 pixels");
    expect(screen.getByRole("navigation").parentElement).toHaveStyle({ width: "260px" });
  });

  it("resizes with the arrow keys, Home, End and Enter, within its limits", async () => {
    const user = userEvent.setup();
    render(<Split />);
    await user.tab();

    await user.keyboard("{ArrowRight}{ArrowRight}");
    expect(handle()).toHaveAttribute("aria-valuenow", "292");
    await user.keyboard("{ArrowLeft}");
    expect(handle()).toHaveAttribute("aria-valuenow", "276");

    await user.keyboard("{End}{ArrowRight}");
    expect(handle()).toHaveAttribute("aria-valuenow", "400");
    await user.keyboard("{Home}{ArrowLeft}");
    expect(handle()).toHaveAttribute("aria-valuenow", "200");

    await user.keyboard("{Enter}");
    expect(handle()).toHaveAttribute("aria-valuenow", "260");
    expect(screen.getByRole("navigation").parentElement).toHaveStyle({ width: "260px" });
  });

  it("follows a drag and stops at the limit", () => {
    render(<Split />);

    fireEvent.pointerDown(handle(), { button: 0, clientX: 260, pointerId: 1 });
    fireEvent.pointerMove(handle(), { clientX: 310, pointerId: 1 });
    expect(handle()).toHaveAttribute("aria-valuenow", "310");

    fireEvent.pointerMove(handle(), { clientX: 900, pointerId: 1 });
    fireEvent.pointerUp(handle(), { pointerId: 1 });
    expect(handle()).toHaveAttribute("aria-valuenow", "400");

    fireEvent.pointerMove(handle(), { clientX: 100, pointerId: 1 });
    expect(handle()).toHaveAttribute("aria-valuenow", "400");
  });

  it("ends the drag when the browser cancels the pointer", () => {
    render(<Split />);

    fireEvent.pointerDown(handle(), { button: 0, clientX: 260, pointerId: 1 });
    fireEvent.pointerMove(handle(), { clientX: 300, pointerId: 1 });
    fireEvent.pointerCancel(handle(), { pointerId: 1 });
    fireEvent.pointerMove(handle(), { clientX: 380, pointerId: 1 });

    expect(handle()).toHaveAttribute("aria-valuenow", "300");
    expect(handle()).not.toHaveAttribute("data-dragging");
  });

  it("takes Up and Down as a slider does", async () => {
    const user = userEvent.setup();
    render(<Split />);
    await user.tab();

    await user.keyboard("{ArrowUp}");
    expect(handle()).toHaveAttribute("aria-valuenow", "276");
    await user.keyboard("{ArrowDown}{ArrowDown}");
    expect(handle()).toHaveAttribute("aria-valuenow", "244");
  });

  it("ignores a press that is not the main button", () => {
    render(<Split />);

    fireEvent.pointerDown(handle(), { button: 2, clientX: 260, pointerId: 1 });
    fireEvent.pointerMove(handle(), { clientX: 320, pointerId: 1 });

    expect(handle()).toHaveAttribute("aria-valuenow", "260");
  });

  it("restores the default on a double click", async () => {
    const user = userEvent.setup();
    render(<Split />);
    await user.tab();
    await user.keyboard("{End}");

    await user.dblClick(handle());

    expect(handle()).toHaveAttribute("aria-valuenow", "260");
  });

  it("remembers the width under its storage key", async () => {
    const user = userEvent.setup();
    const first = render(<Split storageKey="test.sidebar" />);
    await user.tab();
    await user.keyboard("{ArrowRight}");
    expect(window.localStorage.getItem("test.sidebar")).toBe("276");
    first.unmount();

    render(<Split storageKey="test.sidebar" />);
    expect(handle()).toHaveAttribute("aria-valuenow", "276");
  });

  it.each([
    ["nonsense", "260"],
    ["9000", "400"],
    ["12", "200"],
  ])("reads a saved width of %o as %o", (saved, expected) => {
    window.localStorage.setItem("test.sidebar", saved);
    render(<Split storageKey="test.sidebar" />);
    expect(handle()).toHaveAttribute("aria-valuenow", expected);
  });

  it("drops the pane and its handle when collapsed, and keeps the content mounted", () => {
    const { rerender } = render(<Split />);
    const content = screen.getByRole("main");

    rerender(<Split collapsed />);

    expect(screen.queryByRole("slider")).not.toBeInTheDocument();
    expect(screen.queryByRole("navigation")).not.toBeInTheDocument();
    expect(screen.getByRole("main")).toBe(content);
  });
});
