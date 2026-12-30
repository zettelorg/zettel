import { describe, expect, it } from "vitest";

import { ApiError, behaviourOf, errorBehaviour, errorMessage } from "./errors";

const refused = (code: "bad_request" | "not_found" | "internal", message = "no") =>
  new ApiError(400, "GET / failed", { code, message, field: null, made: null });

describe("errorBehaviour", () => {
  it("says what each code does", () => {
    expect(errorBehaviour).toEqual({
      bad_request: "inline",
      unauthenticated: "sign_in",
      invalid_credentials: "inline",
      forbidden: "toast",
      reauthenticate: "sign_in",
      password_sign_in_off: "inline",
      cross_origin: "toast",
      workspaces_by_admins: "inline",
      workspaces_not_let_in: "inline",
      not_found: "page",
      unknown_route: "page",
      method_not_allowed: "toast",
      conflict: "toast",
      already_done: "inline",
      email_taken: "inline",
      slug_taken: "inline",
      workspace_limit: "inline",
      last_owner: "toast",
      last_admin: "toast",
      last_full_access: "inline",
      inherited_access_is_wider: "inline",
      access_would_change: "inline",
      would_be_public: "inline",
      page_trashed: "toast",
      title_changed: "inline",
      value_changed: "inline",
      too_many_pages: "toast",
      parent_trashed: "inline",
      page_damaged: "page",
      body_changed: "inline",
      import_running: "inline",
      not_your_import: "inline",
      link_invalid: "inline",
      payload_too_large: "toast",
      quota_exceeded: "toast",
      search_too_broad: "inline",
      rate_limited: "inline",
      page_busy: "toast",
      still_fetching: "toast",
      internal: "toast",
      outcome_unknown: "toast",
      unavailable: "toast",
    });
  });
});

describe("behaviourOf", () => {
  it("follows the table for an error the server explained", () => {
    expect(behaviourOf(refused("bad_request"))).toBe("inline");
    expect(behaviourOf(refused("not_found"))).toBe("page");
  });

  it("shows a toast for anything else: a proxy's page, a lost connection, a bug", () => {
    expect(behaviourOf(new ApiError(502, "GET / failed"))).toBe("toast");
    expect(behaviourOf(new TypeError("Failed to fetch"))).toBe("toast");
  });
});

describe("errorMessage", () => {
  it("is the server's own sentence", () => {
    expect(errorMessage(refused("bad_request", "the name is too long"))).toBe(
      "The name is too long",
    );
  });

  it("does not say to try again when the change may be saved", () => {
    const body = { code: "outcome_unknown", message: "no", field: null, made: null } as const;
    expect(errorMessage(new ApiError(504, "POST /api/x failed", body))).toBe(
      "This took too long, and may be saved or not. Look before you try again.",
    );
  });

  it("does not show internals", () => {
    expect(errorMessage(refused("internal", "internal server error"))).toBe(
      "Something went wrong on the server. Try again.",
    );
    expect(errorMessage(new ApiError(502, "GET /api/x failed: 502 Bad Gateway"))).toBe(
      "Something went wrong on the server. Try again.",
    );
    expect(errorMessage(new TypeError("Failed to fetch"))).toBe(
      "Could not reach the server. Check your connection and try again.",
    );
    expect(errorMessage(new Error("x is undefined"))).toBe("Something went wrong. Try again.");
  });
});
