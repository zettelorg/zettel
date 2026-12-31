import { QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { apiFailure, mockApi } from "@/test/api-mock";
import { FLOW, pictures } from "@/test/diagrams";
import { frames, lastFrame, ready } from "@/test/frames";
import { testId } from "@/test/ids";
import { whenTestEnds } from "@/test/rest";

import { hrefOf, isVisit, visitOf } from "./address";
import { Reading } from "./page";
import { pageQuery, visitorClient } from "./queries";
import { below, costs, open, photo, plan, ref, S, secret, shared } from "./testing";

describe("the address of a public link", () => {
  it("is the visitor's for everything under /shared/", () => {
    expect(isVisit(`/shared/${secret}`)).toBe(true);
    expect(isVisit("/shared/")).toBe(true);
    expect(isVisit("/w/family")).toBe(false);
    expect(isVisit("/sharedness")).toBe(false);
  });

  it.each([
    [`/shared/${secret}`, { is: "page", secret, page: null }],
    [`/shared/${secret}/`, { is: "page", secret, page: null }],
    [`/shared/${secret}/${costs}`, { is: "page", secret, page: costs }],
    [`/shared/${secret}/costs`, { is: "no_page", secret }],
    [`/shared/${secret}/${costs}/more`, { is: "no_page", secret }],
    // Whatever has not the form of a secret is never sent to the server.
    ["/shared/", { is: "no_link" }],
    ["/shared/abc", { is: "no_link" }],
    [`/shared/${"AB".repeat(32)}`, { is: "no_link" }],
    [`/shared/${"ab".repeat(32)}0`, { is: "no_link" }],
    ["/w/family", { is: "no_link" }],
  ])("%s", (pathname, visit) => {
    expect(visitOf(pathname)).toEqual(visit);
  });

  it("is that of the link itself for the page it was made for", () => {
    expect(hrefOf(secret, null)).toBe(`/shared/${secret}`);
    expect(hrefOf(secret, costs)).toBe(`/shared/${secret}/${costs}`);
  });
});

describe("a page of a public link", () => {
  it("shows the page that the link was made for, the pages below it, and what this is", async () => {
    const api = mockApi({
      [`GET ${S}`]: () => shared(),
      [`GET ${S}/pages/{page_id}/below`]: () => ({ items: [ref(costs, "Costs")], next: null }),
    });
    open(`/shared/${secret}`);
    expect(await screen.findByRole("heading", { level: 1, name: "Plan" })).toBeInTheDocument();
    expect(screen.getByText("We leave at nine")).toBeInTheDocument();
    const inside = await screen.findByRole("navigation", { name: "Pages inside" });
    expect(within(inside).getByRole("link", { name: "Costs" })).toHaveAttribute(
      "href",
      `/shared/${secret}/${costs}`,
    );
    expect(screen.getByText("Public page")).toBeInTheDocument();
    // Whose words these are comes before any of them.
    const whose = screen.getByText(
      "Somebody shared this page by a link. They wrote it, not this site.",
    );
    const heading = screen.getByRole("heading", { level: 1 });
    expect(whose.compareDocumentPosition(heading)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    expect(screen.getByRole("contentinfo")).toHaveTextContent(
      "Anybody who has its address can read it, without an account.",
    );
    // Read, and nothing else: there is nothing to type into, and nothing of the app around it.
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(api.calls(`GET ${S}`)).toHaveLength(1);
  });

  it("names the window after the page and never after the address, and keeps search engines away", async () => {
    mockApi({ [`GET ${S}`]: () => shared({ shows: "page" }) });
    open(`/shared/${secret}`);
    await screen.findByRole("heading", { name: "Plan" });
    await waitFor(() => {
      expect(document.title).toBe("Plan · Zettel");
    });
    expect(document.querySelector('meta[name="robots"]')).toHaveAttribute(
      "content",
      "noindex, nofollow",
    );
  });

  it("keeps nothing in the browser", async () => {
    mockApi({ [`GET ${S}`]: () => shared({ shows: "page" }) });
    open(`/shared/${secret}`);
    await screen.findByRole("heading", { name: "Plan" });
    expect(window.localStorage).toHaveLength(0);
    expect(window.sessionStorage).toHaveLength(0);
    expect(document.cookie).toBe("");
  });

  it("asks for the pages below only where the link shows them", async () => {
    // A request without a handler fails the test: none is made for the pages below.
    mockApi({ [`GET ${S}`]: () => shared({ shows: "page" }) });
    open(`/shared/${secret}`);
    await screen.findByRole("heading", { name: "Plan" });
    expect(screen.queryByRole("navigation", { name: "Pages inside" })).not.toBeInTheDocument();
  });

  it("goes on to a page below without loading anew, and back up by the pages above it", async () => {
    const user = userEvent.setup();
    const api = mockApi({
      [`GET ${S}`]: () => shared(),
      [`GET ${S}/pages/{page_id}`]: () => below(),
      [`GET ${S}/pages/{page_id}/below`]: ({ path }) => ({
        items: path.page_id === plan ? [ref(costs, "Costs")] : [],
        next: null,
      }),
    });
    open(`/shared/${secret}`);
    await user.click(await screen.findByRole("link", { name: "Costs" }));
    const title = await screen.findByRole("heading", { level: 1, name: "Costs" });
    expect(window.location.pathname).toBe(`/shared/${secret}/${costs}`);
    // Whoever followed the link is told where they are now.
    expect(title).toHaveFocus();
    expect(api.calls(`GET ${S}/pages/{page_id}`).map(({ path }) => path)).toEqual([
      { secret, page_id: costs },
    ]);

    const above = screen.getByRole("navigation", { name: "Pages above this one" });
    // The bar keeps the name of the page for whoever scrolls: the heading says it to a reader.
    const named = screen.getAllByText("Costs");
    expect(named.map((one) => one.getAttribute("aria-hidden"))).toEqual(["true", null]);
    // The first page of a link is at the address of the link.
    expect(within(above).getByRole("link", { name: "Plan" })).toHaveAttribute(
      "href",
      `/shared/${secret}`,
    );
    await user.click(within(above).getByRole("link", { name: "Plan" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Plan" })).toBeInTheDocument();
    // It was read a moment ago: opening the link is counted once.
    expect(api.calls(`GET ${S}`)).toHaveLength(1);
  });

  it("asks by the link alone once, and for the same page by its id from then on", async () => {
    const api = mockApi({
      [`GET ${S}`]: () => shared(),
      [`GET ${S}/pages/{page_id}`]: () => shared(),
    });
    const client = visitorClient();
    whenTestEnds(() => {
      client.clear();
    });
    await client.query({ ...pageQuery(client, secret, null), staleTime: 0 });
    await client.query({ ...pageQuery(client, secret, null), staleTime: 0 });
    expect(api.calls(`GET ${S}`)).toHaveLength(1);
    expect(api.calls(`GET ${S}/pages/{page_id}`).map(({ path }) => path)).toEqual([
      { secret, page_id: plan },
    ]);
  });

  it("draws what the text links to only as far as the link shows it", async () => {
    mockApi({
      [`GET ${S}`]: () =>
        shared({
          shows: "page",
          blocks: [
            {
              indent: 0,
              content: {
                type: "paragraph",
                text: [
                  { type: "page_link", page_id: costs },
                  { type: "page_link", page_id: null },
                  { type: "mention", person: 0 },
                  { type: "mention", person: null },
                ],
              },
            },
            {
              indent: 0,
              content: {
                type: "image",
                file_id: photo,
                alt: "The garden",
                width: null,
                align: "start",
              },
            },
            {
              indent: 0,
              content: {
                type: "image",
                file_id: testId("FileId", 2),
                alt: "",
                width: null,
                align: "start",
              },
            },
          ],
          linked: [ref(costs, "Costs")],
          people: ["Ben"],
          files: [{ id: photo, name: "garden.png", kind: "image", size_bytes: 10 }],
        }),
    });
    open(`/shared/${secret}`);
    expect(await screen.findByRole("link", { name: /Costs/ })).toHaveAttribute(
      "href",
      `/shared/${secret}/${costs}`,
    );
    expect(screen.getByText("a page that is not shared here")).toBeInTheDocument();
    expect(screen.getByText("Ben")).toBeInTheDocument();
    expect(screen.getByText("somebody")).toBeInTheDocument();
    // A picture comes from this server, by the link, and from nowhere else.
    expect(screen.getByRole("img", { name: "The garden" })).toHaveAttribute(
      "src",
      `/api/shared/${secret}/pages/${plan}/files/${photo}?disposition=inline`,
    );
    // A file that did not come with the page is not asked for.
    expect(screen.getByText("This picture is not here")).toBeInTheDocument();
  });

  // What its writer sees: `diagram.test.tsx` and `html.test.tsx` say the rest.
  it("shows a diagram as its picture and an HTML block in its frame, neither as its source", async () => {
    const html = '<b id="made">bold</b><script>run()</script><a href="https://example.org">out</a>';
    mockApi({
      [`GET ${S}`]: () =>
        shared({
          shows: "page",
          blocks: [
            {
              indent: 0,
              content: { type: "code", language: "mermaid", long_lines: "scroll", text: FLOW },
            },
            { indent: 0, content: { type: "html", height: null, text: html } },
          ],
        }),
    });
    const { container } = open(`/shared/${secret}`);
    await waitFor(() => expect(pictures()).toHaveLength(1));
    await waitFor(() => expect(frames()).toHaveLength(1));
    expect(container.querySelector("pre")).toBeNull();
    expect(container).not.toHaveTextContent("bold");
    // The picture is an image, and the frame is the empty page of this server, which is handed the
    // source. Nothing that either source names is an element of this page.
    expect(pictures()[0]?.querySelector("img")?.src).toMatch(/^data:image\/svg\+xml;/);
    expect(lastFrame()).toHaveAttribute("src", "/sandbox/still");
    expect(ready(lastFrame())).toEqual([[{ html }, "*"]]);
    expect(container.querySelector("article")?.querySelector("#made, script, a")).toBeNull();
  });

  it("shows a preview from what came with the page, a link without one as its line, and asks for nothing more", async () => {
    const found = { title: "A trip", description: null, host: "www.example.org", picture: photo };
    const video = "https://vimeo.com/76979871";
    const watch = {
      type: "text" as const,
      text: "Watch it",
      marks: [{ type: "link" as const, href: video }],
    };
    // A request that this does not answer fails the test: a visitor starts no fetch, of anything.
    mockApi({
      [`GET ${S}`]: () =>
        shared({
          shows: "page",
          blocks: [
            {
              indent: 0,
              content: { type: "link_preview", href: "https://example.org/trip", shown: found },
            },
            { indent: 0, content: { type: "paragraph", text: [watch] } },
          ],
        }),
    });
    const { container } = open(`/shared/${secret}`);
    const card = await screen.findByRole("link", { name: /A trip/ });
    expect(card).toHaveAttribute("href", "https://example.org/trip");
    expect(card).toHaveAttribute("rel", "noopener noreferrer nofollow");
    // The picture is not among the files of the page, and is fetched by the link all the same.
    expect(card.querySelector("img")?.getAttribute("src")).toBe(
      `/api/shared/${secret}/pages/${plan}/files/${photo}?disposition=inline`,
    );
    expect(screen.getByRole("link", { name: /Watch it/ })).toHaveAttribute("href", video);
    expect(container.querySelector("iframe")).toBeNull();
  });

  it("says that a page without a title has none, and that an empty one is empty", async () => {
    mockApi({ [`GET ${S}`]: () => shared({ page: ref(plan, ""), shows: "page", blocks: [] }) });
    open(`/shared/${secret}`);
    expect(await screen.findByRole("heading", { level: 1, name: "Untitled" })).toBeInTheDocument();
    expect(screen.getByText("Nothing is written on this page.")).toBeInTheDocument();
  });
});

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

describe("a public link that does not work", () => {
  const GONE = "This link does not work any more";

  it("shows one page for a link that has ended and for an address that never was one", async () => {
    mockApi({ [`GET ${S}`]: () => apiFailure("link_invalid") });
    const ended = open(`/shared/${secret}`);
    expect(await screen.findByRole("heading", { name: GONE })).toBeInTheDocument();
    const said = ended.container.innerHTML;
    expect(document.title).toBe("Zettel");
    ended.unmount();

    // The server is not asked about what cannot be a link: no handler answers here.
    mockApi({});
    const never = open("/shared/not-a-link");
    expect(screen.getByRole("heading", { name: GONE })).toBeInTheDocument();
    expect(never.container.innerHTML).toBe(said);
  });

  it("takes the page away when the link ends while it is read", async () => {
    const api = mockApi({ [`GET ${S}`]: () => shared({ shows: "page" }) });
    const client = visitorClient();
    whenTestEnds(() => {
      client.clear();
    });
    render(
      <QueryClientProvider client={client}>
        <Reading secret={secret} page={null} arrived={false} />
      </QueryClientProvider>,
    );
    await screen.findByText("We leave at nine");
    api.mock({ [`GET ${S}/pages/{page_id}`]: () => apiFailure("link_invalid") });
    await client.invalidateQueries();
    expect(await screen.findByRole("heading", { name: GONE })).toBeInTheDocument();
    expect(screen.queryByText("We leave at nine")).not.toBeInTheDocument();
  });

  it("offers the way to the page that was shared where the link shows no page", async () => {
    mockApi({ [`GET ${S}/pages/{page_id}`]: () => apiFailure("not_found") });
    open(`/shared/${secret}/${costs}`);
    expect(
      await screen.findByRole("heading", { name: "This page is not shared" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Go to the page that was shared" })).toHaveAttribute(
      "href",
      `/shared/${secret}`,
    );
  });

  it("says so for an address with something after the link that is no page, and asks nothing", () => {
    mockApi({});
    open(`/shared/${secret}/costs`);
    expect(screen.getByRole("heading", { name: "This page is not shared" })).toBeInTheDocument();
  });

  it("lets the visitor try again when the server could not answer", async () => {
    const user = userEvent.setup();
    const api = mockApi({ [`GET ${S}`]: () => apiFailure("rate_limited") });
    const client = visitorClient();
    client.setDefaultOptions({ queries: { retry: false } });
    whenTestEnds(() => {
      client.clear();
    });
    render(
      <QueryClientProvider client={client}>
        <Reading secret={secret} page={null} arrived={false} />
      </QueryClientProvider>,
    );
    expect(
      await screen.findByRole("heading", { name: "This page could not be loaded" }),
    ).toBeInTheDocument();
    api.mock({ [`GET ${S}`]: () => shared({ shows: "page" }) });
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Plan" })).toBeInTheDocument();
  });
});
