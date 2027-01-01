import { act, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { AssistantPanel } from "./assistant-panel";

const lost = vi.hoisted(() => ({ times: 1 }));
vi.mock("@/lib/fetched-code", async (importActual) => ({
  ...(await importActual<object>()),
  fetched:
    <Code,>(fetch: () => Promise<Code>) =>
    () =>
      lost.times-- > 0 ? Promise.reject(new Error("the connection is lost")) : fetch(),
}));
vi.mock("@/features/assistant", () => ({
  Assistant: ({ open }: { open: boolean }) => <p>{open ? "asks" : "waits"}</p>,
}));

const panel = (open: boolean, onClose = vi.fn()) => (
  <AssistantPanel here={null} open={open} onClose={onClose} />
);

it("is fetched once more when somebody opens it again", async () => {
  // When it is opened, and when it is closed by that.
  lost.times = 2;
  const onClose = vi.fn();
  const { rerender } = render(panel(true, onClose));
  await vi.waitFor(() => expect(onClose).toHaveBeenCalledOnce());
  expect(screen.queryByText("asks")).not.toBeInTheDocument();
  rerender(panel(false, onClose));
  await vi.waitFor(() => expect(lost.times).toBe(0));
  rerender(panel(true, onClose));
  expect(await screen.findByText("asks")).toBeInTheDocument();
});

it("is fetched once more when the connection is back", async () => {
  lost.times = 1;
  const onClose = vi.fn();
  render(panel(false, onClose));
  await vi.waitFor(() => expect(lost.times).toBe(0));
  act(() => void window.dispatchEvent(new Event("online")));
  expect(await screen.findByText("waits")).toBeInTheDocument();
  expect(onClose).not.toHaveBeenCalled();
});
