import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, vi } from "vitest";

import { parseText } from "@/api/boundary";
import type { Block, BlockId, Space, WorkspaceId, WorkspaceSummary } from "@/api/types";
import { SECOND_PRESS_MS } from "@/lib/one-press";
import { readStored, writeStored } from "@/lib/storage";
import { mockApi, type MockHandlers } from "@/test/api-mock";
import { aBlock, aPageVersion } from "@/test/history";
import { testId, testSlug } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aNode, aSpace } from "@/test/pages";
import { aWorkspace, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { aPage } from "@/test/workspace";

export const SPACES = "GET /api/workspaces/{workspace_id}/spaces";
export const PAGES = "POST /api/workspaces/{workspace_id}/pages";
export const BODY = "PUT /api/workspaces/{workspace_id}/pages/{page_id}/body";
export const READ = "GET /api/workspaces/{workspace_id}/pages/{page_id}/body";

/** Ana, who writes the notes, and Ben, who is somebody else. */
const ana = testId("UserId", 1);
const ben = testId("UserId", 2);

/** Ana is a member of Family and of Work, and a guest in Club. */
export const family = aWorkspace();
export const work = aWorkspace({
  id: testId("WorkspaceId", 2),
  name: "Work",
  slug: testSlug("work"),
});
export const club = aWorkspace({
  id: testId("WorkspaceId", 3),
  name: "Club",
  slug: testSlug("club"),
  role: "guest",
});

const privateOf = (n: number, owner: typeof ana): Space =>
  aSpace(n, { name: "Private", kind: { kind: "private", owner }, level: "full" });

/** Ana's own private space in Family, and in Work. */
export const inFamily = privateOf(3, ana);
export const inWork = privateOf(12, ana);

/**
 * What each workspace lists for Ana. In Family a team space and the private space of Ben, which
 * she holds in full, come before her own: neither is where a note goes.
 */
const listed: ReadonlyMap<WorkspaceId, Space[]> = new Map([
  [family.id, [aSpace(1), privateOf(2, ben), inFamily]],
  [work.id, [aSpace(11), inWork]],
  [club.id, [aSpace(21)]],
]);

/** The first page that the server of a test makes, and the next ones count on from it. */
export const FIRST = 101;

/** The id that the server gives a block. */
export function blockId(n: number): BlockId {
  const id = parseText("BlockId", `block-${n}`);
  if (id === null) throw new Error(`no id of a block for ${n}`);
  return id;
}

/** Lines as the paragraphs of a page that is read: the server has given each an id. */
export const onPage = (...lines: string[]): Block[] =>
  lines.map((text, at) => ({ ...aBlock(text), id: blockId(at + 1) }));

/**
 * The text of a page as one request sets it: these lines, each a new paragraph, in place of the page
 * that was read, in which nothing is written.
 */
export const asText = (...lines: string[]) => ({
  mode: "replace",
  expected: EMPTY_PAGE,
  blocks: lines.map((text) => aBlock(text)),
});

/** A page as it is read, in which nothing is written yet. */
export const EMPTY_PAGE = aPageVersion("e");

/** What the server says of such a page. */
export const untouched = () => ({ version: EMPTY_PAGE, blocks: [] });

/** A server on which Ana is in `workspaces`, and which makes every page that it is asked for. */
export function serve(workspaces: WorkspaceSummary[] = [family], more: MockHandlers = {}) {
  let made = FIRST - 1;
  return mockApi({
    "GET /api/session": () => signedIn({ workspaces }),
    [SPACES]: ({ path }) => listOf(listed.get(path.workspace_id) ?? []),
    [PAGES]: ({ body }) => {
      made += 1;
      return aPage(aNode(made, { title: body.title }));
    },
    [BODY]: () => ({ version: aPageVersion("0"), undo_version_id: null }),
    [READ]: untouched,
    ...more,
  });
}

/** The screen, once it is there to write in. */
export async function open() {
  const app = renderApp("/capture");
  const note = await screen.findByRole("textbox", { name: "Note" });
  const title = screen.getByRole("textbox", { name: "Title" });
  return { ...app, user: userEvent.setup(), note, title };
}

export const saveButton = () => screen.getByRole("button", { name: "Save" });

/** Waits until the screen says in these words why a note is not saved. */
export const refused = (words: string) =>
  waitFor(() => {
    expect(screen.getByRole("alert")).toHaveTextContent(words);
  });

/** What the browser keeps of a note that is not saved, as it wrote it. */
export const keptDraft = (): unknown => JSON.parse(readStored("capture-draft") ?? "null");

/**
 * Puts a value where this browser keeps Ana's. The browser is hers by then, or the app would
 * take everything in it for somebody else's and erase it when she arrives.
 */
export function kept(name: string, value: string): void {
  writeStored("person", ana);
  writeStored(name, value);
}

/** A press within a second of the last one is the second of a double press: the next one is later. */
export function later(): void {
  vi.spyOn(Date, "now").mockReturnValue(Date.now() + 2 * SECOND_PRESS_MS);
}
