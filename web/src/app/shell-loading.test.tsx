import { screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { writeStored } from "@/lib/storage";
import { mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { aPerson, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { passwordOnly } from "@/test/sign-in";

/** How often each piece of code was asked for. A module is loaded once, so these only grow. */
const asked = vi.hoisted(() => ({ times: 0, entrance: 0 }));
vi.mock("./shell", async (load) => {
  asked.times += 1;
  return load();
});
vi.mock("@/features/auth", async (load) => {
  asked.entrance += 1;
  return load();
});

// In this order: once loaded, the code is there for the rest of the file.
describe("the code of the shell", () => {
  it("is not asked for by a browser that belongs to nobody, which gets the entrance early instead", async () => {
    const answer = deferred();
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": async () => {
        await answer.promise;
        return { state: "anonymous" };
      },
    });
    renderApp("/");
    // The pages before the app, next to the question of who is signed in and not after it.
    await waitFor(() => expect(asked.entrance).toBe(1));
    expect(screen.queryByRole("main")).not.toBeInTheDocument();

    answer.resolve();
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
