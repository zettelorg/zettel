import { asked, never, nothing, type Again, type Change } from "./done-before-kinds";
import type { Ask } from "./found-again";
import { itemsOf } from "./list";
import type {
  Made,
  OptionId,
  PageId,
  Property,
  PropertyId,
  PropertyOption,
  ViewId,
  WorkspaceId,
} from "./types";

/**
 * Where the answer of a change to a property, a value or a database is once more. A part of
 * `done-before.ts`, which says what that is for.
 */

/** The changes of this table: every one whose path names properties or a database. */
type Here = Extract<Change, `${string}/properties${string}` | `${string}/database${string}`>;

const idOf = {
  page: (made: Made | null) => (made?.kind === "page" ? made.page_id : undefined),
  property: (made: Made | null) => (made?.kind === "property" ? made.property_id : undefined),
  option: (made: Made | null) => (made?.kind === "option" ? made.option_id : undefined),
  view: (made: Made | null) => (made?.kind === "view" ? made.view_id : undefined),
};

async function page(ask: Ask, workspace_id: WorkspaceId, page_id: PageId | undefined) {
  if (page_id === undefined) return undefined;
  const path = { workspace_id, page_id };
  return ask("GET /api/workspaces/{workspace_id}/pages/{page_id}", { path });
}

/** A property that the reader knows, among all of them. One that only a database has is not there. */
async function property(ask: Ask, workspace_id: WorkspaceId, property_id: PropertyId | undefined) {
  const all = await itemsOf(
    ask("GET /api/workspaces/{workspace_id}/properties", {
      path: { workspace_id },
    }),
  );
  return all.find(({ id }) => id === property_id);
}

function optionOf(of: Property | undefined, option_id: OptionId | undefined) {
  const options: readonly PropertyOption[] =
    of?.kind.kind === "select" || of?.kind.kind === "multi_select" ? of.kind.options : [];
  return options.find(({ id }) => id === option_id);
}

interface OfDatabase {
  workspace_id: WorkspaceId;
  page_id: PageId;
}

const database = (ask: Ask, { workspace_id, page_id }: OfDatabase) =>
  ask("GET /api/workspaces/{workspace_id}/databases/{page_id}", {
    path: { workspace_id, page_id },
  });

async function column(ask: Ask, path: OfDatabase, property_id: PropertyId | undefined) {
  return (await database(ask, path)).columns.find(({ id }) => id === property_id);
}

async function view(ask: Ask, path: OfDatabase, view_id: ViewId | undefined) {
  return (await database(ask, path)).views.find(({ id }) => id === view_id);
}

export const databases: { [Route in Here]: Again<Route> } = {
  "DELETE /api/workspaces/{workspace_id}/databases/{page_id}/columns/{property_id}": ({
    ask,
    input: { path },
  }) => database(ask, path),
  "DELETE /api/workspaces/{workspace_id}/databases/{page_id}/views/{view_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/properties/{property_id}": nothing,
  "DELETE /api/workspaces/{workspace_id}/properties/{property_id}/options/{option_id}": nothing,
  "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/columns/{property_id}": ({
    ask,
    input: { path },
  }) => database(ask, path),
  // Which rows a change of many took, only its first answer says.
  "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/rows": asked,
  "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/rows/{row_page_id}": asked,
  "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/views/{view_id}": ({
    ask,
    input: { path },
  }) => view(ask, path, path.view_id),
  "PATCH /api/workspaces/{workspace_id}/pages/{page_id}/properties/{property_id}": async ({
    ask,
    input: { path },
  }) => {
    const all = await itemsOf(
      ask("GET /api/workspaces/{workspace_id}/pages/{page_id}/properties", {
        path: { workspace_id: path.workspace_id, page_id: path.page_id },
      }),
    );
    return all.find((one) => one.id === path.property_id)?.now;
  },
  "PATCH /api/workspaces/{workspace_id}/properties/{property_id}": ({ ask, input: { path } }) =>
    property(ask, path.workspace_id, path.property_id),
  "PATCH /api/workspaces/{workspace_id}/properties/{property_id}/options/{option_id}": async ({
    ask,
    input: { path },
  }) => optionOf(await property(ask, path.workspace_id, path.property_id), path.option_id),
  "POST /api/workspaces/{workspace_id}/databases": ({ ask, input, made }) =>
    page(ask, input.path.workspace_id, idOf.page(made)),
  "POST /api/workspaces/{workspace_id}/databases/{page_id}/columns": ({ ask, input, made }) =>
    // One that was there before is made by nobody: the request names it.
    column(
      ask,
      input.path,
      input.body.column === "existing" ? input.body.property_id : idOf.property(made),
    ),
  "POST /api/workspaces/{workspace_id}/databases/{page_id}/count": never,
  "POST /api/workspaces/{workspace_id}/databases/{page_id}/rows": ({ ask, input, made }) =>
    page(ask, input.path.workspace_id, idOf.page(made)),
  "POST /api/workspaces/{workspace_id}/databases/{page_id}/search": never,
  "POST /api/workspaces/{workspace_id}/databases/{page_id}/views": ({ ask, input, made }) =>
    view(ask, input.path, idOf.view(made)),
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/database": ({ ask, input }) =>
    database(ask, input.path),
  "POST /api/workspaces/{workspace_id}/properties": ({ ask, input, made }) =>
    property(ask, input.path.workspace_id, idOf.property(made)),
  "POST /api/workspaces/{workspace_id}/properties/{property_id}/options": async ({
    ask,
    input: { path },
    made,
  }) => optionOf(await property(ask, path.workspace_id, path.property_id), idOf.option(made)),
  "POST /api/workspaces/{workspace_id}/properties/{property_id}/restore": ({
    ask,
    input: { path },
  }) => property(ask, path.workspace_id, path.property_id),
};
