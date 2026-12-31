import { sayRestore } from "@/api/place";
import { request } from "@/api/request";
import type {
  ChangePage,
  ChangeRows,
  ChangeValues,
  MoveRow,
  NewRow,
  PageId,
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
    move: (row_page_id: PageId, body: MoveRow) =>
      request(`PATCH ${D}/rows/{row_page_id}`, { path: { ...path, row_page_id }, body }),
    changeMany: (body: ChangeRows) => request(`PATCH ${D}/rows`, { path, body }),
    change: (row: PageId, body: ChangeValues) =>
      request(`PATCH ${W}/pages/{page_id}/properties`, { path: of(row), body }),
    values: (row: PageId) => request(`GET ${W}/pages/{page_id}/properties`, { path: of(row) }),
    page: (row: PageId) => request(`GET ${W}/pages/{page_id}`, { path: of(row) }),
    edit: (row: PageId, body: ChangePage) =>
      request(`PATCH ${W}/pages/{page_id}`, { path: of(row), body }),
    trash: (row: PageId) => request(`POST ${W}/pages/{page_id}/trash`, { path: of(row) }),
    restore: (row: PageId) =>
      request(`POST ${W}/pages/{page_id}/restore`, {
        path: of(row),
        query: { public: "ask" },
        body: sayRestore({ to: "original" }),
      }),
  };
}

export type Requests = ReturnType<typeof requestsOf>;
