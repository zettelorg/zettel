import { answer } from "./answer";
import type { FromDrawer, ToDrawer } from "./protocol";

/**
 * The worker that draws diagrams. The page's thread only sends a source and gets a picture or the
 * reason why there is none: one source at a time, since the page sends the next when it has its
 * answer. While the library is busy with a source this thread answers nothing, which is how the
 * page knows (`drawer.ts`).
 */

const say = (said: FromDrawer) => {
  self.postMessage(said);
};

self.addEventListener("message", ({ data }: MessageEvent<ToDrawer>) => {
  if (data.is === "ping") {
    say({ is: "here" });
    return;
  }
  say({ is: "begun" });
  void answer(data).then(say);
});
