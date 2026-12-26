import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { Button } from "./Button";
import { ConfirmDialog } from "./ConfirmDialog";

function setup(onConfirm: () => Promise<unknown>) {
  render(
    <ConfirmDialog
      trigger={<Button>Leave</Button>}
      title="Leave Family?"
      description="Someone has to invite you again to come back."
      confirmLabel="Leave workspace"
      tone="danger"
      onConfirm={onConfirm}
    />,
  );
  return userEvent.setup();
}

const dialog = () => screen.queryByRole("alertdialog", { name: "Leave Family?" });

describe("ConfirmDialog", () => {
  it("does nothing when cancelled", async () => {
    const onConfirm = vi.fn(() => Promise.resolve());
    const user = setup(onConfirm);
    await user.click(screen.getByRole("button", { name: "Leave" }));
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(dialog()).not.toBeInTheDocument());
    expect(onConfirm).not.toHaveBeenCalled();
  });

  it("stays open and busy while the action runs, takes no second click, then closes", async () => {
    let finish: () => void = vi.fn();
    const work = new Promise<void>((resolve) => (finish = resolve));
    const onConfirm = vi.fn(() => work);
    const user = setup(onConfirm);
    await user.click(screen.getByRole("button", { name: "Leave" }));
    const confirm = screen.getByRole("button", { name: /Leave workspace/ });
    await user.click(confirm);
    await user.click(confirm);
    await user.keyboard("{Escape}");
    expect(onConfirm).toHaveBeenCalledOnce();
    expect(dialog()).toBeInTheDocument();
    expect(confirm).toHaveAttribute("aria-busy", "true");

    await act(async () => {
      finish();
      await work;
    });
    await waitFor(() => expect(dialog()).not.toBeInTheDocument());
  });

  it("stays open when the action fails, to try again or cancel", async () => {
    const onConfirm = vi.fn(() => Promise.reject(new Error("offline")));
    const user = setup(onConfirm);
    await user.click(screen.getByRole("button", { name: "Leave" }));
    await user.click(screen.getByRole("button", { name: "Leave workspace" }));
    await user.click(await screen.findByRole("button", { name: "Leave workspace" }));
    expect(onConfirm).toHaveBeenCalledTimes(2);
    expect(dialog()).toBeInTheDocument();
  });

  it("can be opened by its owner instead of a trigger", async () => {
    const onOpenChange = vi.fn();
    const user = userEvent.setup();
    render(
      <ConfirmDialog
        open
        onOpenChange={onOpenChange}
        title="Leave Family?"
        description="…"
        confirmLabel="Leave workspace"
        onConfirm={() => Promise.resolve()}
      />,
    );
    await user.click(screen.getByRole("button", { name: "Leave workspace" }));
    await waitFor(() => expect(onOpenChange).toHaveBeenCalledExactlyOnceWith(false));
  });
});
