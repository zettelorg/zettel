import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { keys } from "@/api/keys";
import type { MeaningOverview } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";

import {
  aMeaningModel,
  ANOTHER,
  builtIn,
  CHOOSE,
  NOW,
  open,
  OVERVIEW,
  region,
} from "./meaning-testing";
import { aConnection, anOverview, cloud } from "./testing";

describe("the server's page about search by meaning", () => {
  it("says that nothing leaves the server as long as its own model reads", async () => {
    open(builtIn());
    const now = await region(NOW);
    expect(now).toHaveTextContent("The model of this server");
    expect(now).toHaveTextContent("Nothing leaves this server for it");
    expect(now).toHaveTextContent("It has read all pages.");
  });

  it("says where the text goes, how far it is, and why it does not answer", async () => {
    open(
      builtIn({
        model: aMeaningModel({ destination: cloud, english_alone: true }),
        reading: { state: "reading", percent: 34, one_before_answers: true },
        trouble: {
          at: testTime("2026-12-27T10:00:00Z"),
          problem: {
            why: "provider",
            failure: { why: "no_credit", said: "insufficient quota" },
          },
        },
      }),
    );
    const now = await region(NOW);
    expect(now).toHaveTextContent("bge-m3, over At home");
    expect(now).toHaveTextContent("34% of the pages are read.");
    expect(now).toHaveTextContent("the model before it still answers");
    expect(now).toHaveTextContent(
      "The text of every page in a space that is open to the assistant goes to api.example.org. So does what people say about these pages in comments, and whatever anybody searches for. That is outside of this server",
    );
    expect(now).toHaveTextContent("It hardly knows other languages than English.");
    const trouble = within(now).getByRole("note", { name: "It does not answer" });
    expect(trouble).toHaveTextContent("Add credit there");
    expect(trouble).toHaveTextContent("insufficient quota");
    expect(trouble).toHaveTextContent("the model before it answers in the others");
  });

  it("goes back to the model of this server after a question", async () => {
    const sent: unknown[] = [];
    let overview = builtIn({ model: aMeaningModel() });
    const { user, queryClient } = open(() => overview, {
      [CHOOSE]: ({ body }) => {
        sent.push(body);
        overview = builtIn({ reading: { state: "beginning" } });
        return overview;
      },
    });
    // The settings of a workspace were looked at before, and say where its text goes.
    const ofWorkspace = keys.meaning(testId("WorkspaceId", 1));
    queryClient.setQueryData(ofWorkspace, { read_by: "another_computer_untold" });
    await user.click(await screen.findByRole("button", { name: "Use the model of this server…" }));
    const question = await screen.findByRole("alertdialog");
    expect(question).toHaveTextContent("Nothing goes to 192.168.1.20:11434 any more");
    await user.click(
      within(question).getByRole("button", { name: "Use the model of this server" }),
    );
    const opened = await screen.findAllByText("The model is being opened.");
    expect(opened.length).toBeGreaterThan(0);
    // The button that opened the question is gone, and whoever uses the keyboard is where they were.
    await waitFor(() => expect(screen.getByText("The model of this server")).toHaveFocus());
    expect(sent).toEqual([{ reader: "built_in" }]);
    expect(queryClient.getQueryState(ofWorkspace)?.isInvalidated).toBe(true);
  });

  it("has nothing to try where it is turned off, or AI is", async () => {
    open(builtIn({ reading: { state: "off" } }));
    expect(await region(NOW)).toHaveTextContent("ZETTEL_MEANING is off");
    expect(screen.queryByRole("region", { name: ANOTHER })).not.toBeInTheDocument();
  });

  it("does not say that text goes out where it is turned off, whatever was chosen", async () => {
    open(builtIn({ reading: { state: "off" }, model: aMeaningModel() }));
    expect(await region(NOW)).not.toHaveTextContent("goes to");
  });

  it("announces another state, and no percentage", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    let percent = 30;
    const reading = (): MeaningOverview =>
      builtIn({ reading: { state: "reading", percent, one_before_answers: false } });
    const { api } = open(reading);
    const now = await region(NOW);
    expect(now).toHaveTextContent("30% of the pages are read");
    const said = within(now).getByRole("status").textContent;
    percent = 31;
    await act(() => vi.advanceTimersByTimeAsync(5100));
    await waitFor(() => expect(now).toHaveTextContent("31% of the pages are read"));
    expect(api.calls(OVERVIEW).length).toBeGreaterThan(1);
    for (const status of screen.getAllByRole("status")) {
      expect(status).not.toHaveTextContent("%");
    }
    expect(within(now).getByRole("status").textContent).toBe(said);
    vi.useRealTimers();
  });

  it.each([
    [true, "Search finds words only, until you choose a model below."],
    [false, "Search finds words only."],
  ])("speaks of a choice only where there is one: %j", async (others_allowed, words) => {
    open(builtIn({ reading: { state: "no_model" }, others_allowed }));
    const now = await region(NOW);
    expect(now).toHaveTextContent(words);
    expect(now.textContent.includes("below")).toBe(others_allowed);
  });

  it("says by which setting no other model is possible", async () => {
    open(builtIn({ others_allowed: false }));
    expect(await region(ANOTHER)).toHaveTextContent("ZETTEL_AI");
    expect(screen.queryByLabelText("Model")).not.toBeInTheDocument();
  });

  it("leads to the connections if there is none of the right kind", async () => {
    open(builtIn(), {
      "GET /api/admin/assistant": () =>
        anOverview({ connections: [aConnection({ provider: "claude" })] }),
    });
    const link = within(await region(ANOTHER)).getByRole("link", { name: "Assistant" });
    expect(link).toHaveAttribute("href", "/admin/assistant");
  });

  it("says that it could not be loaded", async () => {
    open(builtIn(), { [OVERVIEW]: () => apiFailure("unavailable") });
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not load the model.");
  });
});
