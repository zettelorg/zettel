import type { WorkspaceId } from "./types";

/**
 * The query keys of the settings of the assistant, for the admins of the server and those of a
 * workspace. They are apart from `keys.ts`, which every first page loads, because only the screens
 * of these settings need them.
 */
export const assistantSettingsKeys = {
  ofServer: ["admin", "assistant"] as const,
  /** Which model reads the pages for search by meaning. */
  meaning: ["admin", "meaning"] as const,
  /** Below `keys.assistant`: whatever makes that one outdated reaches the settings, too. */
  ofWorkspace: (w: WorkspaceId) => ["w", w, "assistant", "settings"] as const,
};
