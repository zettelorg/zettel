import { vi } from "vitest";

/**
 * The server's end of a WebSocket, in a test. `mockSockets()` replaces the browser's WebSocket and
 * returns every one the code opened, oldest first.
 */
export class MockSocket extends EventTarget {
  readonly url: string;
  /** How the code closed it, or `null` while it has not. */
  closedWith: number | null = null;

  constructor(url: string | URL) {
    super();
    this.url = String(url);
  }

  close(code = 1000): void {
    this.closedWith = code;
  }

  /** The connection is there. */
  accept(): void {
    this.dispatchEvent(new Event("open"));
  }

  /** The server sends `message`: text as it is, anything else as JSON. */
  deliver(message: unknown): void {
    const data = typeof message === "string" ? message : JSON.stringify(message);
    this.dispatchEvent(new MessageEvent("message", { data }));
  }

  /** The server, or the network, ends it. A browser reports a refused connection as 1006. */
  drop(code: number): void {
    this.dispatchEvent(new CloseEvent("close", { code }));
  }
}

export function mockSockets(): MockSocket[] {
  const opened: MockSocket[] = [];
  vi.stubGlobal(
    "WebSocket",
    class extends MockSocket {
      constructor(url: string | URL) {
        super(url);
        opened.push(this);
      }
    },
  );
  return opened;
}

/** Those that tell what happens in a workspace. The text of a page has a socket of its own. */
export function workspaceSockets(opened: readonly MockSocket[]): MockSocket[] {
  return opened.filter(({ url }) => url.endsWith("/events"));
}

/** Those for the text of a page, oldest first. A page that is opened anew has a new one. */
export function textSockets(opened: readonly MockSocket[]): MockSocket[] {
  return opened.filter(({ url }) => !url.endsWith("/events"));
}
