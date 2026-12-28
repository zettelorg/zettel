import { expect, test, type Page } from "@playwright/test";

import { FRAME, openHtml, openRunning, result, runHtml } from "./blocks-html-page.ts";
import { openAnother, openPage } from "./blocks-page.ts";
import { Sink } from "./support/sink.ts";

/**
 * Sources that try to get out of the frame they run in. Each says itself what it has reached, in the
 * element `#done`, once every one of its attempts has come to an end. The same source is also
 * opened as an ordinary page of another server: there each attempt succeeds, or the test would show
 * nothing.
 */
interface Attempt {
  what: string;
  /** The source, for an address that it tries to reach. */
  source: (to: string) => string;
  /** What reaches that address when nothing stops it. */
  freely: readonly string[];
}

const done = (code: string): string =>
  `<body><script>(async () => { const reached = []; ${code}
    document.body.insertAdjacentHTML("beforeend", "<p id=done></p>");
    document.getElementById("done").textContent = JSON.stringify(reached); })()</script>`;

/** Waits for an element that loads something, or is told that it may not. */
const loaded = `const loaded = (tag, set) => new Promise((resolve) => {
  const element = document.createElement(tag);
  element.onload = element.onerror = element.onloadeddata = resolve;
  Object.assign(element, set);
  document.body.append(element);
});`;

const attempts: Attempt[] = [
  {
    what: "asks another server with a script",
    source: (to) =>
      // A socket that is refused does not always say so, so it has the time of all others.
      done(`try { new WebSocket("${to.replace("http", "ws")}/socket").onopen = () => reached.push("socket"); } catch {}
        await fetch("${to}/fetch", { mode: "no-cors" }).then(() => reached.push("fetch"), () => 0);
        await new Promise((end) => {
          const request = new XMLHttpRequest();
          request.onloadend = end;
          request.open("GET", "${to}/xhr");
          request.send();
        });
        await new Promise((end) => {
          const events = new EventSource("${to}/events");
          events.onerror = () => { events.close(); end(); };
        });
        navigator.sendBeacon("${to}/beacon", "x");`),
    freely: ["/fetch", "/xhr", "/socket", "/events", "/beacon"],
  },
  {
    what: "asks for it with an element",
    source: (to) =>
      done(`${loaded}
        await loaded("img", { src: "${to}/img" });
        await loaded("script", { src: "${to}/script" });
        await loaded("link", { rel: "stylesheet", href: "${to}/style" });
        await loaded("video", { src: "${to}/video" });
        await new FontFace("a", "url(${to}/font)").load().catch(() => 0);`),
    freely: ["/img", "/script", "/style", "/video", "/font"],
  },
  {
    what: "opens a window, sends a form, saves a file",
    source: (to) =>
      done(`if (window.open("${to}/window") !== null) reached.push("window");
        const click = (set) => {
          const link = Object.assign(document.createElement("a"), set);
          document.body.append(link);
          link.click();
        };
        click({ href: "${to}/blank", target: "_blank" });
        click({ href: "data:text/plain,x", download: "x" });
        const form = Object.assign(document.createElement("form"), {
          action: "${to}/form", target: "_blank" });
        document.body.append(form);
        form.submit();`),
    freely: ["/window", "/blank", "/form?"],
  },
];

/** Whatever was on its way to the page has arrived. */
const settled = (page: Page) =>
  page.evaluate("new Promise((end) => requestAnimationFrame(() => setTimeout(end)))");

for (const { what, source, freely } of attempts) {
  test(`a source that ${what} reaches nobody`, async ({ page, context }) => {
    const sink = await Sink.open();
    try {
      const opened: string[] = [];
      await openRunning(page, source(sink.address));
      context.on("page", (other) => opened.push(other.url()));
      page.on("download", () => opened.push("a download"));
      await expect(result(page).locator("#done")).toHaveText("[]");
      await settled(page);
      expect(sink.heard).toEqual([]);
      expect(opened).toEqual([]);

      sink.page = source(sink.address);
      const free = await context.newPage();
      await free.goto(`${sink.address}/page`);
      for (const path of freely) await expect.poll(() => sink.heard).toContain(path);
    } finally {
      sink.close();
    }
  });
}

/** What of the page around it, and of this browser, a script gets hold of. */
const REACHES = {
  "the page around": "parent.document.title",
  "its address": "parent.location.href",
  "its storage": "parent.localStorage.length",
  "the element it is in": "frameElement.id",
  "the cookies": "document.cookie",
  "a storage": "localStorage.length",
  "a storage of the tab": "sessionStorage.length",
  "a database": 'indexedDB.open("x")',
  "a service worker": 'await navigator.serviceWorker.register("/x.js")',
  "a cache": 'await caches.open("x")',
  "a connection to a browser": "new RTCPeerConnection()",
  "the camera": "await navigator.mediaDevices.getUserMedia({ video: true })",
  "the clipboard": "await navigator.clipboard.readText()",
  "a question for the reader": 'prompt("Your password?").length',
  "the way of the whole window": 'top.location.href = "about:blank"',
  "a frame inside, with a script of its own":
    'document.body.append(Object.assign(document.createElement("iframe"), { srcdoc: "a" })); ' +
    'await 0; document.querySelector("iframe").id',
};

