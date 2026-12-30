/**
 * The one server of the app, asked over the network as the browser of the system asks it. It is here, and not
 * beside the module, because nothing under src/ may send a request.
 */
import { request } from "node:http";
import { networkInterfaces } from "node:os";
import { afterEach, describe, expect, it } from "vitest";

import { listen, type Listener, type Told } from "../src/main/sign-in/listener.ts";

const STATE = "ab".repeat(32);
const CODE = "cd".repeat(32);

describe("the listener on this computer", () => {
  const open: Listener[] = [];
  afterEach(() => {
    for (const listener of open.splice(0)) listener.close();
  });

  async function started(): Promise<{ listener: Listener; told: Told[] }> {
    const told: Told[] = [];
    const listener = await listen(STATE, (what) => {
      told.push(what);
    });
    open.push(listener);
    return { listener, told };
  }

  /** The status and the text of an answer, or why there was none. */
  function ask(port: number, path: string, host = "127.0.0.1"): Promise<string> {
    return new Promise((resolve) => {
      const asking = request({ host, port, path, agent: false }, (response) => {
        const parts: Buffer[] = [];
        response.on("data", (part: Buffer) => parts.push(part));
        response.on("end", () => {
          resolve(`${String(response.statusCode)} ${Buffer.concat(parts).toString()}`);
        });
      });
      asking.on("error", (error) => {
        resolve("code" in error ? String(error.code) : error.message);
      });
      asking.end();
    });
  }

  it("goes on waiting after what is not its answer, and listens to nobody after its answer", async () => {
    const { listener, told } = await started();
    const good = `/?state=${STATE}&code=${CODE}`;
    for (const wrong of ["/", "/favicon.ico", `/?state=${"0".repeat(64)}&code=${CODE}`]) {
      expect(await ask(listener.port, wrong)).toBe("404 ");
    }
    expect(told).toEqual([]);

    const page = await ask(listener.port, good);
    expect(page).toContain("200 ");
    expect(page).toContain("You can close this tab.");
    expect(page, "the code is on no page").not.toContain(CODE);
    expect(told).toEqual([{ kind: "code", code: CODE }]);
    expect(await ask(listener.port, good)).toBe("ECONNREFUSED");
    expect(told).toHaveLength(1);
  });

  it("listens to nobody once it is closed", async () => {
    const { listener, told } = await started();
    listener.close();
    expect(await ask(listener.port, `/?state=${STATE}&code=${CODE}`)).toBe("ECONNREFUSED");
    expect(told).toEqual([]);
  });

  it("takes a port that the system chose, and is on no other address of this computer", async () => {
    const [one, two] = [await started(), await started()];
    expect(one.listener.port).toBeGreaterThanOrEqual(1024);
    expect(one.listener.port).not.toBe(two.listener.port);
    const others = Object.values(networkInterfaces())
      .flatMap((addresses) => addresses ?? [])
      .filter(({ internal, family }) => !internal && family === "IPv4")
      .map(({ address }) => address);
    for (const other of others) {
      expect(await ask(one.listener.port, "/", other), other).toBe("ECONNREFUSED");
    }
  });
});
