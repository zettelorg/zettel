/**
 * Starts the app as it was packaged, once, and looks at it from outside. Nothing can drive a packaged app:
 * the switches that would let a program do so are off (`fuses.ts`), and the app refuses the rest. So a
 * stand-in server says what its page saw, and a proxy says whom the app asked.
 *
 *   node scripts/smoke.ts <the program of the installed app>
 */
import { spawn, type ChildProcess } from "node:child_process";
import { mkdtemp, writeFile } from "node:fs/promises";
import { createServer, request, type Server } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { SEEN, standIn, type StandIn } from "../e2e/support/stand-in.ts";
import { ServerAddress } from "../src/main/server.ts";
import { NONE, print, remember, STORE_FILE } from "../src/main/store.ts";
import { MEMBERS } from "../src/shared/bridge.ts";

import { fusesOf } from "./fuses.ts";
import { unsealed } from "./sealed.ts";
import { run, version } from "./steps.ts";

/** How long a state may take to come. A packaged app on a busy machine needs a while to start. */
const PATIENCE_MS = 120_000;

function fail(what: string): never {
  throw new Error(`the packaged app: ${what}`);
}

function same(a: unknown, b: unknown): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

/** Waits until something is there, and says what was awaited if it never comes. */
async function until<Found>(
  what: string,
  look: () => Found | null | Promise<Found | null>,
): Promise<Found> {
  const end = Date.now() + PATIENCE_MS;
  for (;;) {
    const found = await look();
    if (found !== null) return found;
    if (Date.now() > end) fail(`${what}: not in ${PATIENCE_MS / 1000} seconds`);
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
}

/** A proxy that passes on what is for the stand-in server, and writes down whom else it was asked for. */
async function proxyFor(
  server: StandIn,
): Promise<{ port: number; asked: string[]; proxy: Server }> {
  const asked: string[] = [];
  const proxy = createServer((incoming, outgoing) => {
    const target = new URL(incoming.url ?? "");
    asked.push(target.host);
    if (target.origin !== server.origin) {
      outgoing.writeHead(502).end();
      return;
    }
    const { method, headers } = incoming;
    const passed = request(target, { method, headers }, (answer) => {
      outgoing.writeHead(answer.statusCode ?? 502, answer.headers);
      answer.pipe(outgoing);
    });
    passed.on("error", () => outgoing.destroy());
    incoming.pipe(passed);
  });
  // A request for `https`, or for anything that is not a page.
  proxy.on("connect", (incoming, socket) => {
    asked.push(incoming.url ?? "");
    socket.end("HTTP/1.1 502 Bad Gateway\r\n\r\n");
  });
  await new Promise<void>((resolve) => {
    proxy.listen(0, "127.0.0.1", resolve);
  });
  const address = proxy.address();
  if (address === null || typeof address === "string") fail("the proxy has no port");
  return { port: address.port, asked, proxy };
}

/** What a page of the stand-in told its server about itself. */
function seenAt(server: StandIn, path: string): unknown {
  const told = server.asked.find(
    ({ path: asked, body }) => asked === SEEN && body.includes(`"at":"${path}"`),
  );
  return told === undefined ? null : JSON.parse(told.body);
}

/** The titles of the windows on this screen, where the system tells them to a program without asking. */
async function titles(app: ChildProcess): Promise<string | null> {
  if (process.platform === "linux") {
    return (await run("xwininfo", ["-root", "-tree"], { quiet: true })).out;
  }
  if (process.platform === "win32") {
    const ask = `(Get-Process -Id ${String(app.pid)}).MainWindowTitle`;
    return (await run("powershell", ["-NoProfile", "-Command", ask], { quiet: true })).out;
  }
  return null;
}

function start(
  program: string,
  given: readonly string[],
): { app: ChildProcess; err: () => string } {
  const app = spawn(program, given, { stdio: ["ignore", "ignore", "pipe"] });
  const parts: Buffer[] = [];
  app.stderr.on("data", (part: Buffer) => parts.push(part));
  return { app, err: () => Buffer.concat(parts).toString("utf8") };
}

/**
 * Ends the app and waits until it is gone. It is not asked to end: an app that shows a window with a
 * question does not answer that, and this program would wait for it for ever.
 */
async function stop(app: ChildProcess): Promise<void> {
  if (app.exitCode === null && app.signalCode === null) {
    const gone = new Promise<void>((resolve) => {
      app.once("exit", () => {
        resolve();
      });
    });
    app.kill("SIGKILL");
    await gone;
  }
  // A process that the app started may hold on to what it writes to for a moment longer.
  app.stderr?.destroy();
}

async function dataFor(origins: readonly string[]): Promise<string> {
  const data = await mkdtemp(join(tmpdir(), "zettel-desktop-smoke-"));
  let servers = NONE;
  for (const origin of origins) {
    const address = ServerAddress.remembered(origin);
    if (address === null) fail(`${origin} is no address`);
    [servers] = remember(servers, address);
  }
  await writeFile(join(data, STORE_FILE), print(servers));
  return `--user-data-dir=${data}`;
}

/** The switches are in the program as `sealed.ts` says them, whatever `fuses.ts` asked for. */
async function checkFuses(program: string): Promise<void> {
  const wrong = unsealed(await fusesOf(program));
  if (wrong.length > 0) fail(`its fuses are not as sealed.ts has them: ${wrong.join(", ")}`);
}

async function checkVersion(program: string): Promise<void> {
  // A program that does not know the word would start as the app, and never end.
  const { code, out } = await run(program, ["--version"], { quiet: true, within: PATIENCE_MS });
  if (code !== 0 || out.trim() !== version()) fail(`--version said "${out.trim()}"`);
}

/** The chosen server gets the bridge and nothing of the computer, and nobody else is asked anything. */
async function checkServer(program: string): Promise<void> {
  const server = await standIn();
  const { port, asked, proxy } = await proxyFor(server);
  const data = await dataFor([server.origin]);
  // Everything goes through the proxy, this machine too, so that it sees all of it.
  const through = [
    `--proxy-server=http://127.0.0.1:${String(port)}`,
    "--proxy-bypass-list=<-loopback>",
  ];
  const { app } = start(program, [data, ...through]);
  try {
    const page = await until("the page of the server", () => seenAt(server, "/"));
    const wanted = {
      at: "/",
      members: [...MEMBERS].sort(),
      version: version(),
      node: "undefined,undefined,undefined,undefined",
    };
    if (!same(page, wanted)) fail(`a page of the server saw ${JSON.stringify(page)}`);

    // A second start hands over to the first and ends. One that does not would be an app of its own,
    // which stays: it is ended, and has no code.
    const second = await run(program, [data, ...through, "--capture"], {
      quiet: true,
      within: PATIENCE_MS,
    });
    if (second.code !== 0) fail(`a second start ended with ${String(second.code)}`);
    await until("quick capture", () => seenAt(server, "/capture"));

    const others = asked.filter((host) => host !== new URL(server.origin).host);
    if (others.length > 0) fail(`it asked ${[...new Set(others)].join(", ")}`);
  } finally {
    await stop(app);
    proxy.closeAllConnections();
    proxy.close();
    await server.close();
  }
}

/** The screen that chooses a server works from inside the package: its title has the version in it. */
async function checkPicker(program: string): Promise<void> {
  const { app } = start(program, [await dataFor([])]);
  try {
    if ((await titles(app)) === null) return;
    await until("the screen that chooses a server", async () => {
      const shown = (await titles(app)) ?? "";
      return shown.includes(`Zettel ${version()}`) ? true : null;
    });
  } finally {
    await stop(app);
  }
}

/** A packaged app is not steered by another program. */
async function checkRefusal(program: string): Promise<void> {
  const { app, err } = start(program, [await dataFor([]), "--remote-debugging-port=0"]);
  try {
    await until("the refusal", () =>
      err().includes("Zettel does not start with --remote-debugging-port") ? true : null,
    );
  } finally {
    await stop(app);
  }
}

const [program] = process.argv.slice(2);
if (program === undefined) fail("name its program");
await checkFuses(program);
await checkVersion(program);
await checkServer(program);
await checkPicker(program);
await checkRefusal(program);
process.stdout.write(`the packaged app at ${program} is as it has to be\n`);
