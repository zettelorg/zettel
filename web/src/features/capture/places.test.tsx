import { screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { readStored } from "@/lib/storage";
import { apiFailure } from "@/test/api-mock";
import { aPageVersion } from "@/test/history";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aSpace } from "@/test/pages";

import {
  BODY,
  club,
  family,
  FIRST,
  inFamily,
  inWork,
  kept,
  keptDraft,
  later,
  open,
  PAGES,
  saveButton,
  serve,
  SPACES,
  work,
} from "./capture-setup";

const switcher = () => screen.getByRole("combobox", { name: "Workspace" });

async function choose(user: Awaited<ReturnType<typeof open>>["user"], name: string) {
  await user.selectOptions(switcher(), name);
}

describe("where a quick note goes, in several workspaces", () => {
  it("begins with the workspace that was used last, and goes to the private space there", async () => {
    kept("last-workspace", work.slug);
    const api = serve([family, work, club]);
    const { user, note } = await open();
    expect(switcher()).toHaveDisplayValue("Work");
    await user.type(note, "Ask about the invoice");
    await user.keyboard("{Control>}{Enter}{/Control}");

    expect(await screen.findByRole("status")).toHaveTextContent("Saved “Ask about the invoice”.");
    expect(api.calls(PAGES)).toMatchObject([
      { path: { workspace_id: work.id }, body: { space_id: inWork.id } },
    ]);
    expect(api.calls(BODY)[0]?.path).toMatchObject({ workspace_id: work.id });
    expect(screen.getByRole("link", { name: "Open it" })).toHaveAttribute(
      "href",
      expect.stringMatching(/^\/w\/work\/p\//),
    );
  });

  it("begins with the first workspace of somebody who has used none yet", async () => {
    serve([family, work]);
    await open();
    expect(switcher()).toHaveDisplayValue("Family");
  });

  it("goes where the person chooses, and begins there the next time", async () => {
    kept("last-workspace", family.slug);
    const api = serve([family, work]);
    const { user, note, unmount } = await open();
    expect(switcher()).toHaveDisplayValue("Family");
    await choose(user, "Work");
    expect(switcher()).toHaveDisplayValue("Work");
    expect(readStored("capture-workspace")).toBe(work.id);

    await user.type(note, "Ask about the invoice");
    await user.click(saveButton());
    await screen.findByRole("status");
    expect(api.calls(PAGES)[0]?.path).toEqual({ workspace_id: work.id });
    unmount();

    // The screens of the app were in Family meanwhile: notes still go where they went.
    kept("last-workspace", family.slug);
    await open();
    expect(switcher()).toHaveDisplayValue("Work");
  });

  it("stays where it is while a note is written, whatever another window opens meanwhile", async () => {
    const api = serve([family, work]);
    const { user, note } = await open();
    expect(switcher()).toHaveDisplayValue("Family");
    // The app is opened in Work, in another window.
    kept("last-workspace", work.slug);
    await user.type(note, "Call the plumber");
    expect(switcher()).toHaveDisplayValue("Family");
    await user.click(saveButton());
    await screen.findByRole("status");
    expect(api.calls(PAGES)[0]?.path).toEqual({ workspace_id: family.id });
    expect(switcher()).toHaveDisplayValue("Family");
    expect(readStored("capture-workspace")).toBe(family.id);
  });

  it("forgets a workspace that the person is in no longer", async () => {
    kept("capture-workspace", testId("WorkspaceId", 9));
    kept("last-workspace", "gone");
    serve([family, work]);
    await open();
    expect(switcher()).toHaveDisplayValue("Family");
  });

  it("holds the workspace of a page that was made, until its text is in it", async () => {
    const api = serve([family, work], {
      [BODY]: () => {
        throw new TypeError("Failed to fetch");
      },
    });
    const { user, note, unmount } = await open();
    await choose(user, "Work");
    await user.type(note, "Ask about the invoice");
    await user.click(saveButton());
    await screen.findByRole("alert");
    expect(switcher()).toBeDisabled();
    unmount();

    // Whatever is kept as the place of notes by then: the page is in Work.
    kept("capture-workspace", family.id);
    api.mock({ [BODY]: () => ({ version: aPageVersion("1"), undo_version_id: null }) });
    const again = await open();
    expect(switcher()).toHaveDisplayValue("Work");
    expect(switcher()).toBeDisabled();
    await again.user.click(saveButton());
    await screen.findByRole("status");
    expect(api.calls(PAGES)).toHaveLength(1);
    expect(api.calls(BODY)[1]?.path).toEqual({
      workspace_id: work.id,
      page_id: testId("PageId", FIRST),
    });
    expect(switcher()).toBeEnabled();
  });

  it("makes a new page for a draft whose page was made in a workspace that the person has left", async () => {
    kept(
      "capture-draft",
      JSON.stringify({
        title: "",
        text: "Ask about the invoice",
        begun: { workspace: testId("WorkspaceId", 9), page: testId("PageId", 7), title: "Old" },
      }),
    );
    const api = serve([family]);
    const { user, note, title } = await open();
    expect(note).toHaveValue("Ask about the invoice");
    expect(title).toBeEnabled();
    await user.click(saveButton());
    await screen.findByRole("status");
    expect(api.calls(PAGES)[0]?.path).toEqual({ workspace_id: family.id });
    expect(api.calls(BODY)[0]?.path).toEqual({
      workspace_id: family.id,
      page_id: testId("PageId", FIRST),
    });
  });
});

describe("somebody without a private space", () => {
  it("is told as a guest why a note has no place there, and can choose another workspace", async () => {
    kept("last-workspace", club.slug);
    const api = serve([family, club]);
    const { user, note } = await open();
    expect(
      await screen.findByText(
        "You are a guest in Club, and a guest has no private space. An admin of Club can make you a member.",
      ),
    ).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(saveButton()).toBeDisabled();

    // Not in the team space that a guest may write in, either.
    await user.type(note, "For myself");
    await user.keyboard("{Control>}{Enter}{/Control}");
    expect(api.calls(PAGES)).toEqual([]);
    expect(note).toHaveValue("For myself");

    await choose(user, "Family");
    await waitFor(() => expect(saveButton()).toBeEnabled());
    expect(screen.queryByText(/You are a guest/)).not.toBeInTheDocument();
    await user.click(saveButton());
    await screen.findByRole("status");
    expect(api.calls(PAGES)).toMatchObject([
      {
        path: { workspace_id: family.id },
        body: { space_id: inFamily.id },
      },
    ]);
  });

  it.each([
    ["has none", [aSpace(1)]],
    ["may only read their own", [{ ...inFamily, level: "view" as const }]],
  ])("is told so as a member who %s", async (_, spaces) => {
    const api = serve([family], { [SPACES]: () => listOf(spaces) });
    const { user, note } = await open();
    expect(
      await screen.findByText("You have no private space in Family, so a note has no place there."),
    ).toBeInTheDocument();
    expect(saveButton()).toBeDisabled();
    await user.type(note, "For myself");
    await user.keyboard("{Control>}{Enter}{/Control}");
    expect(api.calls(PAGES)).toEqual([]);
  });

  it("is not sent to another space when they lose theirs while they write", async () => {
    let spaces = [aSpace(1), inFamily];
    const api = serve([family], { [SPACES]: () => listOf(spaces) });
    const { user, note } = await open();
    await waitFor(() => expect(api.calls(SPACES)).toHaveLength(1));
    await user.type(note, "For myself");
    // The server would refuse the space that the screen knew: the next try asks which there are.
    spaces = [aSpace(1)];
    api.mock({ [PAGES]: () => apiFailure("not_found") });
    await user.click(saveButton());
    expect(await screen.findByRole("alert")).toHaveTextContent(/^Not saved\./);
    await waitFor(() => expect(saveButton()).toBeDisabled());
    expect(api.calls(PAGES)).toHaveLength(1);
    expect(keptDraft()).toMatchObject({ text: "For myself", begun: null });
  });
});

describe("a server that does not say which spaces there are", () => {
  it("is said in words, and is asked again by whoever saves", async () => {
    const api = serve([family], { [SPACES]: () => apiFailure("unavailable") });
    const { user, note } = await open();
    expect(
      await screen.findByText(/^Could not ask where a note goes in Family\./),
    ).toBeInTheDocument();
    await user.type(note, "Call the plumber");
    await user.click(saveButton());
    expect(await screen.findByRole("alert")).toHaveTextContent(/^Not saved\. \S/);
    expect(api.calls(PAGES)).toEqual([]);
    expect(note).toHaveValue("Call the plumber");

    api.mock({ [SPACES]: () => listOf([inFamily]) });
    later();
    await user.click(saveButton());
    expect(await screen.findByRole("status")).toHaveTextContent("Saved “Call the plumber”.");
    expect(screen.queryByText(/^Could not ask/)).not.toBeInTheDocument();
  });
});
