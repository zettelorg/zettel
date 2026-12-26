import { screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { Page } from "@/api/types";

import { addressOf, editing, open, P, plan, roadmap, serve, titleField } from "../testing";

const rocket: Page = { ...plan, node: { ...plan.node, icon: "🚀" } };

describe("the icon of a page", () => {
  it("is chosen from the emoji, shown at once in the head and in the sidebar, and sent", async () => {
    // jsdom paints nothing, so every emoji counts as one this device draws.
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
    const served = editing(plan, serve({ pages: [roadmap, plan] }));
    const { user } = await open(addressOf(plan.node), served);
    await titleField();
    await user.click(screen.getByRole("button", { name: "Add icon" }));
    // Also the first time, when the picker's code arrives after its popup has opened.
    await waitFor(async () =>
      expect(await screen.findByRole("searchbox", { name: "Search emoji" })).toHaveFocus(),
    );
    // Searching, and choosing with the keyboard, need a browser that lays the list out
    // (e2e/page.spec.ts). The first row is drawn here too.
    const first = await screen.findByRole("gridcell", { name: "Grinning face" });
    // ARIA counts from one, and a screen reader takes a zero for a mistake.
    expect(first).toHaveAttribute("aria-colindex", "1");
    expect(first.closest('[role="row"]')).not.toHaveAttribute("aria-rowindex");
    await user.click(first);
    expect(await screen.findByRole("button", { name: "Change icon, 😀" })).toBeInTheDocument();
    expect(screen.getByRole("treeitem", { name: "Plan" })).toHaveTextContent("😀");
    await waitFor(() => expect(served.sent).toEqual([{ edit: "set_icon", icon: "😀" }]));
    expect(screen.queryByRole("searchbox", { name: "Search emoji" })).not.toBeInTheDocument();
  });

  it("is taken away again from the same place", async () => {
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
    const served = editing(plan, serve({ pages: [roadmap, rocket] }));
    const { user } = await open(addressOf(plan.node), served);
    await titleField();
    await user.click(screen.getByRole("button", { name: "Change icon, 🚀" }));
    await user.click(await screen.findByRole("button", { name: "Remove" }));
    expect(await screen.findByRole("button", { name: "Add icon" })).toBeInTheDocument();
    await waitFor(() => expect(served.sent).toEqual([{ edit: "clear_icon" }]));
  });

  it("is put back when no answer comes about the new one, which may have been taken", async () => {
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
    const served = serve({ pages: [roadmap, rocket] });
    served.api.mock({
      [`PATCH ${P}`]: () => {
        throw new TypeError("Failed to fetch");
      },
    });
    const { user } = await open(addressOf(plan.node), served);
    await titleField();
    await user.click(screen.getByRole("button", { name: "Change icon, 🚀" }));
    await user.click(await screen.findByRole("button", { name: "Remove" }));
    // Nobody knows whether the server has it: that is said, and not that it failed.
    expect(
      (await screen.findAllByText(/We don't know if this went through/)).length,
    ).toBeGreaterThan(0);
    expect(await screen.findByRole("button", { name: "Change icon, 🚀" })).toBeInTheDocument();
  });

  it("is shown to a reader, who cannot change it", async () => {
    const readable: Page = { ...rocket, node: { ...rocket.node, level: "view" } };
    await open(addressOf(plan.node), serve({ pages: [roadmap, readable] }));
    await screen.findByRole("heading", { level: 1, name: "Plan" });
    expect(screen.getByRole("main")).toHaveTextContent("🚀");
    expect(screen.queryByRole("button", { name: /icon/i })).not.toBeInTheDocument();
  });
});
