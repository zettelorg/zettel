import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { apiFailure, mockApi } from "@/test/api-mock";

import { ConnectToContinue } from "./connect-to-continue";
import { leaveForProvider } from "./leave";
import { authorize, methods, renderAt } from "./testing";

vi.mock("./leave");

const METHODS = "GET /api/auth/methods";
const START = "POST /api/auth/sso/{provider}/start";
const typed = { email: "ana@home.example", password: " two  spaces " };

beforeEach(() => {
  vi.mocked(leaveForProvider).mockReset();
});

const connectButton = () => screen.findByRole("button", { name: "Connect authentik to continue" });

describe("after a right password that this server does not take", () => {
  it("says why the password did not sign them in, and what connecting does", async () => {
    mockApi({ [METHODS]: () => methods({ password: "admins" }) });
    renderAt("/login", <ConnectToContinue {...typed} onLeave={vi.fn()} />);

    await connectButton();
    expect(screen.getByRole("note")).toHaveTextContent(
      /Your password is right, but on this server only admins sign in with one\./,
    );
    expect(screen.getByRole("note")).toHaveTextContent(/asks before anything is connected/);
  });

  it("starts a connection with exactly what was typed, and has it forgotten before leaving", async () => {
    const user = userEvent.setup();
    const api = mockApi({
      [METHODS]: () => methods({ password: "admins" }),
      [START]: () => ({ url: authorize }),
    });
    const forget = vi.fn(() => expect(leaveForProvider).not.toHaveBeenCalled());
    renderAt("/login", <ConnectToContinue {...typed} onLeave={forget} />);

    await user.click(await connectButton());

    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
    expect(api.calls(START)).toEqual([
      { path: { provider: "oidc" }, query: {}, body: { purpose: "password_link", ...typed } },
    ]);
    expect(forget).toHaveBeenCalledOnce();
    // For the sign-in page, if they come back without having connected it.
    expect(sessionStorage.getItem("zettel:sso-connecting")).not.toBeNull();
    // The password went to the server and nowhere else.
    expect(document.body.innerHTML).not.toContain("two  spaces");
    expect(vi.mocked(leaveForProvider).mock.calls[0]?.[0].href).toBe(authorize);
  });

  it("keeps the password where it is when the server refuses", async () => {
    const user = userEvent.setup();
    mockApi({
      [METHODS]: () => methods({ password: "admins" }),
      [START]: () => apiFailure("conflict"),
    });
    const forget = vi.fn();
    renderAt("/login", <ConnectToContinue {...typed} onLeave={forget} />);

    await user.click(await connectButton());

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "This account is already connected to authentik. Use “Continue with authentik” to sign in.",
    );
    expect(forget).not.toHaveBeenCalled();
    expect(leaveForProvider).not.toHaveBeenCalled();
  });

  it("offers nothing on a server that has no provider to connect", async () => {
    const api = mockApi({ [METHODS]: () => methods({ providers: [] }) });
    const { container } = renderAt("/login", <ConnectToContinue {...typed} onLeave={vi.fn()} />);

    await waitFor(() => expect(api.calls(METHODS)).toHaveLength(1));
    await waitFor(() => expect(container).toBeEmptyDOMElement());
  });
});
