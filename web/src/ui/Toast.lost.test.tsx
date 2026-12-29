import { act, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { allFetched } from "@/lib/fetched-code";

import { showToast, Toaster } from "./Toast";

// The file that draws the toasts may not arrive: the network is gone, or the server was upgraded
// and has another one. The page stays as it is, and the next toast asks for the file again.
it("keeps a toast whose code could not be fetched, and shows it when the next one fetches it", async () => {
  vi.doMock("./Toasts", () => {
    throw new Error("the file is gone");
  });
  render(<Toaster />);
  act(() => {
    showToast({ title: "Could not save", tone: "danger", timeout: 0 });
  });
  await allFetched();
  expect(screen.queryByText("Could not save")).not.toBeInTheDocument();

  vi.doUnmock("./Toasts");
  act(() => {
    showToast({ title: "Link copied", timeout: 0 });
  });

  expect(await screen.findByText("Link copied")).toBeInTheDocument();
  expect(screen.getByRole("alert")).toHaveTextContent("Could not save");
});
