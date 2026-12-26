import { screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { writeStored } from "@/lib/storage";
import { mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { aPerson, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

/** How often the code of the shell was asked for. A module is loaded once, so it only grows. */
const asked = vi.hoisted(() => ({ times: 0 }));
vi.mock("./shell", async (load) => {
  asked.times += 1;
  return load();
});

// In this order: once loaded, the code is there for the rest of the file.
describe("the code of the shell", () => {
  it("is not asked for by a browser that belongs to nobody", async () => {
    mockApi({ "GET /api/session": () => ({ state: "anonymous" }) });
    renderApp("/");
    await screen.findByRole("heading", { name: "Sign in" });
    expect(asked.times).toBe(0);
  });

  it("is asked for next to the question of who is signed in, not after the answer", async () => {
    const answer = deferred();
    const api = mockApi({
      "GET /api/session": async () => {
        await answer.promise;
        return signedIn();
      },
    });
    // What a sign-in leaves behind in this browser.
    writeStored("person", aPerson().user_id);
    renderApp("/w/family");

    await waitFor(() => expect(asked.times).toBe(1));
    expect(api.calls("GET /api/session")).toHaveLength(1);
    expect(screen.queryByRole("main")).not.toBeInTheDocument();

    answer.resolve();
    expect(await screen.findByRole("heading", { name: "Family" })).toBeInTheDocument();
  });
});
