import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";

import { mockApi } from "@/test/api-mock";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

import { signInPrompt } from "./sign-in-prompt";

vi.mock("@/features/auth", () => {
  throw new Error("Failed to fetch dynamically imported module: /assets/auth-old.js");
});

it("leads an admin to the address that has a password form on every server", async () => {
  mockApi({ "GET /api/session": () => signedIn({ instance_role: "admin" }) });
  renderApp("/w/family");
  await screen.findByRole("heading", { name: "Family" });
  act(() => signInPrompt.open());
  expect(await screen.findByRole("link", { name: /sign in/i })).toHaveAttribute(
    "href",
    "/login?next=%2Fw%2Ffamily&password",
  );
  act(() => signInPrompt.close());
});

it("keeps the page when the dialog's code is gone from the server, and still shows the way in", async () => {
  mockApi({ "GET /api/session": () => signedIn() });
  renderApp("/w/family");
  const heading = await screen.findByRole("heading", { name: "Family" });

  act(() => signInPrompt.open());

  expect(await screen.findByRole("alert")).toHaveTextContent(/session has ended/i);
  const link = screen.getByRole("link", { name: /sign in/i });
  expect(link).toHaveAttribute("href", "/login?next=%2Fw%2Ffamily");
  // In a tab of its own, so that what was typed here is not lost.
  expect(link).toHaveAttribute("target", "_blank");
  expect(heading).toBeInTheDocument();

  await userEvent.setup().click(screen.getByRole("button", { name: "Close" }));
  await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
  expect(heading).toBeInTheDocument();
});
