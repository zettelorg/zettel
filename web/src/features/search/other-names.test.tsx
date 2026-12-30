import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { ChangePage } from "@/api/types";
import { runErasers } from "@/lib/erasers";
import { apiFailure, mockApi } from "@/test/api-mock";
import { aNode } from "@/test/pages";
import { aWorkspace } from "@/test/people";
import { aPage, P } from "@/test/workspace";
import { settle } from "@/test/rest";
import { UiProvider } from "@/ui";

import { refusalOf, tidy } from "./other-names";
import { OtherNames } from "./OtherNames";

vi.mock(import("@/app/session"), async (original) => ({
  ...(await original()),
  useWorkspace: () => aWorkspace(),
}));

const EDIT = `PATCH ${P}/{page_id}`;
const leave = aNode(1, { title: "Annual leave", other_names: ["Time off"], level: "edit" });

describe("whether a name can be added", () => {
  it.each<[string, string | null]>([
    ["Vacation", null],
    ["", "Type a name first."],
    ["   ", "Type a name first."],
    ["annual LEAVE", "That is the title already."],
    ["time off", "The page has that name already."],
    ["x".repeat(201), "A name can have 200 characters at most."],
  ])("%o: %o", (typed, expected) => {
    expect(refusalOf(typed, leave.other_names, leave.title)).toBe(expected);
  });

  it("is not once the page has ten", () => {
    const ten = Array.from({ length: 10 }, (_, at) => `Name ${at}`);
    expect(refusalOf("One more", ten, "Title")).toBe(
      "A page can have 10 other names. Remove one first.",
    );
  });

  it("is kept on one line, without space around it", () => {
    expect(tidy("  paid \n time   off ")).toBe("paid time off");
  });
});

