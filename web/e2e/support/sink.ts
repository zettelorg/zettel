import { createServer, type Server } from "node:http";

/**
 * Somebody else's server, which writes down whatever reaches it. The browser of the tests runs beside
 * the server of the app, so it is reached at `localhost` as well, and is another origin there.
 */
export class Sink {
  /** What was asked for, by its path. */
  readonly heard: string[] = [];
  /** How often anybody has connected to it, whether they then asked for something or not. */
  connected = 0;
  private readonly server: Server;
  /** The page it answers with at `/page`. */
  page = "";

  private constructor() {
    this.server = createServer((request, response) => {
      const path = request.url ?? "";
      if (path === "/page") {
        response.setHeader("content-type", "text/html").end(this.page);
        return;
      }
      this.heard.push(path);
      response.setHeader("access-control-allow-origin", "*").end("");
    });
    this.server.on("connection", () => {
      this.connected += 1;
    });
    this.server.on("upgrade", (request, socket) => {
      this.heard.push(request.url ?? "");
      socket.destroy();
    });
  }

  static async open(): Promise<Sink> {
    const sink = new Sink();
    await new Promise<void>((resolve) => {
      sink.server.listen(0, "127.0.0.1", resolve);
    });
    return sink;
  }

  get address(): string {
    const address = this.server.address();
    if (address === null || typeof address === "string") throw new Error("It does not listen");
    return `http://localhost:${address.port}`;
  }

  close(): void {
    this.server.closeAllConnections();
    this.server.close();
  }
}
