import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";

import { exportUrl } from "./export";

const workspace = testId("WorkspaceId", 1);

describe("the address of an export", () => {
  it("is the route of what is exported, with the content that was chosen", () => {
    const space = testId("SpaceId", 2);
    const page = testId("PageId", 3);
    expect(exportUrl(workspace, { what: "workspace" }, "markdown")).toBe(
      `/api/workspaces/${workspace}/export?format=markdown`,
    );
    expect(exportUrl(workspace, { what: "space", space }, "html")).toBe(
      `/api/workspaces/${workspace}/spaces/${space}/export?format=html`,
    );
    expect(exportUrl(workspace, { what: "page", page }, "html")).toBe(
      `/api/workspaces/${workspace}/pages/${page}/export?format=html`,
    );
  });
});
