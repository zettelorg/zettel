import type { QueryClient } from "@tanstack/react-query";

import { behaviourOf, errorCode } from "@/api/errors";
import { keys } from "@/api/keys";
import { limits } from "@/api/limits";
import { wasRefused, withCode } from "@/api/outcome";
import { request } from "@/api/request";
import type {
  AccessChangeConsent,
  DuplicatedPage,
  Icon,
  Page,
  PageEdit,
  PageId,
  PageNode,
  PageOrder,
  PageTitle,
  ParentRef,
  PublicConsent,
  SubpageCopy,
  WorkspaceId,
} from "@/api/types";

import { subtreeOf } from "./model";
import { placeholder, type PendingOp } from "./pending";
import { asError } from "./reading";
import type { TreeStore } from "./store";

/**
 * One kind of change to the pages. `mutate` sends it and leaves a failure to whoever shows
 * failures: the change is undone on screen, and a toast or a dialog says why. `mutateAsync` is for
 * a caller that goes on with the answer, and has to catch.
 */
export interface TreeAction<Input, Output> {
  mutate: (input: Input) => void;
  mutateAsync: (input: Input) => Promise<Output>;
}

export interface CreateInput {
  parent: ParentRef;
  order: PageOrder;
  /** What the page is called from the start. Without it the page has no title yet. */
  title?: PageTitle | undefined;
}

export interface MoveInput {
  page: PageId;
  parent: ParentRef;
  order: PageOrder;
}

/**
 * What the person has agreed to about a move. The server asks for each by refusing the move
 * without it, and does nothing until it has both that it needs.
 */
export interface MoveConsent {
  /** Other people can open the page where it goes. */
  access_change: AccessChangeConsent;
  /** A public link shows the page where it goes. */
  public: PublicConsent;
}

/** Moves that the server refused because the person has to agree to something first. */
export interface MoveQuestion {
  /** One, or those that were sent together: they are asked about once, and all go to one place. */
  moves: readonly MoveInput[];
  /** What is asked now. */
  about: keyof MoveConsent;
  /** What was agreed to before this was asked. */
  agreed: MoveConsent;
}

const unasked: MoveConsent = { access_change: "ask", public: "ask" };

/** What a refusal of a move asks the person, or `null` for one that asks nothing. */
function asksAbout(error: unknown): keyof MoveConsent | null {
  const code = errorCode(error);
  if (code === "access_would_change") return "access_change";
  return code === "would_be_public" ? "public" : null;
}

/** Whether a move was refused only to ask the person: the question is put, and nothing failed. */
export const isMoveQuestion = (error: unknown): boolean => asksAbout(error) !== null;

export interface TreeActions {
  /** Makes a page without a title, and opens it. */
  create: TreeAction<CreateInput, Page>;
  rename: TreeAction<{ page: PageId; title: PageTitle }, Page>;
  setIcon: TreeAction<{ page: PageId; icon: Icon }, Page>;
  clearIcon: TreeAction<{ page: PageId }, Page>;
  /**
   * Moves a page. When that would change who can open it, or put it where a public link shows
   * it, the server refuses, the person is asked, and `accept` sends the move they agreed to.
   */
  move: TreeAction<MoveInput, readonly Page[]>;
  /**
   * Moves several pages to one place, in the order given. Each is a move of its own, and one that is
   * refused keeps none of the others: only what the server asks about them, it asks once.
   */
  moveAll: TreeAction<readonly MoveInput[], readonly Page[]>;
  /** Moves a page to the trash, with every page below it. */
  trash: TreeAction<{ page: PageId }, null>;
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
  /** The server refused a change: it was not made, and this is why. */
  refused: (error: unknown) => void;
  /**
   * No answer came to a change, or none that says what happened: it may have been made. The tree
   * is being read again, and the person is told to look before doing anything else.
   */
  lost: (error: unknown) => void;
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
  send: () => Promise<Output>;
  landed: (output: Output) => Landed;
}

const onePage = (page: Page): Landed => ({ changed: [page.node], removed: [] });

function action<Input, Output>(send: (input: Input) => Promise<Output>): TreeAction<Input, Output> {
  // A failure is shown by the query client, or by `refused`: here it only must not go unheard.
  return { mutateAsync: send, mutate: (input) => void send(input).catch(() => undefined) };
}

/** The moves that need the person's yes, by what they are asked. */
type Asked = Record<keyof MoveConsent, MoveInput[]>;

const questions = (asked: Asked, agreed: MoveConsent): MoveQuestion[] =>
  (["access_change", "public"] as const).flatMap((about) =>
    asked[about].length === 0 ? [] : [{ moves: asked[about], about, agreed }],
  );

/**
 * The answers to changes that were sent together, once all of them are there. It fails if one of
 * them did: a failure says more than a question, which is put to the person anyway.
 */