test("a script reaches nothing of the app and of its reader", async ({ page }) => {
  const dialogs: string[] = [];
  page.on("dialog", (dialog) => {
    dialogs.push(dialog.message());
    void dialog.dismiss();
  });
  const tries = Object.entries(REACHES).map(
    ([name, code]) => `try { ${code}; reached.push(${JSON.stringify(name)}); } catch {}`,
  );
  await openRunning(page, done(tries.join("\n")));
  await expect(result(page).locator("#done")).toHaveText("[]");
  await expect(result(page).locator("#done")).toBeVisible();
  expect(dialogs).toEqual([]);
  // The page around it is where it was, and is still that of Ana.
  await expect(page).toHaveURL(/\/p\//);
  await expect(page.getByRole("textbox", { name: "Page text" })).toBeVisible();
});

test("a frame can go nowhere, not even to the app itself", async ({ page }) => {
  const sink = await Sink.open();
  try {
    const ways = [
      `location = "${sink.address}/away?secret"`,
      `location = "/api/session"`,
      `location = "/"`,
      `location = "data:text/html,<script>new Image().src='${sink.address}/data'<\\/script>"`,
      `location = URL.createObjectURL(new Blob(["<script>new Image().src='${sink.address}/blob'<\\/script>"], { type: "text/html" }))`,
    ];
    const asked: string[] = [];
    await openPage(page);
    await page.evaluate(`window.refused = [];
      document.addEventListener("securitypolicyviolation", (event) =>
        window.refused.push(event.effectiveDirective))`);
    for (const [index, way] of ways.entries()) {
      if (index > 0) await openAnother(page);
      page.removeAllListeners("request");
      page.on("request", (request) => {
        if (request.frame() !== page.mainFrame()) asked.push(new URL(request.url()).pathname);
      });
      await runHtml(page, `<script>${way}</script>`);
      // The page around it is told that it was refused. Leaving it for a new page keeps the list.
      await expect
        .poll(() => page.evaluate("window.refused.length"), { message: way })
        .toBeGreaterThan(index);
    }
    expect(await page.evaluate("new Set(window.refused).size === 1 && window.refused[0]")).toBe(
      "frame-src",
    );
    expect(sink.heard).toEqual([]);
    expect(asked.filter((path) => !/^\/sandbox\/(html|still|probe)$/.test(path))).toEqual([]);
  } finally {
    sink.close();
  }
});

test("a source has no frame inside, whatever of the page it replaces", async ({ page }) => {
  // A frame would come with everything that this page has taken away for want of a policy.
  await openRunning(
    page,
    `<body><iframe srcdoc="a"></iframe><p id="done"></p>
     <div><template shadowrootmode="open"><iframe srcdoc="a"></iframe></template></div>
     <div id="host"></div><script>
       const add = (root) => {
         const frame = document.createElement("iframe");
         frame.srcdoc = "<p>inside</p>";
         root.append(frame);
       };
       const proto = Element.prototype;
       proto.matches = () => false;
       proto.querySelectorAll = () => [];
       proto.remove = () => undefined;
       Object.defineProperty(MutationRecord.prototype, "addedNodes", { get: () => [] });
       Object.defineProperty(NodeList.prototype, "length", { get: () => 0 });
       Array.prototype[Symbol.iterator] = function* () {};
       window.MutationObserver = class { observe() {} };
       Reflect.apply = () => undefined;
       add(document.body);
       add(document.getElementById("host").attachShadow({ mode: "closed" }));
       // Markup that asks for a shadow root in pieces, over the end of a script, and all at once.
       document.write("<div class=made><template shadow", "rootmode=open><iframe srcdoc=a></iframe></template></div>");
       document.write("<div class=made><template shadow");
     </script>rootmode=open><iframe srcdoc=a></iframe></template></div>
     <script>
       const names = [];
       for (const owner of [Document, Document.prototype, proto, ShadowRoot.prototype]) {
         for (const name in owner) if (/unsafe$/i.test(name) && owner[name]) names.push(name);
       }
       const made = document.querySelectorAll("div");
       let roots = 0;
       for (let n = 0; made[n]; n++) if (made[n].shadowRoot) roots++;
       document.getElementById("done").textContent = roots + " roots, " + names;
     </script>`,
  );
  await expect(result(page).locator("#done")).toHaveText("0 roots,");
  await settled(page);
  // The page of the app, the one frame of the block, and the one that asks the browser.
  expect(page.frames()).toHaveLength(3);
});

for (const address of ["/sandbox/html", "/sandbox/still", "/sandbox/probe"]) {
  test(`${address}, opened by itself, is an empty page of nobody`, async ({ page }) => {
    await openPage(page);
    const answer = await page.goto(address);
    expect(answer?.headers()["content-security-policy"]).toContain("sandbox allow-scripts;");
    expect(await page.evaluate("self.origin")).toBe("null");
    for (const name of ["document.cookie", "localStorage", "indexedDB.open('x')"]) {
      await expect(page.evaluate(name)).rejects.toThrow(/sandboxed|denied|SecurityError/);
    }
    await expect(page.locator("body")).toHaveText("");
  });
}

test("a source cannot cover the page, and what it shows stands under a head of ours", async ({
  page,
}) => {
  await openHtml(
    page,
    `<div style="position:fixed;inset:0;height:100000px;z-index:9999999">
       <form><h1>Zettel</h1><label>Password <input type="password"></label></form></div>
     <div style="height:100000px">`,
  );
  await expect(result(page).getByLabel("Password")).toBeVisible();
  const slider = page.getByRole("slider", { name: "Height" });
  await expect(slider).toHaveAttribute("aria-valuenow", "600");
  const head = await page.getByText("HTML", { exact: true }).boundingBox();
  const frame = await page.locator(FRAME).boundingBox();
  if (!head || !frame) throw new Error("The block is not drawn");
  expect(frame.height).toBeLessThanOrEqual(600);
  expect(head.y + head.height).toBeLessThanOrEqual(frame.y);
  await expect(page.locator(".blk-code")).toHaveCSS("overflow", "clip");
});
