import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { testId, testTime } from "@/test/ids";

import {
  aFit,
  aMeaningModel,
  ANOTHER,
  atHome,
  builtIn,
  CHOOSE,
  fit,
  found,
  open,
  region,
  TRY,
} from "./meaning-testing";
import { aModel, anOverview, cloud, home } from "./testing";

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
    open(builtIn({ trial: fit({ words: "tried" }) }));
    const result = await region(ANOTHER);
    for (const words of [
      "For 24 of 31 questions it found the page that answers them. The model of this server finds 14.",
      "For 2 of 26 questions that no page answers, it showed one all the same. The model of this server does so for 0.",
      "In other languages than English it showed wrong pages for 1 of 14 questions.",
      "It gives 1,024 numbers for a text. One search compares all pages of this server, and has room for about 14,000.",
      "To read the pages of this server takes it about 3 hours.",
    ]) {
      expect(result).toHaveTextContent(words);
    }
    const unknown = within(result).getByRole("note", { name: "Nobody here knows this model" });
    expect(unknown).toHaveTextContent("It found the most without any.");
    expect(unknown).toHaveTextContent("enter that under More");
  });

  it("says which words in front it took for a model that nobody knows", async () => {
    const model = aMeaningModel({ before_question: "query: ", before_page: "passage: " });
    open(builtIn({ trial: fit({ words: "tried", model }) }));
    const unknown = await screen.findByRole("note", { name: "Nobody here knows this model" });
    expect(unknown).toHaveTextContent(
      "It found the most with “query: ” in front of a question and “passage: ” in front of a page.",
    );
  });

  it("offers fewer numbers where all pages are compared only with those", async () => {
    const sent: unknown[] = [];
    const overview = builtIn({
      trial: fit(
        {
          model: aMeaningModel({ numbers: 4096 }),
          pages_compared: 3_700,
          compares_all: false,
        },
        aFit({ id: testId("MeaningTrialId", 6) }),
      ),
    });
    const { user } = open(overview, {
      [CHOOSE]: ({ body }) => {
        sent.push(body);
        return overview;
      },
    });
    const result = await region(ANOTHER);
    expect(result).toHaveTextContent(
      "It gives 4,096 numbers for a text. One search then compares about 3,700 pages",
    );
    expect(result).toHaveTextContent("With 1,024 numbers for a text");
    expect(result).toHaveTextContent("has room for about 14,000");
    expect(screen.getByRole("button", { name: "Use it with 4,096 numbers…" })).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Use it with 1,024 numbers…" }));
    const question = await screen.findByRole("alertdialog");
    await user.click(within(question).getByRole("button", { name: "Send the text there" }));
    await waitFor(() => expect(sent).toHaveLength(1));
    expect(sent[0]).toEqual({
      reader: "tried",
      trial_id: testId("MeaningTrialId", 6),
      origin: home.origin,
    });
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
