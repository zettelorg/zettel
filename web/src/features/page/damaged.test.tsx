import { act, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { parseText } from "@/api/boundary";
import type { Inline, LastGoodBody } from "@/api/types";
import { testTime } from "@/test/ids";

import { addressOf, open, P, roadmap, serve } from "./testing";

const RECOVERY = `GET ${P}/recovery`;

function lastGood(): LastGoodBody {
  const version = parseText("PageVersion", "a".repeat(48));
  if (version === null) throw new Error("no such point");
  const text: Inline[] = [{ type: "text", text: "Rain on Monday.", marks: [] }];
  return {
    version,
    at: testTime("2026-12-25T14:02:00Z"),
    blocks: [{ id: null, indent: 0, content: { type: "paragraph", text } }],
  };
}

describe("a page whose text the server cannot read", () => {
  it("offers its last readable version once its socket has said so, and not before", async () => {
    const served = serve({ more: { [RECOVERY]: lastGood } });
    await open(addressOf(roadmap.node), served);
    const text = await waitFor(() => {
      const found = served.sockets.find(({ url }) => !url.endsWith("/events"));
      if (found === undefined) throw new Error("no socket for the text yet");
      return found;
    });
    // The text is being waited for: the page listens to its socket by now. The code of the
    // editor is fetched for the first time here, which takes a moment.
    await screen.findByRole("status", { name: "Loading the text" }, { timeout: 5000 });
    expect(screen.queryByRole("heading", { name: "Recover this page" })).not.toBeInTheDocument();
    expect(served.api.calls(RECOVERY)).toHaveLength(0);
    act(() => {
      text.accept();
      // The server's word for a body that it cannot read.
      text.drop(4410);
    });
    expect(await screen.findByText("The text of this page cannot be read")).toBeInTheDocument();
    expect(
      await screen.findByRole("heading", { level: 2, name: "Recover this page" }),
    ).toBeInTheDocument();
    const preview = await screen.findByRole("group", { name: /^The page as it was on/ });
    expect(preview).toHaveTextContent("Rain on Monday.");
  });

  it("offers nothing of the kind on a page whose socket closed for another reason", async () => {
    const served = serve();
    await open(addressOf(roadmap.node), served);
    const text = await waitFor(() => {
      const found = served.sockets.find(({ url }) => !url.endsWith("/events"));
      if (found === undefined) throw new Error("no socket for the text yet");
      return found;
    });
    await screen.findByRole("status", { name: "Loading the text" }, { timeout: 5000 });
    act(() => {
      text.accept();
      // The page is full: it has stopped, and its text can be read.
      text.drop(4400);
    });
    expect(await screen.findByText("This page has stopped saving")).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Recover this page" })).not.toBeInTheDocument();
    expect(served.api.calls(RECOVERY)).toHaveLength(0);
  });
});
