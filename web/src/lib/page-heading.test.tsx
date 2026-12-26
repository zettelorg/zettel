import {
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it } from "vitest";

import { PageHeading } from "./page-heading";

/** A screen whose content, heading and all, is drawn anew whenever the button is pressed. */
function Screen() {
  const [drawn, setDrawn] = useState(0);
  return (
    <>
      <div key={drawn}>
        <PageHeading title="Not found" />
      </div>
      <button type="button" onClick={() => setDrawn(drawn + 1)}>
        Draw again
      </button>
    </>
  );
}

async function show() {
  const root = createRootRoute({ component: Screen });
  const router = createRouter({
    routeTree: root,
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  render(<RouterProvider router={router} />);
  return screen.findByRole("heading", { level: 1, name: "Not found" });
}

describe("the heading of a screen that is drawn anew in place", () => {
  it("keeps the focus it had: what is around it may start again, as after a navigation has come to rest", async () => {
    const first = await show();
    act(() => first.focus());
    fireEvent.click(screen.getByRole("button", { name: "Draw again" }));
    const second = screen.getByRole("heading", { level: 1, name: "Not found" });
    expect(second).not.toBe(first);
    expect(second).toHaveFocus();
  });

  it("takes no focus that it did not have", async () => {
    await show();
    const button = screen.getByRole("button", { name: "Draw again" });
    act(() => button.focus());
    fireEvent.click(button);
    expect(button).toHaveFocus();
    // Nor when the focus was nowhere: on the first page of a visit it stays put.
    act(() => button.blur());
    fireEvent.click(button);
    expect(document.body).toHaveFocus();
  });
});
