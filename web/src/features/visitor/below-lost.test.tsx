import { screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { mockApi } from "@/test/api-mock";

import { open, S, secret, shared } from "./testing";

vi.mock("./below", () => {
  throw new Error("The file did not come");
});

it("a visitor is told that there is more when what lists the pages inside cannot be fetched, and can try again", async () => {
  mockApi({ [`GET ${S}`]: () => shared({ shows: "page_and_below", blocks: [] }) });
  open(`/shared/${secret}`);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "The pages inside could not be loaded.",
  );
  expect(screen.getByRole("button", { name: "Try again" })).toBeVisible();
  // Nobody knows yet that the page is empty.
  expect(screen.queryByText("Nothing is written on this page.")).not.toBeInTheDocument();
});
