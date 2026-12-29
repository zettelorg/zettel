import type { DrawerPort, FromDrawer } from "./protocol";

/**
 * A worker of this browser with the library that draws. This is the one place that starts it. It
 * throws where there are no workers.
 */
export function spawn(): DrawerPort {
  const worker = new Worker(new URL("./worker.ts", import.meta.url), {
    type: "module",
    name: "diagrams",
  });
  return {
    post: (message) => {
      worker.postMessage(message);
    },
    listen: (on, failed) => {
      worker.addEventListener("message", ({ data }: MessageEvent<FromDrawer>) => {
        on(data);
      });
      worker.addEventListener("error", failed);
      worker.addEventListener("messageerror", failed);
    },
    close: () => {
      worker.terminate();
    },
  };
}