async function together<Output>(sent: readonly Promise<Output>[]): Promise<Output[]> {
  const answers: Output[] = [];
  const errors: unknown[] = [];
  for (const one of await Promise.allSettled(sent)) {
    if (one.status === "fulfilled") answers.push(one.value);
    else errors.push(one.reason);
  }
  if (errors.length === 0) return answers;
  throw asError(errors.find((error) => !isMoveQuestion(error)) ?? errors[0]);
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
        context.lost(error);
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

  /** A session that has ended is said by the dialog that asks to sign in again. */
  const say = (error: unknown) => {
    if (behaviourOf(error) !== "sign_in") context.refused(error);
  };

  const edit = (page: PageId, name: string, op: PendingOp, body: PageEdit) =>
    run(
      {
        name,
        queue: `page:${workspace}:${page}`,
        op,
        send: () =>
          request("PATCH /api/workspaces/{workspace_id}/pages/{page_id}", {
            path: { ...path, page_id: page },
            body,
          }),
        landed: onePage,
      },
      say,
    );

  const moveOne = (
    input: MoveInput,
    agreed: MoveConsent,
    asked: (about: keyof MoveConsent) => void,
  ) =>
    run(
      {
        name: "move",
        queue: structure,
        op: { op: "move", ...input },
        send: () =>
          request("POST /api/workspaces/{workspace_id}/pages/{page_id}/move", {
            path: { ...path, page_id: input.page },
            query: { public: agreed.public },
            body: { parent: input.parent, order: input.order, access_change: agreed.access_change },
          }),
        landed: onePage,
      },
      (error) => {
        const about = asksAbout(error);
        if (about === null) say(error);
        else asked(about);
      },
    );

  const move = async (moves: readonly MoveInput[], agreed: MoveConsent) => {
    const asked: Asked = { access_change: [], public: [] };
    try {
      return await together(
        moves.map((input) => moveOne(input, agreed, (about) => asked[about].push(input))),
      );
    } finally {
      // Once every answer is there: a question does not change while somebody reads it.
      for (const question of questions(asked, agreed)) context.ask(question);
    }
  };

  const create = async ({ parent, order, title = "" }: CreateInput) => {
    const node = placeholder(store.view().tree, parent, title);
    const page = await run(
      {
        name: "create",
        queue: null,
        op: { op: "create", node, parent, order },
        send: () =>
          request("POST /api/workspaces/{workspace_id}/pages", {
            path,
            body: { parent, order, title: node.title, icon: node.icon },
          }),
        landed: onePage,
      },
      say,
    );
    context.opened(page.node);
    return page;
  };

  const trash = ({ page }: { page: PageId }) =>
    run(
      {
        name: "trash",
        queue: structure,
        op: { op: "trash", pages: [page] },
        send: () =>
          request("POST /api/workspaces/{workspace_id}/pages/{page_id}/trash", {
            path: { ...path, page_id: page },
          }),
        // The trash takes the pages below along.
        landed: () => ({ changed: [], removed: subtreeOf(store.view().tree, page) }),
      },
      say,
    );

  const trashTogether = (pages: readonly PageId[]) =>
    run(
      {
        name: "trash",
        queue: structure,
        op: { op: "trash", pages },
        send: () =>
          request("POST /api/workspaces/{workspace_id}/trash", {
            path,
            body: { page_ids: [...pages] },
          }),
        landed: () => {
          const { tree } = store.view();
          return { changed: [], removed: pages.flatMap((page) => subtreeOf(tree, page)) };
        },
      },
      say,
    );

  const trashAll = async (pages: readonly PageId[]) => {
    const parts = Array.from({ length: Math.ceil(pages.length / limits.trash_pages) }, (_, at) =>
      pages.slice(at * limits.trash_pages, (at + 1) * limits.trash_pages),
    );
    await Promise.all(parts.map(trashTogether));
    return null;
  };

  const duplicate = ({ page, subpages }: { page: PageId; subpages: SubpageCopy }) =>
    run(
      {
        name: "duplicate",
        queue: null,
        // Nothing is shown before the answer: only the server knows what the copy holds.
        op: null,
        send: () =>
          request("POST /api/workspaces/{workspace_id}/pages/{page_id}/duplicate", {
            path: { ...path, page_id: page },
            body: { subpages },
          }),
        landed: (copy) => onePage(copy.page),
      },
      say,
    );

  return {
    create: action(create),
    rename: action(({ page, title }) =>
      edit(page, "rename", { op: "rename", page, title }, { edit: "set_title", title }),
    ),
    setIcon: action(({ page, icon }) =>
      edit(page, "icon", { op: "icon", page, icon }, { edit: "set_icon", icon }),
    ),
    clearIcon: action(({ page }) =>
      edit(page, "icon", { op: "icon", page, icon: null }, { edit: "clear_icon" }),
    ),
    move: action((input) => move([input], unasked)),
    moveAll: action((moves) => move(moves, unasked)),
    trash: action(trash),
    trashAll: action(trashAll),
    duplicate: action(duplicate),
    accept: ({ moves, about, agreed }) => move(moves, { ...agreed, [about]: "accept" }),
  };
}
