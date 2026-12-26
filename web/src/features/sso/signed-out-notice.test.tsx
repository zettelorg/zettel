import { screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";

import { SignedOutNotice } from "./signed-out-notice";
import { aProvider, methods, renderAt } from "./testing";

const METHODS = "GET /api/auth/methods";

/** Draws the notice, and waits until the server has said what it offers. */
async function drawn(answer: NonNullable<MockHandlers[typeof METHODS]>) {
  const api = mockApi({ [METHODS]: answer });
  const view = renderAt("/login?signed_out=true", <SignedOutNotice />);
  await waitFor(() => expect(api.calls(METHODS)).toHaveLength(1));
  await waitFor(() => expect(view.container.querySelector("[aria-busy]")).toBeNull());
  return view;
}

describe("after signing out of Zettel", () => {
  it("says plainly who gets in next while the provider still knows the person, and links to its sign-out page", async () => {
    await drawn(() => methods());

    const notice = await screen.findByRole("note");
    expect(notice).toHaveTextContent(/This browser may still be signed in to authentik\./);
    expect(notice).toHaveTextContent(
      /whoever presses its button here next is signed in as you, without a password/,
    );
    const link = screen.getByRole("link", { name: "Sign out of authentik too" });
    expect(link).toHaveAttribute(
      "href",
      "https://sso.example.org/application/o/zettel/end-session/",
    );
    // Nothing about this page goes along to the other site.
    expect(link).toHaveAttribute("rel", "noreferrer");
  });

  it.each([
    ["the provider has no page for it, or was not reached yet", null],
    ["the address is not one a browser may be sent to", "javascript:alert(1)"],
    ["the address would cross the network in the clear", "http://sso.example.org/end-session/"],
  ])("says it without a link, and where to sign out, when %s", async (_why, address) => {
    await drawn(() => methods({ providers: [aProvider({ sign_out_url: address })] }));
    const notice = await screen.findByRole("note");
    expect(notice).toHaveTextContent(/whoever presses its button here next is signed in as you/);
    expect(notice).toHaveTextContent(/Sign out on authentik's own page as well\./);
    expect(screen.queryByRole("link")).not.toBeInTheDocument();
  });

  it("says nothing on a server without a provider, or one that cannot say", async () => {
    const none = await drawn(() => methods({ providers: [] }));
    expect(none.container).toBeEmptyDOMElement();
    none.unmount();

    const failed = await drawn(() => apiFailure("internal"));
    expect(failed.container).toBeEmptyDOMElement();
  });
});
