import type { DrawerPort, FromDrawer } from "@/ui/shown/diagram/protocol";

/**
 * In the place of the worker that draws diagrams, which a test has none of: the code of the worker
 * itself, in the thread of the test. Every test has it (`setup.ts`).
 */
export function spawn(): DrawerPort {
  let hear: ((said: FromDrawer) => void) | null = null;
  let isOpen = true;
  const say = (said: FromDrawer) => {
    if (isOpen) hear?.(said);
  };
  return {
    post: (message) => {
      if (message.is === "ping") {
        queueMicrotask(() => say({ is: "here" }));
        return;
      }
      void import("@/ui/shown/diagram/answer").then(async ({ answer }) => {
        say({ is: "begun" });
        say(await answer(message));
      });
    },
    listen: (on) => {
      hear = on;
    },
    close: () => {
      isOpen = false;
    },
  };
}
