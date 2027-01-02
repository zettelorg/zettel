import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { MeaningModel, MeaningOverview, MeaningTrial } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

import { durationWords, foundWords, readNumbers, unfitWords } from "./meaning-words";
import { aConnection, aModel, anOverview, cloud, home } from "./testing";

const OVERVIEW = "GET /api/admin/meaning";
const TRY = "POST /api/admin/meaning/trial";
const CHOOSE = "PUT /api/admin/meaning";

const atHome = aConnection({ name: "At home", destination: home });

const aMeaningModel = (changes: Partial<MeaningModel> = {}): MeaningModel => ({
  connection_id: testId("AiConnectionId", 1),
  connection_name: "At home",
  model: "bge-m3",
  destination: home,
  numbers: 1024,
  before_question: "",
  before_page: "",
  english_alone: false,
  ...changes,
});

const builtIn = (changes: Partial<MeaningOverview> = {}): MeaningOverview => ({
  reading: { state: "ready" },
  model: null,
  trouble: null,
  others_allowed: true,
  trial: { state: "never" },
  ...changes,
});

const found = {
  right: 24,
  answered: 31,
  wrong: 2,
  unanswered: 26,
  wrong_in_others: 1,
  unanswered_in_others: 14,
};

const fit = (changes: Partial<Extract<MeaningTrial, { state: "fit" }>> = {}): MeaningTrial => ({
  state: "fit",
  id: testId("MeaningTrialId", 5),
  model: aMeaningModel(),
  found,
  built_in_found: { ...found, right: 14, wrong: 0, wrong_in_others: 0 },
  prefixes_unknown: false,
  minutes: 190,
  ...changes,
});

function open(overview: MeaningOverview | (() => MeaningOverview), handlers: MockHandlers = {}) {
  const api = mockApi({
    "GET /api/session": () => signedIn({ instance_role: "admin" }),
    "GET /api/admin/assistant": () => anOverview({ connections: [atHome] }),
    [OVERVIEW]: typeof overview === "function" ? overview : () => overview,
    ...handlers,
  });
  return { api, user: userEvent.setup(), ...renderApp("/admin/meaning") };
}

