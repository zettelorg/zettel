import type { QueryClient } from "@tanstack/react-query";

import { behaviourOf, errorCode } from "@/api/errors";
import { keys } from "@/api/keys";
import { limits } from "@/api/limits";
import { wasRefused, withCode } from "@/api/outcome";
import { sayNewDatabase } from "@/api/new-database";
import { type PagePlace, sayPlace } from "@/api/place";
import { request } from "@/api/request";
import type {
  ChangePage,
  DuplicatedPage,
  Icon,
  Page,
  PageId,
  PageNode,
  PageTitle,
  PageWas,
  SubpageCopy,
  WorkspaceId,
} from "@/api/types";

import type {
  CreateInput,
  MoveConsent,
  MoveInput,
  MoveQuestion,
  RenameInput,
} from "./action-inputs";
import { questions, reasons, together, type Refusal } from "./batch";
import { besideTheOthers, standing } from "./drop-several";
import { subtreesOf } from "./model";
import { placeholder, type PendingOp } from "./pending";
import type { TreeStore } from "./store";
import { savedTitle } from "./unsaved-titles";

export type { CreateInput, MoveConsent, MoveInput, MoveQuestion } from "./action-inputs";

/**
 * One kind of change to the pages. `mutate` sends it and leaves a failure to whoever shows
 * failures: the change is undone on screen, and a toast or a dialog says why. `mutateAsync` is for
 * a caller that goes on with the answer, and has to catch.
 */
export interface TreeAction<Input, Output> {
  mutate: (input: Input) => void;
  mutateAsync: (input: Input) => Promise<Output>;
}

const unasked: MoveConsent = { access_change: "ask", public: "ask" };

export interface TreeActions {
  /** Makes a page without a title, and opens it. */
  create: TreeAction<CreateInput, Page>;
  /** `known`: the titles that this one may replace. The server refuses it over any other. */
  rename: TreeAction<RenameInput, Page>;
  setIcon: TreeAction<{ page: PageId; icon: Icon }, Page>;
  clearIcon: TreeAction<{ page: PageId }, Page>;
  /**
   * Gives a page the title, the icon and the other names back that it had before a change, all of
   * them or none. `was` says too what the change made of them: the server refuses it over anything else.
   */
  putBack: TreeAction<{ page: PageId; was: PageWas }, Page>;
  /**
   * Moves a page. When that would change who can open it, or put it where a public link shows
   * it, the server refuses, the person is asked, and `accept` sends the move they agreed to.
   */
  move: TreeAction<MoveInput, readonly Page[]>;
  /**
   * Moves several pages to one place, in the order given. Each is a move of its own: when one is
   * refused, the others are still made. What the server asks about them, it asks once.
   */
  moveAll: TreeAction<readonly MoveInput[], readonly Page[]>;
  /** Moves a page to the trash, with every page below it. */
  trash: TreeAction<{ page: PageId }, Page>;
  /**
   * Moves several pages to the trash together: all of them, or none. Of more than the server takes
   * at once, as many go together as it takes.
   */
  trashAll: TreeAction<readonly PageId[], null>;
  duplicate: TreeAction<{ page: PageId; subpages: SubpageCopy }, DuplicatedPage>;
  /**
   * The move with the person's yes to what was asked. The server may then ask the other thing:
   * that is a question again, and no failure.
   */
  accept: (question: MoveQuestion) => Promise<readonly Page[]>;
}

/** What the actions need of the app around them. */
export interface ActionContext {
  client: QueryClient;
  workspace: WorkspaceId;
  store: TreeStore;
  /** A page was made and is to be shown. */
  opened: (node: PageNode) => void;
  /** A move needs the person's consent first: to who can open the page then, or to it being public. */
  ask: (question: MoveQuestion) => void;
  /**
   * The server refused a change: it was not made, and this is why. `typed` is the title that the
   * person had typed for it, or `null` for a change without one: it is shown with the reason.
   */
  refused: (error: unknown, typed: PageTitle | null) => void;
  /**
   * No answer came to a change, or none that says what happened: it may have been made. The tree
   * is being read again, and the person is told to look before doing anything else. `typed`: as for
   * `refused`.
   */
  lost: (error: unknown, typed: PageTitle | null) => void;
}

/** What an answer says about the tree. */
interface Landed {
  changed: readonly PageNode[];
  removed: readonly PageId[];
}

interface Change<Output> {
  name: string;
  /** Changes with the same text are sent one after the other. `null`: it waits for nothing. */
  queue: string | null;
  /** What the tree shows until the server has answered. */
  op: PendingOp | null;
  /** The title that somebody typed for it, or `null` for a change without one. */
  typed: PageTitle | null;
  send: () => Promise<Output>;
  landed: (output: Output) => Landed;
}

