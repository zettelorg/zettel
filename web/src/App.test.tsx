import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { App } from "./App";
import type { ApiErrorBody, Health, Info } from "./api/types";

type Routes = Record<string, () => Response>;

function json(body: ApiErrorBody | Health | Info, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function stubFetch(routes: Routes) {
  const fetchMock = vi.fn((input: RequestInfo | URL) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    const handler = routes[url];
    return Promise.resolve(
      handler
        ? handler()
        : json({ code: "not_found", message: `no such API route: ${url}`, field: null }, 404),
    );
  });
  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

function renderApp() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <App />
    </QueryClientProvider>,
  );
}

describe("App", () => {
  it("renders name, version and a healthy badge once loaded", async () => {
    const info: Info = { name: "zettel", version: "1.2.3" };
    const health: Health = { status: "ok" };
    const fetchMock = stubFetch({
      "/api/info": () => json(info),
      "/api/health": () => json(health),
    });

    renderApp();

    expect(screen.getByTestId("info-loading")).toBeInTheDocument();
    expect(await screen.findByRole("heading", { name: "zettel" })).toBeInTheDocument();
    expect(screen.getByText("v1.2.3")).toBeInTheDocument();
    expect(await screen.findByRole("status", { name: "health: ok" })).toBeInTheDocument();
    expect(fetchMock).toHaveBeenCalledWith("/api/info", expect.anything());
    expect(fetchMock).toHaveBeenCalledWith("/api/health", expect.anything());
  });

  it("shows a degraded badge when the database is down", async () => {
    const info: Info = { name: "zettel", version: "1.2.3" };
    const health: Health = { status: "degraded" };
    stubFetch({
      "/api/info": () => json(info),
      "/api/health": () => json(health),
    });

    renderApp();

    expect(await screen.findByRole("status", { name: "health: degraded" })).toBeInTheDocument();
  });

  it("shows an error state when the API is unreachable", async () => {
    stubFetch({
      "/api/info": () =>
        json({ code: "internal", message: "internal server error", field: null }, 500),
      "/api/health": () => new Response("upstream down", { status: 503 }),
    });

    renderApp();

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Could not reach the API.");
    expect(alert).toHaveTextContent("GET /api/info failed: 500 internal: internal server error");
    expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
    expect(await screen.findByRole("status", { name: "health: unreachable" })).toBeInTheDocument();
  });
});
