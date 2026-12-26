import { renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { WorkspaceEvent } from "@/api/types";
import { mockSockets } from "@/test/socket-mock";

import { useWorkspaceEvents } from "./events";
import { page_id, workspace_id } from "./testing";

describe("listening to a workspace", () => {
  it("hands every event to whoever listens, and stops with the screen", () => {
    const sockets = mockSockets();
    const heard: WorkspaceEvent[] = [];
    const { unmount } = renderHook(() =>
      useWorkspaceEvents(workspace_id, (event) => heard.push(event)),
    );
    expect(sockets).toHaveLength(1);
    expect(sockets[0]?.url).toContain(`/api/workspaces/${workspace_id}/events`);

    sockets[0]?.accept();
    sockets[0]?.deliver({ type: "ready" });
    sockets[0]?.deliver({ type: "pages_removed", page_ids: [page_id] });
    expect(heard).toEqual([{ type: "ready" }, { type: "pages_removed", page_ids: [page_id] }]);

    unmount();
    expect(sockets[0]?.closedWith).toBe(1000);
  });

  it("keeps one connection while the listener changes", () => {
    const sockets = mockSockets();
    const first = vi.fn();
    const second = vi.fn();
    const { rerender } = renderHook(({ on }) => useWorkspaceEvents(workspace_id, on), {
      initialProps: { on: first },
    });
    rerender({ on: second });
    sockets[0]?.accept();
    sockets[0]?.deliver({ type: "access_changed" });
    expect(sockets).toHaveLength(1);
    expect(first).not.toHaveBeenCalled();
    expect(second).toHaveBeenCalledWith({ type: "access_changed" });
  });
});
