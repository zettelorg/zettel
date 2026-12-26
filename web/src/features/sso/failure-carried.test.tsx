import { screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { mockApi } from "@/test/api-mock";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

import { methods } from "./testing";

/** Ana is signed in, and comes back from the provider to the address the server sends a failure to. */
function comeBack(address: string) {
  const api = mockApi({
    "GET /api/session": () => signedIn(),
    "GET /api/auth/methods": () => methods(),
  });
  return { api, ...renderApp(address) };
}

/** A toast holds its text twice: on the screen, and once more for screen readers. */
const toast = async (text: string | RegExp) => {
  const [shown] = await screen.findAllByText(text);
  if (shown === undefined) throw new Error("no toast");
  return shown;
};

describe("a failed sign-in of somebody who is still signed in", () => {
  it("is told where they land, because the sign-in page sends them on", async () => {
    const { api, router } = comeBack(
      "/login?sso=not_fresh&next=%2Fw%2Ffamily%2Fsettings%2Fgeneral",
    );

    await waitFor(() => expect(router.state.location.pathname).toBe("/w/family/settings/general"));
    expect(await toast("Signing in again did not work")).toBeVisible();
    expect(
      await toast(
        /This step needs proof that it is you, and authentik did not ask you to sign in again\./,
      ),
    ).toBeVisible();
    // The provider's name is what the page had asked for already, not a second request.
    expect(api.calls("GET /api/auth/methods").length).toBeLessThanOrEqual(1);
    // The word has done its work, and is gone from the address.
    expect(router.state.location.href).not.toContain("sso");
  });

  it("is told in general words for a word nobody knows, which is not shown", async () => {
    const { router } = comeBack("/login?sso=%3Cimg%20src%3Dx%3E");

    await waitFor(() => expect(router.state.location.pathname).toBe("/w/family"));
    expect(await toast(/did not work, and this page cannot say why/)).toBeVisible();
    expect(document.body).not.toHaveTextContent("img");
    expect(document.querySelector("img")).toBeNull();
  });

  it("says nothing when nothing failed", async () => {
    const { router } = comeBack("/login");

    await waitFor(() => expect(router.state.location.pathname).toBe("/w/family"));
    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(screen.queryByText("Signing in again did not work")).not.toBeInTheDocument();
  });
});
