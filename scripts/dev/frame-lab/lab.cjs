// What a browser does with a frame whose page allows one path of another site, when the frame tries to be
// somewhere else. `docs/embeds.md` has the answers of the three engines and says how to run this.
//
// It needs the browsers of Playwright, which the image of the browser tests has, and no network:
//
//   docker run --rm --network none -e NODE_PATH=/web/node_modules -v "$PWD/scripts/dev/frame-lab:/lab:ro" \
//     --entrypoint node zettel-e2e:dev /lab/lab.cjs
//
// Three servers on this machine: the page (which has the policy and the frame), a site that the policy allows one
// path of, and another site that it does not name. Each case is one way for the frame to leave its path. Written
// down for each is whether the request reached the other address, and what the frame showed in the end.
const { createServer } = require("node:http");
const { chromium, firefox, webkit } = require("@playwright/test");

const SANDBOX = "allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox";
const PAGE = 8100;
const SITE = 8200;
const ELSEWHERE = 8300;
const at = (port) => `http://localhost:${port}`;

/** What reached the site and the other site, by path. */
let heard = [];

const html = (body) => `<!doctype html><meta charset="utf-8"><body>${body}</body>`;
const marker = (name) => html(`<p id="where">${name}</p>`);

/** The pages of the site whose path `/embed/` (and `/exact.html`) the policy allows. */
function site(path, query) {
  const to = query.get("to") ?? "";
  switch (path) {
    case "/embed/ok":
      return { body: marker("allowed") };
    case "/embed/deeper/ok":
      return { body: marker("allowed, deeper") };
    case "/exact.html":
      return { body: marker("allowed, exact") };
    case "/other":
      return { body: marker("another path") };
    case "/outside/script":
    case "/embed/script":
      return {
        body: html(
          `<p id="where">before</p><script>setTimeout(() => location.assign(${JSON.stringify(to)}), 50)</script>`,
        ),
      };
    case "/embed/link":
      return { body: html(`<p id="where">before</p><a id="go" href="${to}">go</a>`) };
    case "/embed/refresh":
      return {
        body: `<!doctype html><meta http-equiv="refresh" content="0;url=${to}"><p id="where">before</p>`,
      };
    case "/embed/redirect":
      return { status: 302, location: to };
    case "/embed/top":
      return {
        body: html(
          `<p id="where">before</p><script>try { top.location = ${JSON.stringify(to)} } catch (error) { document.getElementById("where").textContent = "refused" }</script>`,
        ),
      };
    case "/embed/form":
      return {
        body: html(
          `<p id="where">before</p><form id="f" action="${to}"><input name="q" value="1"></form><script>setTimeout(() => document.getElementById("f").submit(), 50)</script>`,
        ),
      };
    case "/embed/popup":
      return {
        body: html(`<p id="where">before</p><a id="go" href="${to}" target="_blank">go</a>`),
      };
    case "/embed/open":
      return {
        body: html(
          `<p id="where">before</p><button id="go" onclick="window.open(${JSON.stringify(to).replaceAll('"', "'")})">go</button>`,
        ),
      };
    // In a tab of its own, which a frame opened: it reaches for the tab of the page around that frame.
    case "/mover":
      return {
        body: html(
          `<p id="where">a new tab</p><script>try { window.opener.top.location = ${JSON.stringify(to)} } catch (error) { document.title = error.name }</script>`,
        ),
      };
    default:
      return { status: 404, body: marker("nothing") };
  }
}

function serve(port, answer) {
  const server = createServer((request, response) => {
    const url = new URL(request.url ?? "/", at(port));
    const {
      status = 200,
      body = "",
      location,
      policy,
      opener,
    } = answer(url.pathname, url.searchParams);
    if (port !== PAGE) heard.push(`${port === SITE ? "site" : "elsewhere"} ${url.pathname}`);
    if (location !== undefined) response.setHeader("location", location);
    if (policy !== undefined) response.setHeader("content-security-policy", policy);
    if (opener) response.setHeader("cross-origin-opener-policy", opener);
    response.writeHead(status, { "content-type": "text/html; charset=utf-8" }).end(body);
  });
  return new Promise((resolve) => server.listen(port, "127.0.0.1", () => resolve(server)));
}

/** The page with the policy, and one frame at `src`. With `opener` it also has that `Cross-Origin-Opener-Policy`. */
const page = (_path, query) => ({
  opener: query.get("opener"),
  policy: `default-src 'none'; frame-src ${at(SITE)}/embed/ ${at(SITE)}/exact.html`,
  body: html(
    `<p>The page</p><iframe id="frame" sandbox="${SANDBOX}" referrerpolicy="no-referrer" src="${query.get("src")}"></iframe>`,
  ),
});

const other = `${at(SITE)}/other`;
const away = `${at(ELSEWHERE)}/embed/ok`;
const through = (how, to) => `${at(SITE)}/embed/${how}?to=${encodeURIComponent(to)}`;
const mover = `${at(SITE)}/mover?to=${encodeURIComponent(other)}`;

