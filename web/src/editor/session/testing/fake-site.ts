import { vi } from "vitest";

import { parseId } from "@/api/boundary";
import type { PageSocketHandlers } from "@/api/page-socket";
import type { AccessLevel, PageId, PresentPerson } from "@/api/types";
import { pause } from "@/test/rest";
import { MockSocket } from "@/test/socket-mock";

import { COLLECT_MS } from "../unsettled";
import { ana, type Connect, FakeServer, type FakeServerOptions } from "./fake-server";

const OPEN = 1;
const CLOSED = 3;

/** A server for every page that is asked for, each with the two lines of a new page. */
export class FakeSite {
  who: PresentPerson = ana;
  level: AccessLevel = "edit";
  /** What a page that is opened for the first time is like. */
  options: FakeServerOptions = {};
  private readonly servers = new Map<PageId, FakeServer>();

  /** The server of a page. It is made when somebody asks for it. */
  server(page: PageId): FakeServer {
    const known = this.servers.get(page);
    if (known) return known;
    const server = new FakeServer(this.options);
    this.servers.set(page, server);
    return server;
  }

  /** The pages that anybody has connected to. */
  get pages(): PageId[] {
    return [...this.servers].flatMap(([page, { sockets }]) => (sockets.length > 0 ? [page] : []));
  }

  readonly connect: Connect = (workspace, page, on) =>
    this.server(page).as(this.who, this.level)(workspace, page, on);

  /** Resolves when nothing is on its way on any page. */
  async quiet(rest = true): Promise<void> {
    if (rest) await pause(COLLECT_MS + 10);
    for (let turn = 0; turn < 2; turn += 1) {
      for (const server of this.servers.values()) await server.quiet(false);
    }
  }

  /**
   * Takes the place of the browser's WebSocket: the socket of a page leads to that page's server
   * here, and every other socket is one that the test plays the server of, as `mockSockets()` has it.
   * Returns those others, oldest first.
   */
  install(): MockSocket[] {
    const others: MockSocket[] = [];
    const connect = this.connect;
    class Socket extends MockSocket {
      binaryType = "blob";
      readyState = 0;
      private readonly page: ReturnType<Connect> | null = null;

      constructor(url: string | URL) {
        super(url);
        const [, workspace, page] =
          /\/api\/workspaces\/([^/]+)\/pages\/([^/]+)\/socket$/.exec(this.url) ?? [];
        const ids = { workspace: parseId("WorkspaceId", workspace), page: parseId("PageId", page) };
        if (ids.workspace === null || ids.page === null) {
          others.push(this);
          return;
        }
        this.page = connect(ids.workspace, ids.page, this.handlers());
      }

      private handlers(): PageSocketHandlers {
        return {
          opened: () => {
            this.readyState = OPEN;
            this.accept();
          },
          frame: (bytes) => {
            const data = bytes.slice().buffer;
            this.dispatchEvent(new MessageEvent("message", { data }));
          },
          closed: (code) => {
            this.readyState = CLOSED;
            this.drop(code);
          },
        };
      }

      send(data: Uint8Array<ArrayBuffer>): void {
        this.page?.send(data);
      }

      override close(code = 1000): void {
        super.close(code);
        this.readyState = CLOSED;
        this.page?.close();
      }
    }
    vi.stubGlobal("WebSocket", Socket);
    return others;
  }
}
