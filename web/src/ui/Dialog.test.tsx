import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { Button } from "./Button";
import { Dialog, DialogClose } from "./Dialog";
import { TextField } from "./TextField";

function RenameDialog({ onOpenChange }: { onOpenChange?: (open: boolean) => void }) {
  return (
    <Dialog
      title="Rename workspace"
      description="Members see the new name at once."
      trigger={<Button>Rename</Button>}
      {...(onOpenChange && { onOpenChange })}
      footer={
        <DialogClose>
          <Button>Cancel</Button>
        </DialogClose>
      }
    >
      <TextField label="Name" defaultValue="Fernhill" />
    </Dialog>
  );
}

async function openRename() {
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Rename" }));
  return { user, dialog: await screen.findByRole("dialog", { name: "Rename workspace" }) };
}

describe("Dialog", () => {
  it("opens from its trigger, named and described, with focus on the content", async () => {
    render(<RenameDialog />);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    const { dialog } = await openRename();

    expect(dialog).toHaveAccessibleDescription("Members see the new name at once.");
    await waitFor(() => {
      expect(screen.getByRole("textbox", { name: "Name" })).toHaveFocus();
    });
  });

  it("keeps focus inside while Tab and Shift+Tab go round", async () => {
    render(<RenameDialog />);
    const { user, dialog } = await openRename();
    await waitFor(() => {
      expect(screen.getByRole("textbox", { name: "Name" })).toHaveFocus();
    });

    await user.tab();
    expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
    await user.tab();
    expect(screen.getByRole("button", { name: "Close" })).toHaveFocus();
    await user.tab();
    expect(dialog.contains(document.activeElement)).toBe(true);
    expect(screen.getByRole("textbox", { name: "Name" })).toHaveFocus();

    await user.tab({ shift: true });
    expect(screen.getByRole("button", { name: "Close" })).toHaveFocus();
  });

  it("closes on Escape and gives focus back to the trigger", async () => {
    const onOpenChange = vi.fn<(open: boolean) => void>();
    render(<RenameDialog onOpenChange={onOpenChange} />);
    const { user } = await openRename();

    await user.keyboard("{Escape}");

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    expect(onOpenChange.mock.calls.map(([open]) => open)).toEqual([true, false]);
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Rename" })).toHaveFocus();
    });
  });

  it.each(["Close", "Cancel"])("closes from its %s button", async (name) => {
    render(<RenameDialog />);
    const { user } = await openRename();

    await user.click(screen.getByRole("button", { name }));

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
  });

  it("hides the page behind it from screen readers", async () => {
    render(
      <>
        <p>Behind</p>
        <RenameDialog />
      </>,
    );
    await openRename();

    expect(screen.queryByRole("button", { name: "Rename" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Rename", hidden: true })).toBeInTheDocument();
  });

  it("can be controlled without a trigger", async () => {
    function Controlled() {
      const [open, setOpen] = useState(true);
      return <Dialog title="Welcome" open={open} onOpenChange={setOpen} />;
    }
    const user = userEvent.setup();
    render(<Controlled />);
    expect(await screen.findByRole("dialog", { name: "Welcome" })).toBeInTheDocument();

    await user.keyboard("{Escape}");

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
  });
});
