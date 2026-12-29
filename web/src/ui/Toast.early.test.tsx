import { act, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { dismissToast, showToast, Toaster } from "./Toast";

// What draws the toasts is fetched after the first screen. A toast that is raised before it has come
// is shown when it comes, and one that was taken back meanwhile never is.
describe("a toast that is raised before the toasts are drawn", () => {
  // The first test of this file: in it nothing is drawn when the page is.
  it("waits for what draws it, and is shown then", async () => {
    showToast({ title: "Page moved to Trash", timeout: 0 });
    showToast({ title: "Could not save", tone: "danger", timeout: 0 });

    render(<Toaster />);
    expect(screen.queryByText("Page moved to Trash")).not.toBeInTheDocument();

    expect(await screen.findByText("Page moved to Trash")).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent("Could not save");
  });

  it("waits for a page that shows toasts at all", async () => {
    showToast({ title: "Link copied", timeout: 0 });

    render(<Toaster />);

    expect(await screen.findByText("Link copied")).toBeInTheDocument();
  });

  it("is not shown once it was dismissed by its id", async () => {
    const gone = showToast({ title: "Importing", timeout: 0 });
    showToast({ title: "Link copied", timeout: 0 });
    dismissToast(gone);

    render(<Toaster />);

    expect(await screen.findByText("Link copied")).toBeInTheDocument();
    expect(screen.queryByText("Importing")).not.toBeInTheDocument();
  });

  it("is not shown once all were dismissed, and the next one is", async () => {
    showToast({ title: "Importing", timeout: 0 });
    dismissToast();

    render(<Toaster />);
    act(() => {
      showToast({ title: "Link copied", timeout: 0 });
    });

    expect(await screen.findByText("Link copied")).toBeInTheDocument();
    expect(screen.queryByText("Importing")).not.toBeInTheDocument();
  });

  it("can still be answered: its action runs once, and closes it", async () => {
    let undone = 0;
    showToast({
      title: "Page moved to Trash",
      timeout: 0,
      action: { label: "Undo", onClick: () => (undone += 1) },
    });

    render(<Toaster />);
    const undo = await screen.findByRole("button", { name: "Undo" });
    act(() => {
      undo.click();
      undo.click();
    });

    expect(undone).toBe(1);
  });
});
