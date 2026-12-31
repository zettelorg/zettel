import { asked, never, nothing, type Again, type Change } from "./done-before-kinds";
import type { Ask } from "./found-again";
import { itemsOf } from "./list";
import type {
  ChangeValues,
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

/** A property that the reader knows, by itself, wherever it stands: also a column of a database. */
async function property(ask: Ask, workspace_id: WorkspaceId, property_id: PropertyId | undefined) {
  if (property_id === undefined) return undefined;
  const { deleted_options: _, ...found } = await ask(
    "GET /api/workspaces/{workspace_id}/properties/{property_id}",
    { path: { workspace_id, property_id } },
  );
  return found;
}

function optionOf(of: Property | undefined, option_id: OptionId | undefined) {
  const options: readonly PropertyOption[] = of?.options ?? [];
  return options.find(({ id }) => id === option_id);
}

/** What a page has of its properties now, with their names. */
async function valuesOf(ask: Ask, workspace_id: WorkspaceId, page_id: PageId) {
  const all = await itemsOf(
    ask("GET /api/workspaces/{workspace_id}/pages/{page_id}/properties", {
      path: { workspace_id, page_id },
    }),
  );
  return all.map(({ id: property_id, name, value }) => ({ property_id, name, value }));
}

/** A row by itself, without what it was before. */
async function row(ask: Ask, workspace_id: WorkspaceId, page_id: PageId | undefined) {
  if (page_id === undefined) return undefined;
  const path = { workspace_id, page_id };
  const [page, values] = await Promise.all([
    ask("GET /api/workspaces/{workspace_id}/pages/{page_id}", { path }),
    valuesOf(ask, workspace_id, page_id),
  ]);
  return { ...page, values: values.filter(({ value }) => value !== null) };
}

/** The properties that a change of values names, by their ids or their names. */
function named({ values, add, remove }: ChangeValues) {
  return new Set([values, add, remove].flatMap((said) => Object.keys(said ?? {})));
}

interface OfDatabase {
  workspace_id: WorkspaceId;
  page_id: PageId;
}

const database = (ask: Ask, { workspace_id, page_id }: OfDatabase) =>
  ask("GET /api/workspaces/{workspace_id}/databases/{page_id}", {
    path: { workspace_id, page_id },
  });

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
  "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/rows/{row_page_id}": ({
    ask,
    input: { path },
  }) => row(ask, path.workspace_id, path.row_page_id),
  "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/views/{view_id}": async ({
    ask,
    input: { path },
  }) => {
    const now = await view(ask, path, path.view_id);
    return now && { view: now };
  },
  "PATCH /api/workspaces/{workspace_id}/pages/{page_id}/properties": async ({
    ask,
    input: { path, body },
  }) => {
    const [all, asked_about] = [await valuesOf(ask, path.workspace_id, path.page_id), named(body)];
    const values = all.filter(
      ({ property_id, name }) => asked_about.has(property_id) || asked_about.has(name),
    );
    return { id: path.page_id, values };
  },
  "PATCH /api/workspaces/{workspace_id}/properties/{property_id}": ({ ask, input: { path } }) =>
    property(ask, path.workspace_id, path.property_id),
  "PATCH /api/workspaces/{workspace_id}/properties/{property_id}/options/{option_id}": async ({
    ask,
    input: { path },
  }) => optionOf(await property(ask, path.workspace_id, path.property_id), path.option_id),
  "POST /api/workspaces/{workspace_id}/databases": ({ ask, input: { path }, made }) => {
    const page_id = idOf.page(made);
    return page_id === undefined ? never() : database(ask, { ...path, page_id });
  },
  "POST /api/workspaces/{workspace_id}/databases/{page_id}/columns": async ({
    ask,
    input: { path, body },
    made,
  }) => {
    const { columns } = await database(ask, path);
    // One that was there before is made by nobody: the request names it, by its id or its name.
    const wanted = idOf.property(made) ?? body.property;
    return columns.find(({ id, name }) => id === wanted || name === wanted);
  },
  "POST /api/workspaces/{workspace_id}/databases/{page_id}/rows": ({ ask, input, made }) =>
    row(ask, input.path.workspace_id, idOf.page(made)),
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
  "POST /api/workspaces/{workspace_id}/properties/{property_id}/options/{option_id}/restore":
    async ({ ask, input: { path } }) =>
      optionOf(await property(ask, path.workspace_id, path.property_id), path.option_id),
  "POST /api/workspaces/{workspace_id}/properties/{property_id}/restore": ({
    ask,
    input: { path },
  }) => property(ask, path.workspace_id, path.property_id),
};
