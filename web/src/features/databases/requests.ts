import { sayPlace, sayRestore } from "@/api/place";
import { request } from "@/api/request";
import type { RowSpot } from "@/api/rows";
import type { Seen, SeenRows } from "@/api/seen";
import type {
  ChangePage,
  ChangeValues,
  MoveRow,
  NewRow,
  PageId,
  PagesWere,
  SearchRows,
  WorkspaceId,
} from "@/api/types";

const W = "/api/workspaces/{workspace_id}";
const D = `${W}/databases/{page_id}`;

/** What the screens of one database ask of the server and send to it. */
export function requestsOf(workspace_id: WorkspaceId, page_id: PageId) {
  const path = { workspace_id, page_id };
  const of = (row: PageId) => ({ workspace_id, page_id: row });
  return {
    search: (body: SearchRows) => request(`POST ${D}/search`, { path, body }),
    make: (body: NewRow) => request(`POST ${D}/rows`, { path, body }),
    move: (row_page_id: PageId, body: Seen<MoveRow>) =>
      request(`PATCH ${D}/rows/{row_page_id}`, { path: { ...path, row_page_id }, body }),
    /** Several rows, one behind the other. */
    moveMany: (rows: readonly PageId[], spot: RowSpot) =>
      request(`POST ${W}/pages/move`, {
        path: { workspace_id },
        query: { public: "ask" },
        body: {
          ...sayPlace({
            parent: { in: "page", page_id },
            order: spot.to === "after" ? { to: "after", page_id: spot.row } : spot,
          }),
          page_ids: [...rows],
          // They stay in their database, and with that with its readers.
          access_change: "ask",
        },
      }),
    /** Pages go back to where they stood together. */
    moveBack: (body: PagesWere) =>
      request(`POST ${W}/pages/move`, {
        path: { workspace_id },
        query: { public: "ask" },
        body: { ...body, access_change: "ask" },
      }),
    changeMany: (body: SeenRows) => request(`PATCH ${D}/rows`, { path, body }),
    change: (row: PageId, body: Seen<ChangeValues>) =>
      request(`PATCH ${W}/pages/{page_id}/properties`, { path: of(row), body }),
    values: (row: PageId) => request(`GET ${W}/pages/{page_id}/properties`, { path: of(row) }),
    page: (row: PageId) => request(`GET ${W}/pages/{page_id}`, { path: of(row) }),
    edit: (row: PageId, body: ChangePage) =>
      request(`PATCH ${W}/pages/{page_id}`, { path: of(row), body }),
    trash: (rows: readonly PageId[]) =>
      request(`POST ${W}/trash`, { path: { workspace_id }, body: { page_ids: [...rows] } }),
    restore: (rows: readonly PageId[]) =>
      request(`POST ${W}/pages/restore`, {
        path: { workspace_id },
        query: { public: "ask" },
        body: { ...sayRestore({ to: "original" }), page_ids: [...rows] },
      }),
  };
}

export type Requests = ReturnType<typeof requestsOf>;