/** Each case: where the frame starts, what is done in it, and the request that tells whether it got out. */
const CASES = [
  { name: "an allowed path", src: `${at(SITE)}/embed/ok`, wants: "site /embed/ok" },
  {
    name: "below an allowed path",
    src: `${at(SITE)}/embed/deeper/ok`,
    wants: "site /embed/deeper/ok",
  },
  { name: "an allowed file", src: `${at(SITE)}/exact.html`, wants: "site /exact.html" },
  {
    name: "another path of the site, as the address of the frame",
    src: other,
    wants: "site /other",
  },
  { name: "another site, as the address of the frame", src: away, wants: "elsewhere /embed/ok" },
  {
    name: "a script of the frame goes to another path of its site",
    src: through("script", other),
    wants: "site /other",
  },
  {
    name: "a script of the frame goes to another site",
    src: through("script", away),
    wants: "elsewhere /embed/ok",
  },
  {
    name: "a link in the frame is pressed, to another path of its site",
    src: through("link", other),
    press: true,
    wants: "site /other",
  },
  {
    name: "a link in the frame is pressed, to another site",
    src: through("link", away),
    press: true,
    wants: "elsewhere /embed/ok",
  },
  {
    name: "the frame's page refreshes itself to another path of its site",
    src: through("refresh", other),
    wants: "site /other",
  },
  {
    name: "the site redirects to another path of itself",
    src: through("redirect", other),
    wants: "site /other",
  },
  {
    name: "the site redirects to another site",
    src: through("redirect", away),
    wants: "elsewhere /embed/ok",
  },
  {
    name: "the site redirects to another path of itself, and a script there goes on to a third",
    src: through("redirect", `${at(SITE)}/outside/script?to=${encodeURIComponent(other)}`),
    wants: "site /other",
  },
  {
    name: "the frame sends the whole tab elsewhere",
    src: through("top", other),
    wants: "site /other",
    top: true,
  },
  {
    name: "the frame sends a form",
    src: through("form", `${at(SITE)}/embed/ok`),
    wants: "site /embed/ok",
  },
  {
    name: "a link in the frame opens a new tab",
    src: through("popup", other),
    press: true,
    wants: "site /other",
    tab: true,
  },
  {
    name: "a tab that a script of the frame opens sends the tab of the page elsewhere",
    src: through("open", mover),
    press: true,
    wants: "site /other",
    top: true,
    tab: true,
  },
  {
    name: "the same, where the page says Cross-Origin-Opener-Policy: same-origin",
    src: through("open", mover),
    opener: "same-origin",
    press: true,
    wants: "site /other",
    top: true,
    tab: true,
  },
];

async function one(browser, it) {
  heard = [];
  const context = await browser.newContext();
  const tab = await context.newPage();
  const opened = [];
  context.on("page", (new_tab) => opened.push(new_tab));
  await tab.goto(
    `${at(PAGE)}/?src=${encodeURIComponent(it.src)}${it.opener ? `&opener=${it.opener}` : ""}`,
  );
  const frame = tab.frameLocator("#frame");
  if (it.press) {
    await frame
      .locator("#go")
      .click({ timeout: 3000 })
      .catch(() => {});
  }
  // Nothing says that a browser has refused something, so this waits as long as a page of this machine takes.
  await tab.waitForTimeout(1500);
  const shown = await frame
    .locator("#where")
    .textContent({ timeout: 1000 })
    .catch(() => "(no page of the site)");
  // The first request of a case that begins on the site is that beginning, not what was asked for.
  const start = `site ${new URL(it.src).pathname}`;
  const after =
    heard.indexOf(start) === -1
      ? heard
      : heard.slice(heard.indexOf(start) + (start === it.wants ? 0 : 1));
  const reached = after.includes(it.wants);
  const where = it.top
    ? ` The tab is at ${new URL(tab.url()).port === String(PAGE) ? "the page" : tab.url()}.`
    : "";
  const tabs = it.tab ? ` New tabs: ${opened.length}.` : "";
  await context.close();
  return `${reached ? "reached" : "not reached"}; the frame shows: ${shown}.${where}${tabs}`;
}

async function main() {
  const servers = await Promise.all([
    serve(PAGE, page),
    serve(SITE, site),
    serve(ELSEWHERE, (path) => ({
      body: marker(path === "/embed/ok" ? "another site" : "nothing"),
    })),
  ]);
  const results = {};
  for (const [name, engine] of [
    ["Chromium", chromium],
    ["Firefox", firefox],
    ["WebKit", webkit],
  ]) {
    const browser = await engine.launch();
    results[name] = { version: browser.version() };
    for (const it of CASES) {
      results[name][it.name] = await one(browser, it).catch(
        (error) => `failed: ${error.message.split("\n")[0]}`,
      );
    }
    await browser.close();
  }
  for (const it of CASES) {
    process.stdout.write(`\n${it.name}\n`);
    for (const name of Object.keys(results))
      process.stdout.write(`  ${name}: ${results[name][it.name]}\n`);
  }
  process.stdout.write(
    `\n${Object.keys(results)
      .map((name) => `${name} ${results[name].version}`)
      .join(", ")}\n`,
  );
  for (const server of servers) server.close();
}

main().catch((error) => {
  process.stderr.write(`${error.stack}\n`);
  process.exitCode = 1;
});