/** The title that somebody typed for a change to one page, or `null` for a change without one. */
const typedIn = (op: PendingOp | null): PageTitle | null => (op?.op === "rename" ? op.title : null);

/** Whether a page has a title, an icon or other names that the tree does not show yet. */
function isBehind(error: unknown): boolean {
  const code = errorCode(error);
  return code === "title_changed" || code === "value_changed";
}

/** Makes a page, or a database, which is one as well. */
function makePage(
  path: { workspace_id: WorkspaceId },
  place: PagePlace,
  { title, kind }: Pick<PageNode, "title" | "kind">,
): Promise<Page> {
  return kind === "database"
    ? request("POST /api/workspaces/{workspace_id}/databases", {
        path,
        body: sayNewDatabase(place, title),
      })
    : request("POST /api/workspaces/{workspace_id}/pages", {
        path,
        body: { ...sayPlace(place), title },
      });
}

const onePage = (page: Page): Landed => ({ changed: [page], removed: [] });

function action<Input, Output>(send: (input: Input) => Promise<Output>): TreeAction<Input, Output> {
  // A failure is shown by the query client, or by `refused`: here it only must not go unheard.
  return { mutateAsync: send, mutate: (input) => void send(input).catch(() => undefined) };
}

/**
 * Shows a change and sends it, as a mutation of the query client. The pending change ends with
 * the answer: in the tree's new state, in a refusal, or in not knowing.
 */
function runChange<Output>(
  context: ActionContext,
  change: Change<Output>,
  onRefusal: (error: unknown) => void,
): Promise<Output> {
  const { client, workspace, store } = context;
  const { op } = change;
  if (op !== null) store.begin(op);
  const mutation = client.getMutationCache().build<Output, Error, undefined, unknown>(client, {
    mutationKey: [...keys.workspace(workspace), "tree", change.name],
    ...(change.queue !== null && { scope: { id: change.queue } }),
    // Every failure is said here, in the tree's own words. Only a session that has ended is
    // still the sign-in dialog's.
    meta: { handles: "form" },
    mutationFn: async () => {
      // From here on, whatever is heard about these pages is newer than the answer may be.
      const ticket = store.ticket();
      try {
        // Every request has a time limit, a write too: a change that gets no answer is given up
        // and taken back, and does not stay on its way with everything that waits for it.
        const output = await change.send();
        const { changed, removed } = change.landed(output);
        store.settle(op, ticket, changed, removed);
        return output;
      } catch (error) {
        store.fail(op, ticket);
        if (wasRefused(error)) {
          onRefusal(error);
          throw error;
        }
        // No answer, or none that says what happened: the change may have been made. It is
        // never called failed. The tree is read again, and shows what is true.
        store.changedMuch();
        context.lost(error, change.typed);
        throw withCode(error);
      }
    },
  });
  return mutation.execute(undefined);
}

/**
 * The changes to the pages of one workspace. Each is shown at once and sent as a mutation of the
 * query client, which reports its failure like any other. Moves, and moves to the trash, are sent
 * one after the other, because each depends on where the one before left the pages. So are the
 * changes to one page. Everything else is sent at once.
 */
