import { act, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { parseText } from "@/api/boundary";
import type { Inline, LastGoodBody } from "@/api/types";
import { prefetchBody } from "@/editor";
import { testTime } from "@/test/ids";
import { workspace_id } from "@/test/sharing";
import { textSockets } from "@/test/socket-mock";

import { addressOf, endText, open, P, roadmap, serve, type Served } from "./testing";

const RECOVERY = `GET ${P}/recovery`;

/** The server's word for a body that it cannot read. */
const UNREADABLE = 4410;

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

const callout = () => screen.queryByText("The text of this page cannot be read");

/** Waits until the app has asked for the text so often, and returns the last connection. */
async function asked(served: Served, times: number) {
  return waitFor(() => {
    const sockets = textSockets(served.sockets);
    const last = sockets.at(-1);
    if (last === undefined || sockets.length !== times) {
      throw new Error(`${sockets.length} sockets for the text, not ${times}`);
    }
    return last;
  });
}

describe("a page whose text the server cannot read", () => {
  it("offers its last readable version once its socket has said so, and not before", async () => {
    const served = serve({ more: { [RECOVERY]: lastGood } });
    await open(addressOf(roadmap), served);
    await asked(served, 1);
    // The text is being waited for. The code of the editor is fetched for the first time here, which
    // takes a moment.
    await screen.findByRole("status", { name: "Loading the text" }, { timeout: 5000 });
    expect(screen.queryByRole("heading", { name: "Recover this page" })).not.toBeInTheDocument();
    expect(served.api.calls(RECOVERY)).toHaveLength(0);
    expect(await endText(served, UNREADABLE, callout)).toBeInTheDocument();
    expect(
      await screen.findByRole("heading", { level: 2, name: "Recover this page" }),
    ).toBeInTheDocument();
    const preview = await screen.findByRole("group", { name: /^The page as it was on/ });
    expect(preview).toHaveTextContent("Rain on Monday.");
  });

  it("asks again, and offers the same, when the server said so before the page was shown", async () => {
    const served = serve({ more: { [RECOVERY]: lastGood } });
    // Somebody points at a link to the page: its text is asked for ahead of its screen.
    prefetchBody(workspace_id, roadmap.id);
    const ahead = await asked(served, 1);
    act(() => {
      ahead.accept();
      ahead.drop(UNREADABLE);
    });
    await open(addressOf(roadmap), served);
    // Nobody saw that end. The screen starts anew, and waits for what the server says to it.
    const again = await asked(served, 2);
    await screen.findByRole("status", { name: "Loading the text" }, { timeout: 5000 });
    expect(callout()).not.toBeInTheDocument();
    // Nor is it offered to recover the page and then taken back.
    expect(served.api.calls(RECOVERY)).toHaveLength(0);
    act(() => {
      again.accept();
      again.drop(UNREADABLE);
    });
    expect(await screen.findByText("The text of this page cannot be read")).toBeInTheDocument();
    expect(
      await screen.findByRole("heading", { level: 2, name: "Recover this page" }),
    ).toBeInTheDocument();
    expect(textSockets(served.sockets)).toHaveLength(2);
  });

  it("offers nothing of the kind on a page whose socket closed for another reason", async () => {
    const served = serve();
    await open(addressOf(roadmap), served);
    await asked(served, 1);
    await screen.findByRole("status", { name: "Loading the text" }, { timeout: 5000 });
    // The page is full: it has stopped, and its text can be read.
    const stopped = () => screen.queryByText("This page has stopped saving");
    expect(await endText(served, 4400, stopped)).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Recover this page" })).not.toBeInTheDocument();
    expect(served.api.calls(RECOVERY)).toHaveLength(0);
  });
});
