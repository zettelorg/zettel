import { QueryClientProvider } from "@tanstack/react-query";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { apiFailure, mockApi } from "@/test/api-mock";
import { whenTestEnds } from "@/test/rest";

import { Reading } from "./page";
import { visitorClient } from "./queries";
import { costs, open, plan, ref, S, secret, shared } from "./testing";

describe("a database behind a public link", () => {
  const empty = () => shared({ page: ref(plan, "Tasks"), blocks: [] });

  it("lists its rows, and does not say above them that nothing is there", async () => {
    mockApi({
      [`GET ${S}`]: empty,
      [`GET ${S}/pages/{page_id}/below`]: () => ({ items: [ref(costs, "Costs")], next: null }),
    });
    open(`/shared/${secret}`);
    expect(await screen.findByRole("link", { name: "Costs" })).toBeInTheDocument();
    expect(screen.queryByText("Nothing is written on this page.")).toBeNull();
  });

  it("says when its rows could not be loaded, and lets the visitor try again", async () => {
    const user = userEvent.setup();
    const client = visitorClient();
    client.setDefaultOptions({ queries: { retry: false } });
    whenTestEnds(() => client.clear());
    const ROWS = `GET ${S}/pages/{page_id}/below` as const;
    const api = mockApi({ [`GET ${S}`]: empty, [ROWS]: () => apiFailure("rate_limited") });
    render(
      <QueryClientProvider client={client}>
        <Reading secret={secret} page={null} arrived={false} />
      </QueryClientProvider>,
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The pages inside could not be loaded.",
    );
    api.mock({ [ROWS]: () => ({ items: [ref(costs, "Costs")], next: null }) });
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("link", { name: "Costs" })).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("is empty like any page when there are none", async () => {
    mockApi({
      [`GET ${S}`]: empty,
      [`GET ${S}/pages/{page_id}/below`]: () => ({ items: [], next: null }),
    });
    open(`/shared/${secret}`);
    expect(await screen.findByText("Nothing is written on this page.")).toBeInTheDocument();
  });
});