const region = (name: string) => screen.findByRole("region", { name });
const NOW = "Which model reads the pages";
const ANOTHER = "Try another model";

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
  });

  it("goes back to the model of this server after a question", async () => {
    const sent: unknown[] = [];
    let overview = builtIn({ model: aMeaningModel() });
    const { user } = open(() => overview, {
      [CHOOSE]: ({ body }) => {
        sent.push(body);
        overview = builtIn({ reading: { state: "beginning" } });
        return overview;
      },
    });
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

describe("trying another model", () => {
  it("sends what was entered, and no more", async () => {
    const sent: unknown[] = [];
    let overview = builtIn();
    const { user } = open(() => overview, {
      [TRY]: ({ body }) => {
        sent.push(body);
        const { connection_id, model } = body;
        overview = builtIn({ trial: { state: "running", connection_id, model } });
        return overview;
      },
    });
    const form = await region(ANOTHER);
    expect(form).toHaveTextContent("nothing of yours");
    expect(within(form).getByRole("button", { name: "Try it" })).toBeDisabled();
    await user.type(within(form).getByRole("combobox", { name: "Model" }), " bge-m3 ");
    await user.click(within(form).getByRole("button", { name: "Try it" }));
    expect(await screen.findByText(/Trying bge-m3 with made-up pages/)).toBeVisible();
    expect(sent).toEqual([{ connection_id: atHome.id, model: "bge-m3" }]);
  });

  it("does not take a count of numbers for another one", async () => {
    const { user } = open(builtIn());
    const form = await region(ANOTHER);
    await user.type(within(form).getByRole("combobox", { name: "Model" }), "own");
    await user.click(within(form).getByText("More"));
    await user.type(within(form).getByLabelText("How many numbers it gives for a text"), "many");
    expect(form).toHaveTextContent("Enter a whole number from 32 to 4,096, or nothing.");
    expect(within(form).getByRole("button", { name: "Try it" })).toBeDisabled();
  });

  it("sends the words in front as they are, with the space at their end", async () => {
    const sent: unknown[] = [];
    const { user } = open(builtIn(), {
      [TRY]: ({ body }) => {
        sent.push(body);
        return builtIn();
      },
    });
    const form = await region(ANOTHER);
    await user.type(within(form).getByRole("combobox", { name: "Model" }), "own");
    await user.click(within(form).getByText("More"));
    await user.type(within(form).getByLabelText("How many numbers it gives for a text"), "1,024");
    await user.type(within(form).getByLabelText("In front of every question"), "query: ");
    await user.type(within(form).getByLabelText("In front of every piece of a page"), "text: ");
    await user.click(within(form).getByRole("button", { name: "Try it" }));
    await waitFor(() => expect(sent).toHaveLength(1));
    expect(sent[0]).toEqual({
      connection_id: atHome.id,
      model: "own",
      numbers: 1024,
      before_question: "query: ",
      before_page: "text: ",
    });
  });

  it("offers the models that the connection has", async () => {
    open(builtIn(), {
      "GET /api/admin/assistant": () =>
        anOverview({
          connections: [
            {
              ...atHome,
              check: {
                state: "done",
                at: testTime("2026-12-27T10:00:00Z"),
                list: { result: "listed", models: [aModel("bge-m3"), aModel("large")] },
                model: null,
              },
            },
          ],
        }),
    });
    const { container } = { container: await region(ANOTHER) };
    const names = [...container.querySelectorAll("datalist option")];
    expect(names.map((option) => option.getAttribute("value"))).toEqual(["bge-m3", "large"]);
  });

  it("says in sentences what it found, and how long this server takes", async () => {
    open(builtIn({ trial: fit({ prefixes_unknown: true }) }));
    const result = await region(ANOTHER);
    for (const words of [
      "For 24 of 31 questions it found the page that answers them. The model of this server finds 14.",
      "For 2 of 26 questions that no page answers, it showed one all the same. The model of this server does so for 0.",
      "In other languages than English it showed wrong pages for 1 of 14 questions.",
      "To read the pages of this server takes it about 3 hours.",
    ]) {
      expect(result).toHaveTextContent(words);
    }
    const unknown = within(result).getByRole("note", { name: "Nobody here knows this model" });
    expect(unknown).toHaveTextContent("enter them under More");
  });

  it("warns about other languages where the trial has seen it", async () => {
    open(builtIn({ trial: fit({ found: { ...found, wrong_in_others: 11 } }) }));
    const note = await screen.findByRole("note", {
      name: "It hardly knows other languages than English",
    });
    expect(note).toHaveTextContent("take another model");
    expect(screen.getByText(/showed wrong pages for 11 of 14 questions/)).toBeVisible();
  });

  it("sends no page before somebody has read where the text goes, and said yes", async () => {
    const sent: unknown[] = [];
    let overview = builtIn({ trial: fit({ model: aMeaningModel({ destination: cloud }) }) });
    const { user } = open(() => overview, {
      [CHOOSE]: ({ body }) => {
        sent.push(body);
        overview = builtIn({ model: aMeaningModel({ destination: cloud }) });
        return overview;
      },
    });
    await user.click(await screen.findByRole("button", { name: "Use this model…" }));
    const question = await screen.findByRole("alertdialog", {
      name: "Send the text of the pages to api.example.org?",
    });
    for (const words of [
      "the text of every page goes to api.example.org, in every workspace of this server",
      "what people say about the pages in comments, and whatever anybody searches for",
      "whoever runs it gets the text",
      "Nobody else is asked",
      "closed to the assistant stay out",
      // The one more sentence for an address outside.
      "What was sent stays with whoever runs it",
    ]) {
      expect(question).toHaveTextContent(words);
    }
    expect(sent).toEqual([]);
    await user.click(within(question).getByRole("button", { name: "Send the text there" }));
    await waitFor(() => expect(sent).toHaveLength(1));
    expect(sent[0]).toEqual({
      reader: "tried",
      trial_id: testId("MeaningTrialId", 5),
      origin: cloud.origin,
    });
  });

  it("does not say of a machine at home that the text stays with somebody", async () => {
    const { user } = open(builtIn({ trial: fit() }));
    await user.click(await screen.findByRole("button", { name: "Use this model…" }));
    const question = await screen.findByRole("alertdialog");
    expect(question).toHaveTextContent("in the network of this server");
    expect(question).not.toHaveTextContent("What was sent stays with");
  });

  it("says why a model is of no use, and offers it to nobody", async () => {
    open(
      builtIn({
        trial: {
          state: "unfit",
          connection_id: atHome.id,
          model: "large",
          reason: { why: "too_few_right", right: 4, of: 31 },
        },
      }),
    );
    const note = await screen.findByRole("note", { name: "large cannot be used for this" });
    expect(note).toHaveTextContent("only 4 of 31 questions");
    expect(screen.queryByRole("button", { name: "Use this model…" })).not.toBeInTheDocument();
  });
});

describe("the words", () => {
  it.each([
    ["", undefined],
    [" ", undefined],
    ["1024", 1024],
    ["1,024", 1024],
    ["1.024", 1024],
    ["1 024", 1024],
    ["31", null],
    ["4097", null],
    ["many", null],
    [",", null],
  ])("read %j as %j numbers", (typed, count) => {
    expect(readNumbers(typed)).toBe(count);
  });

  it("say of other languages how many wrong pages there were", () => {
    const words = (wrong_in_others: number) => foundWords({ ...found, wrong_in_others }, found)[2];
    expect(words(0)).toBe(
      "In other languages than English it showed no wrong pages (of 14 questions).",
    );
    expect(words(11)).toBe(
      "In other languages than English it showed wrong pages for 11 of 14 questions.",
    );
  });

  it.each([
    [1, "about a minute"],
    [45, "about 45 minutes"],
    [190, "about 3 hours"],
    [60 * 72, "about 3 days"],
  ])("%d minutes are %s", (minutes, words) => {
    expect(durationWords(minutes)).toBe(words);
  });

  it.each([
    [{ why: "numbers", numbers: 7 }, "7 numbers"],
    [{ why: "reads_too_little" }, "leaves out the end"],
    [{ why: "tells_nothing_apart" }, "no nearer"],
    [{ why: "problem", problem: { why: "key_unreadable" } }, "ZETTEL_SECRET_KEY"],
    [{ why: "problem", problem: { why: "no_address" } }, "is none"],
    [{ why: "problem", problem: { why: "other_model" } }, "Another model answers"],
    [{ why: "problem", problem: { why: "other_numbers", numbers: 9 } }, "9 numbers"],
  ] as const)("explain %o", (reason, words) => {
    expect(unfitWords(reason)).toContain(words);
  });
});