describe("the other names of a page", () => {
  function shown(page = leave) {
    const sent: ChangePage[] = [];
    const api = mockApi({
      [EDIT]: ({ body }) => {
        sent.push(body);
        return aPage(page);
      },
    });
    render(
      <QueryClientProvider client={new QueryClient()}>
        <UiProvider>
          <OtherNames page={page} />
        </UiProvider>
      </QueryClientProvider>,
    );
    return { api, sent, user: userEvent.setup() };
  }
  const listed = () => screen.getAllByRole("listitem").map((item) => item.textContent);
  const field = () => screen.getByRole("textbox", { name: "Other names" });

  it("are listed, and one more is sent with those that are there", async () => {
    const { user, sent } = shown();
    expect(listed()).toEqual(["Time off"]);
    await user.type(field(), "  Vacation {Enter}");
    // Somebody may have added a name to that list which this person has not seen.
    await waitFor(() =>
      expect(sent).toEqual([
        { other_names: ["Time off", "Vacation"], expected_other_names: ["Time off"] },
      ]),
    );
    expect(field()).toHaveValue("");
  });

  it("are taken away one by one, each by a button that names it", async () => {
    const { user, sent } = shown();
    await user.click(screen.getByRole("button", { name: "Remove the name Time off" }));
    await waitFor(() =>
      expect(sent).toEqual([{ other_names: [], expected_other_names: ["Time off"] }]),
    );
  });

  it("says why a name is not added, and sends nothing", async () => {
    const { user, sent } = shown();
    await user.type(field(), "time off");
    await user.click(screen.getByRole("button", { name: "Add name" }));
    expect(await screen.findByText("The page has that name already.")).toBeVisible();
    expect(sent).toEqual([]);
    // The sentence goes as soon as she types on.
    await user.type(field(), "!");
    expect(screen.queryByText("The page has that name already.")).not.toBeInTheDocument();
  });

  it("says so when the server refuses the change", async () => {
    const { user, api } = shown();
    api.mock({ [EDIT]: () => apiFailure("forbidden") });
    await user.type(field(), "Vacation{Enter}");
    expect(
      await screen.findByText(/The other names of “Annual leave” were not changed\./),
    ).toBeVisible();
    // The name is in the field again: nobody types it twice.
    expect(field()).toHaveValue("Vacation");
  });

  it("keeps the name when somebody else has changed the list meanwhile, and says so", async () => {
    const { user, api } = shown();
    api.mock({ [EDIT]: () => apiFailure("value_changed") });
    await user.type(field(), "Vacation{Enter}");
    expect(await screen.findByText(/were not changed\. Mocked value_changed/)).toBeVisible();
    expect(field()).toHaveValue("Vacation");
    expect(listed()).toEqual(["Time off"]);
  });

  it("keeps a name while the server is silent, for whoever loads the page anew", async () => {
    const { user, api } = shown();
    api.mock({ [EDIT]: () => new Promise(() => undefined) });
    await user.type(field(), "Vacation{Enter}");
    expect(field()).toHaveValue("");
    cleanup();
    // As the memory of the tab is after a reload.
    await runErasers();
    shown();
    expect(field()).toHaveValue("Vacation");
  });

  it("are only shown to somebody who may not change the page", () => {
    shown({ ...leave, level: "view" });
    expect(listed()).toEqual(["Time off"]);
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
  });

  describe("on a slow line", () => {
    const four = aNode(2, {
      title: "Numbers",
      other_names: ["One", "Two", "Three", "Four"],
      level: "edit",
    });

    /** A server that answers each change when the test says so, with the names it was sent. */
    function slow() {
      const waiting: { names: string[]; over: string[]; answer: (refuse?: boolean) => void }[] = [];
      mockApi({
        [EDIT]: ({ body }) =>
          new Promise((resolve) => {
            const { other_names: names = [], expected_other_names: over = [] } = body;
            const answer = (refuse = false) => {
              resolve(refuse ? apiFailure("forbidden") : aPage({ ...four, other_names: names }));
            };
            waiting.push({ names, over, answer });
          }),
      });
      render(
        <QueryClientProvider client={new QueryClient()}>
          <UiProvider>
            <OtherNames page={four} />
          </UiProvider>
        </QueryClientProvider>,
      );
      const remove = (name: string) =>
        screen.getByRole("button", { name: `Remove the name ${name}` });
      return { waiting, remove, user: userEvent.setup() };
    }

    it("takes the next name while the one before it is on its way", async () => {
      const { waiting, user } = slow();
      await user.type(field(), "Five{Enter}");
      await waitFor(() => expect(waiting).toHaveLength(1));
      await user.type(field(), "Six{Enter}");
      expect(field()).toHaveValue("");
      expect(listed()).toEqual(["One", "Two", "Three", "Four", "Five", "Six"]);
      waiting[0]?.answer();
      await waitFor(() => expect(waiting).toHaveLength(2));
      expect(waiting[1]?.names).toEqual(["One", "Two", "Three", "Four", "Five", "Six"]);
    });

    it("builds each change on the one before it, and sends them one after the other", async () => {
      const { waiting, remove, user } = slow();
      await user.click(remove("One"));
      await user.click(remove("Two"));
      // Both are gone from the list at once.
      expect(listed()).toEqual(["Three", "Four"]);
      await waitFor(() => expect(waiting).toHaveLength(1));
      expect(waiting[0]?.names).toEqual(["Two", "Three", "Four"]);
      waiting[0]?.answer();
      await waitFor(() => expect(waiting).toHaveLength(2));
      // Without "One", which the change before it took away.
      expect(waiting[1]?.names).toEqual(["Three", "Four"]);
      expect(waiting[1]?.over).toEqual(["Two", "Three", "Four"]);
      waiting[1]?.answer();
      // The page itself still says four names: the server's answer is what counts.
      await settle();
      expect(listed()).toEqual(["Three", "Four"]);
    });

    it("takes a refused change back once nothing else is on its way", async () => {
      const { waiting, remove, user } = slow();
      await user.click(remove("One"));
      expect(listed()).toEqual(["Two", "Three", "Four"]);
      await waitFor(() => expect(waiting).toHaveLength(1));
      waiting[0]?.answer(true);
      expect(
        await screen.findByText(/The other names of “Numbers” were not changed\./),
      ).toBeVisible();
      expect(listed()).toEqual(["One", "Two", "Three", "Four"]);
    });

    it("leaves the focus in the field after a name was taken away by a key", async () => {
      const { remove, user } = slow();
      remove("Two").focus();
      await user.keyboard("{Enter}");
      expect(screen.getByRole("textbox", { name: "Other names" })).toHaveFocus();
    });
  });
});
