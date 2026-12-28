import type { QueryClient } from "@tanstack/react-query";

import { behaviourOf, errorCode } from "@/api/errors";
import { keys } from "@/api/keys";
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
  SubpageCopy,
  WorkspaceId,
} from "@/api/types";

import { subtreeOf } from "./model";
import { placeholder, type PendingOp } from "./pending";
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

export interface TreeActions {
  /** Makes a page without a title, and opens it. */
  create: TreeAction<CreateInput, Page>;
  rename: TreeAction<{ page: PageId; title: PageTitle }, Page>;
  setIcon: TreeAction<{ page: PageId; icon: Icon }, Page>;
  clearIcon: TreeAction<{ page: PageId }, Page>;
  /**
   * Moves a page. When that would change who can open it, the server refuses, the person is
   * asked, and `accept` sends the move they agreed to.
   */
  move: TreeAction<MoveInput, Page>;
  /** Moves a page to the trash, with every page below it. */
  trash: TreeAction<{ page: PageId }, null>;
  duplicate: TreeAction<{ page: PageId; subpages: SubpageCopy }, DuplicatedPage>;
  /** The move the person agreed to, although it changes who can open the page. */
  accept: (move: MoveInput) => Promise<Page>;
}

/** What the actions need of the app around them. */
export interface ActionContext {
  client: QueryClient;
  workspace: WorkspaceId;
  store: TreeStore;
  /** A page was made and is to be shown. */
  opened: (node: PageNode) => void;
  /** A move would change who can open the page: the person has to agree first. */
  ask: (move: MoveInput) => void;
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

  const move = (input: MoveInput, access_change: AccessChangeConsent) =>
    run(
      {
        name: "move",
        queue: structure,
        op: { op: "move", ...input },
        send: () =>
          request("POST /api/workspaces/{workspace_id}/pages/{page_id}/move", {
            path: { ...path, page_id: input.page },
            query: { public: null },
            body: { parent: input.parent, order: input.order, access_change },
          }),
        landed: onePage,
      },
      (error) => {
        if (errorCode(error) === "access_would_change") context.ask(input);
        else say(error);
      },
    );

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
        op: { op: "trash", page },
        send: () =>
          request("POST /api/workspaces/{workspace_id}/pages/{page_id}/trash", {
            path: { ...path, page_id: page },
          }),
        // The trash takes the pages below along.
        landed: () => ({ changed: [], removed: subtreeOf(store.view().tree, page) }),
      },
      say,
    );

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
    move: action((input) => move(input, "ask")),
    trash: action(trash),
    duplicate: action(duplicate),
    accept: (input) => move(input, "accept"),
  };
}
