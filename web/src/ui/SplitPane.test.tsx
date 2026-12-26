import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { readStored, writeStored } from "../lib/storage";
import { SplitPane } from "./SplitPane";

const saved = (key: string) => readStored(key);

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
  it("makes the pane a landmark that holds its handle, when the pane is given a name", () => {
    render(
      <SplitPane pane="Tree" paneLabel="Pages">
        <main>Page</main>
      </SplitPane>,
    );
    const pane = screen.getByRole("complementary", { name: "Pages" });
    expect(pane).toHaveTextContent("Tree");
    expect(pane).toContainElement(handle());
    expect(screen.getByRole("main")).not.toContainElement(handle());
  });

  it("is no landmark without a name", () => {
    render(<Split />);
    expect(screen.queryByRole("complementary")).not.toBeInTheDocument();
    expect(handle()).toBeInTheDocument();
  });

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
    // Under the prefix that sign-out erases.
    expect(window.localStorage.getItem("zettel:test.sidebar")).toBe("276");
    first.unmount();

    render(<Split storageKey="test.sidebar" />);
    expect(handle()).toHaveAttribute("aria-valuenow", "276");
  });

  it.each([
    ["nonsense", "260"],
    ["9000", "400"],
    ["12", "200"],
  ])("reads a saved width of %o as %o", (stored, expected) => {
    writeStored("test.sidebar", stored);
    render(<Split storageKey="test.sidebar" />);
    expect(handle()).toHaveAttribute("aria-valuenow", expected);
  });

  it("saves only what the user did: nothing on mount, and a drag when it ends", () => {
    render(<Split storageKey="test.sidebar" />);
    expect(saved("test.sidebar")).toBeNull();

    fireEvent.pointerDown(handle(), { button: 0, clientX: 260, pointerId: 1 });
    fireEvent.pointerMove(handle(), { clientX: 300, pointerId: 1 });
    expect(saved("test.sidebar")).toBeNull();

    fireEvent.pointerUp(handle(), { pointerId: 1 });
    expect(saved("test.sidebar")).toBe("300");
  });

  it("saves where the drag ended when the last move and the release arrive together", () => {
    writeStored("test.sidebar", "230");
    render(<Split storageKey="test.sidebar" />);
    fireEvent.pointerDown(handle(), { button: 0, clientX: 230, pointerId: 1 });

    // One batch: the release is handled before the move has been rendered.
    act(() => {
      fireEvent.pointerMove(handle(), { clientX: 330, pointerId: 1 });
      fireEvent.pointerUp(handle(), { pointerId: 1 });
    });

    expect(saved("test.sidebar")).toBe("330");
    expect(handle()).toHaveAttribute("aria-valuenow", "330");
  });

  it("saves the width it had when a press ends without a move", () => {
    writeStored("test.sidebar", "230");
    render(<Split storageKey="test.sidebar" />);

    fireEvent.pointerDown(handle(), { button: 0, clientX: 230, pointerId: 1 });
    fireEvent.pointerUp(handle(), { pointerId: 1 });

    expect(saved("test.sidebar")).toBe("230");
  });

  it("saves a reset by double click", async () => {
    const user = userEvent.setup();
    writeStored("test.sidebar", "320");
    render(<Split storageKey="test.sidebar" />);

    await user.dblClick(handle());

    expect(saved("test.sidebar")).toBe("260");
  });

  it("reads the other key's width when the key changes, and overwrites neither", () => {
    writeStored("test.work", "300");
    writeStored("test.home", "220");
    const { rerender } = render(<Split storageKey="test.work" />);
    expect(handle()).toHaveAttribute("aria-valuenow", "300");

    rerender(<Split storageKey="test.home" />);

    expect(handle()).toHaveAttribute("aria-valuenow", "220");
    expect(saved("test.work")).toBe("300");
    expect(saved("test.home")).toBe("220");

    rerender(<Split storageKey="test.new" />);
    expect(handle()).toHaveAttribute("aria-valuenow", "260");
    expect(saved("test.new")).toBeNull();
  });

  it("ends a drag when it collapses under the pointer", () => {
    const { container, rerender } = render(<Split />);
    fireEvent.pointerDown(handle(), { button: 0, clientX: 260, pointerId: 1 });
    fireEvent.pointerMove(handle(), { clientX: 300, pointerId: 1 });
    expect(container.firstChild).toHaveClass("select-none");

    rerender(<Split collapsed />);
    expect(container.firstChild).not.toHaveClass("select-none");

    rerender(<Split />);
    expect(handle()).not.toHaveAttribute("data-dragging");
    fireEvent.pointerMove(handle(), { clientX: 380, pointerId: 1 });
    expect(handle()).toHaveAttribute("aria-valuenow", "300");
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
