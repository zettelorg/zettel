import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { Button } from "./Button";
import { ContextMenu } from "./ContextMenu";
import { Menu, MenuCheckboxItem, MenuGroup, MenuItem, MenuSeparator, MenuSub } from "./Menu";

interface Handlers {
  onRename?: () => void;
  onCopy?: () => void;
  onMove?: () => void;
}

function Items({ onRename, onCopy, onMove }: Handlers) {
  const [wide, setWide] = useState(false);
  return (
    <>
      <MenuItem shortcut="F2" onClick={onRename}>
        Rename
      </MenuItem>
      <MenuItem>Duplicate</MenuItem>
      <MenuItem disabled onClick={onCopy}>
        Copy link
      </MenuItem>
      <MenuSub label="Move to">
        <MenuItem onClick={onMove}>Engineering</MenuItem>
        <MenuItem>Handbook</MenuItem>
      </MenuSub>
      <MenuSeparator />
      <MenuGroup label="View">
        <MenuCheckboxItem checked={wide} onCheckedChange={setWide}>
          Full width
        </MenuCheckboxItem>
      </MenuGroup>
      <MenuItem tone="danger">Trash</MenuItem>
    </>
  );
}

function PageMenu(handlers: Handlers) {
  return (
    <Menu trigger={<Button>Page actions</Button>}>
      <Items {...handlers} />
    </Menu>
  );
}

async function openMenu() {
  const user = userEvent.setup();
  await user.tab();
  await user.keyboard("{Enter}");
  await screen.findByRole("menu");
  return user;
}

function item(name: string) {
  return screen.getByRole("menuitem", { name });
}

async function expectActive(name: string) {
  await waitFor(() => {
    expect(item(name)).toHaveFocus();
  });
}

describe("Menu", () => {
  it("opens from the keyboard with the first item active", async () => {
    render(<PageMenu />);
    await openMenu();

    expect(screen.getByRole("button", { name: "Page actions" })).toHaveAttribute(
      "aria-expanded",
      "true",
    );
    await expectActive("Rename");
  });

  it("moves with the arrow keys, Home and End", async () => {
    render(<PageMenu />);
    const user = await openMenu();
    await expectActive("Rename");

    await user.keyboard("{ArrowDown}");
    await expectActive("Duplicate");
    await user.keyboard("{End}");
    await expectActive("Trash");
    await user.keyboard("{Home}");
    await expectActive("Rename");
    await user.keyboard("{ArrowUp}");
    await expectActive("Trash");
  });

  it.each([
    ["d", "Duplicate"],
    ["tr", "Trash"],
    ["m", "Move to"],
  ])("jumps to an item when %o is typed", async (typed, name) => {
    render(<PageMenu />);
    const user = await openMenu();
    await expectActive("Rename");

    await user.keyboard(typed);

    await expectActive(name);
  });

  it("runs an item on Enter, closes, and gives focus back to the trigger", async () => {
    const onRename = vi.fn();
    render(<PageMenu onRename={onRename} />);
    const user = await openMenu();
    await expectActive("Rename");

    await user.keyboard("{Enter}");

    expect(onRename).toHaveBeenCalledOnce();
    await waitFor(() => {
      expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    });
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Page actions" })).toHaveFocus();
    });
  });

  it("does not run a disabled item", async () => {
    const onCopy = vi.fn();
    render(<PageMenu onCopy={onCopy} />);
    const user = await openMenu();

    expect(item("Copy link")).toHaveAttribute("aria-disabled", "true");
    await user.click(item("Copy link"));

    expect(onCopy).not.toHaveBeenCalled();
    expect(screen.getByRole("menu")).toBeInTheDocument();
  });

  it("closes on Escape without running anything", async () => {
    const onRename = vi.fn();
    render(<PageMenu onRename={onRename} />);
    const user = await openMenu();

    await user.keyboard("{Escape}");

    await waitFor(() => {
      expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    });
    expect(onRename).not.toHaveBeenCalled();
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Page actions" })).toHaveFocus();
    });
  });

  it("opens a submenu with the right arrow and leaves it with the left", async () => {
    const onMove = vi.fn();
    render(<PageMenu onMove={onMove} />);
    const user = await openMenu();
    await user.keyboard("m");
    await expectActive("Move to");

    await user.keyboard("{ArrowRight}");
    await expectActive("Engineering");
    expect(screen.getAllByRole("menu")).toHaveLength(2);

    await user.keyboard("{ArrowLeft}");
    await expectActive("Move to");
    await waitFor(() => {
      expect(screen.getAllByRole("menu")).toHaveLength(1);
    });

    await user.keyboard("{ArrowRight}");
    await expectActive("Engineering");
    await user.keyboard("{Enter}");
    expect(onMove).toHaveBeenCalledOnce();
    await waitFor(() => {
      expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    });
  });

  it("toggles a checkbox item and stays open", async () => {
    render(<PageMenu />);
    const user = await openMenu();
    const full = screen.getByRole("menuitemcheckbox", { name: "Full width" });
    expect(full).toHaveAttribute("aria-checked", "false");

    await user.click(full);

    expect(full).toHaveAttribute("aria-checked", "true");
    expect(screen.getByRole("menu")).toBeInTheDocument();
  });

  it("leaves the shortcut out of the item's name", async () => {
    render(<PageMenu />);
    await openMenu();
    expect(item("Rename")).toHaveTextContent("RenameF2");
  });
});

describe("ContextMenu", () => {
  it("opens at the pointer on a right click and runs an item", async () => {
    const onRename = vi.fn();
    render(<ContextMenu menu={<Items onRename={onRename} />}>Release checklist</ContextMenu>);
    const user = userEvent.setup();
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();

    fireEvent.contextMenu(screen.getByText("Release checklist"));
    await screen.findByRole("menu");
    await user.click(item("Rename"));

    expect(onRename).toHaveBeenCalledOnce();
    await waitFor(() => {
      expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    });
  });

  it("closes on Escape", async () => {
    render(<ContextMenu menu={<Items />}>Release checklist</ContextMenu>);
    const user = userEvent.setup();
    fireEvent.contextMenu(screen.getByText("Release checklist"));
    await screen.findByRole("menu");

    await user.keyboard("{Escape}");

    await waitFor(() => {
      expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    });
  });
});
