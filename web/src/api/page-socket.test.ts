import { describe, expect, it, vi } from "vitest";

import { testId } from "@/test/ids";
import { mockSockets } from "@/test/socket-mock";

import { openPageSocket } from "./page-socket";

const workspace = testId("WorkspaceId", 1);
const page = testId("PageId", 2);

function open() {
  const sockets = mockSockets();
  const on = { opened: vi.fn(), frame: vi.fn<(bytes: Uint8Array) => void>(), closed: vi.fn() };
  const socket = openPageSocket(workspace, page, on);
  const [server] = sockets;
  if (server === undefined) throw new Error("no socket was opened");
  const sent: unknown[] = [];
  Object.assign(server, { readyState: 0, send: (data: unknown) => sent.push(data) });
  const accept = () => {
    Object.assign(server, { readyState: 1 });
    server.accept();
  };
  return { socket, server, on, sent, accept };
}

describe("the socket of a page", () => {
  it("is the page's own address on the server that sent this app, and binary", () => {
    const { server } = open();
    expect(server.url).toBe(`ws://localhost:3000/api/workspaces/${workspace}/pages/${page}/socket`);
    expect(server).toHaveProperty("binaryType", "arraybuffer");
  });

  it("says when it is open, and hands every frame on as bytes", () => {
    const { server, on, accept } = open();
    expect(on.opened).not.toHaveBeenCalled();
    accept();
    expect(on.opened).toHaveBeenCalledTimes(1);
    server.dispatchEvent(new MessageEvent("message", { data: Uint8Array.of(0x64, 1, 2).buffer }));
    expect(on.frame).toHaveBeenCalledWith(Uint8Array.of(0x64, 1, 2));
  });

  it("hands a text message on as a frame that nobody can read", () => {
    const { server, on, accept } = open();
    accept();
    server.deliver("hello");
    expect(on.frame).toHaveBeenCalledWith(new Uint8Array());
  });

  it("sends bytes once it is open, and drops them before: only a Join may be first", () => {
    const { socket, sent, accept } = open();
    socket.send(Uint8Array.of(1));
    expect(sent).toEqual([]);
    accept();
    socket.send(Uint8Array.of(2));
    expect(sent).toEqual([Uint8Array.of(2)]);
  });

  it("tells the code it was closed with", () => {
    const { server, on } = open();
    server.drop(4409);
    expect(on.closed).toHaveBeenCalledWith(4409);
  });

  it("says nothing more once its owner has closed it", () => {
    const { socket, server, on, accept } = open();
    accept();
    socket.close();
    expect(server.closedWith).toBe(1000);
    server.dispatchEvent(new MessageEvent("message", { data: new ArrayBuffer(1) }));
    server.drop(1006);
    expect(on.frame).not.toHaveBeenCalled();
    expect(on.closed).not.toHaveBeenCalled();
  });
});
