import { waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { PageEdit } from "@/api/types";
import { apiFailure } from "@/test/api-mock";

import { addressOf, edited, open, P, plan, serve, titleField } from "./testing";

/** Stores a title, loses its answer, and lets somebody rename the page before it is asked for. */
function serveLost(renamedTo: string | null) {
  const served = serve();
  const sent: string[] = [];
  served.api.mock({
    [`PATCH ${P}`]: ({ body }) => {
      const title = body.edit === "set_title" ? body.title : "";
      sent.push(title);
      if (sent.length > 1) return apiFailure("internal");
      const theirs: PageEdit = { edit: "set_title", title: renamedTo ?? title };
      served.change(edited(served.now(plan), theirs));
      return apiFailure("already_done");
    },
  });
  return { served, sent };
}

describe("a title that was saved, and whose answer got lost", () => {
  it("is saved when it is the title still", async () => {
    const { served, sent } = serveLost(null);
    const { user } = await open(addressOf(plan.node), served);
    await user.type(await titleField(), " B{Enter}");
    await waitFor(() => expect(served.api.calls(`GET ${P}`).length).toBeGreaterThan(1));
    expect(await titleField()).toHaveValue("Plan B");
    expect(document.body).not.toHaveTextContent("Somebody");
    expect(sent).toEqual(["Plan B"]);
  });

  it("is not sent over the one that somebody has given the page since", async () => {
    const { served, sent } = serveLost("Ben's better title");
    const { user, findByRole } = await open(addressOf(plan.node), served);
    await user.type(await titleField(), " B{Enter}");
    // As for a title that came too late: both are there, and the person says which.
    expect(await findByRole("button", { name: "Use theirs" })).toBeInTheDocument();
    await user.click(document.body);
    expect(served.now(plan).node.title).toBe("Ben's better title");
    expect(sent).toEqual(["Plan B"]);
    expect(document.body).not.toHaveTextContent("Your title replaced another one");
  });
});
