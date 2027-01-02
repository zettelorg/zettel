import { clearTimers } from "@/test/rest";

/**
 * Lets go of the editors that a test has closed. Their timers hold them: until they have run, which takes a turn of the event
 * loop, and until nobody has a note of them any more. A test that plays many rounds without this keeps every page of them,
 * about a megabyte for each, and a few thousand are more than Node has memory for.
 */
export async function freeEditors(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 0));
  clearTimers();
}