export function treeActions(context: ActionContext): TreeActions {
  const { workspace, store } = context;
  const path = { workspace_id: workspace };
  const structure = `tree:${workspace}`;

  const run = <Output>(change: Change<Output>, onRefusal: (error: unknown) => void) =>
    runChange(context, change, onRefusal);

  /**
   * A session that has ended is said by the dialog that asks to sign in again. A title that was typed
   * is said all the same: it has no field any more.
   */
  const say = (error: unknown, typed: PageTitle | null = null) => {
    if (behaviourOf(error) !== "sign_in" || typed !== null) context.refused(error, typed);
  };

  const edit = (page: PageId, name: string, op: PendingOp | null, body: ChangePage) => {
    const typed = typedIn(op);
    return run(
      {
        name,
        typed,
        queue: `page:${workspace}:${page}`,
        op,
        send: () =>
          request("PATCH /api/workspaces/{workspace_id}/pages/{page_id}", {
            path: { ...path, page_id: page },
            body,
          }),
        landed: onePage,
      },
      (error) => {
        if (isBehind(error)) store.changedMuch();
        say(error, typed);
      },
    );
  };

  /** A title that the server does not have stays kept, for the next time that the page is named. */
  const rename = async ({ page, title, known }: RenameInput) => {
    const op = { op: "rename", page, title } as const;
    const body: ChangePage = { title, expected_titles: [...known] };
    const renamed = await edit(page, "rename", op, body);
    savedTitle(page, title);
    return renamed;
  };

  const moveOne = (input: MoveInput, agreed: MoveConsent, refused: (error: unknown) => void) =>
    run(
      {
        name: "move",
        typed: null,
        queue: structure,
        op: { op: "move", ...input },
        send: () =>
          request("POST /api/workspaces/{workspace_id}/pages/{page_id}/move", {
            path: { ...path, page_id: input.page },
            query: { public: agreed.public },
            body: { ...sayPlace(input), access_change: agreed.access_change },
          }),
        landed: onePage,
      },
      refused,
    );

  const move = async (
    moves: readonly MoveInput[],
    agreed: MoveConsent,
    batch: readonly PageId[],
  ) => {
    const refusals: Refusal[] = [];
    try {
      return await together(
        moves.map((input) =>
          moveOne(input, agreed, (error) => refusals.push({ move: input, error })),
        ),
      );
    } finally {
      // Once every answer is there: a question does not change while somebody reads it.
      for (const question of questions(refusals, agreed, batch)) context.ask(question);
      for (const error of reasons(refusals.map((one) => one.error))) say(error);
    }
  };

  const create = async ({ parent, order, title = "", kind = "page" }: CreateInput) => {
    const node = { ...placeholder(store.view().tree, parent, title), kind };
    const typed = title === "" ? null : title;
    const page = await run(
      {
        name: "create",
        queue: null,
        op: { op: "create", node, parent, order },
        typed,
        send: () => makePage(path, { parent, order }, node),
        landed: onePage,
      },
      (error) => say(error, typed),
    );
    context.opened(page);
    return page;
  };

  const trash = ({ page }: { page: PageId }) =>
    run(
      {
        name: "trash",
        typed: null,
        queue: structure,
        op: { op: "trash", pages: [page] },
        send: () =>
          request("POST /api/workspaces/{workspace_id}/pages/{page_id}/trash", {
            path: { ...path, page_id: page },
          }),
        // The trash takes the pages below along.
        landed: () => ({ changed: [], removed: subtreesOf(store.view().tree, [page]) }),
      },
      say,
    );

  const trashTogether = (pages: readonly PageId[], refused: (error: unknown) => void) =>
    run(
      {
        name: "trash",
        typed: null,
        queue: structure,
        op: { op: "trash", pages },
        send: () =>
          request("POST /api/workspaces/{workspace_id}/trash", {
            path,
            body: { page_ids: [...pages] },
          }),
        landed: () => ({ changed: [], removed: subtreesOf(store.view().tree, pages) }),
      },
      refused,
    );

  const trashAll = async (pages: readonly PageId[]) => {
    const parts = Array.from({ length: Math.ceil(pages.length / limits.several_pages) }, (_, at) =>
      pages.slice(at * limits.several_pages, (at + 1) * limits.several_pages),
    );
    const errors: unknown[] = [];
    try {
      await together(parts.map((part) => trashTogether(part, (error) => errors.push(error))));
      return null;
    } finally {
      for (const error of reasons(errors)) say(error);
    }
  };

  const duplicate = ({ page, subpages }: { page: PageId; subpages: SubpageCopy }) =>
    run(
      {
        name: "duplicate",
        typed: null,
        queue: null,
        // Nothing is shown before the answer: only the server knows what the copy holds.
        op: null,
        send: () =>
          request("POST /api/workspaces/{workspace_id}/pages/{page_id}/duplicate", {
            path: { ...path, page_id: page },
            body: { subpages },
          }),
        landed: onePage,
      },
      say,
    );

  return {
    create: action(create),
    rename: action(rename),
    setIcon: action(({ page, icon }) => edit(page, "icon", { op: "icon", page, icon }, { icon })),
    clearIcon: action(({ page }) =>
      edit(page, "icon", { op: "icon", page, icon: null }, { icon: "" }),
    ),
    // Nothing is shown before the answer: it can change three things at once.
    putBack: action(({ page, was }) => edit(page, "put_back", null, was)),
    move: action((input) => move([input], unasked, [input.page])),
    moveAll: action((moves) => move(moves, unasked, standing(moves))),
    trash: action(trash),
    trashAll: action(trashAll),
    duplicate: action(duplicate),
    accept: ({ moves, batch, about, agreed }) =>
      move(
        besideTheOthers(store.view().tree, moves, batch),
        { ...agreed, [about]: "accept" },
        batch,
      ),
  };
}
