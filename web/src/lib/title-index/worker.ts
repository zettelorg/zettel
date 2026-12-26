import { Engine } from "./engine";
import type { FromWorker, ToWorker } from "./protocol";
import init, { TitleIndex, TitleRow, Visit } from "./wasm/zettel_find.js";
import compiled from "./wasm/zettel_find_bg.wasm?url";

/**
 * The worker that holds the titles of a workspace. The page's thread only sends titles and
 * questions; reading the compiled matcher, building the index and searching all happen here.
 */

const send = (message: FromWorker<string>) => {
  self.postMessage(message);
};

/** The matcher broke, or never loaded. After that its memory is not to be used again. */
function fail(error: unknown): void {
  console.error("The title index stopped:", error);
  send({ type: "failed" });
  self.close();
}

const engine = init({ module_or_path: compiled }).then(
  () => new Engine({ TitleIndex, TitleRow, Visit }),
);
engine.catch(fail);

/** Messages are handled in the order they came, also those that came before the matcher was read. */
let turn: Promise<unknown> = engine;

self.addEventListener("message", ({ data }: MessageEvent<ToWorker<string>>) => {
  turn = turn
    .then(async () => {
      for (const message of (await engine).handle(data)) send(message);
    })
    .catch(fail);
});
