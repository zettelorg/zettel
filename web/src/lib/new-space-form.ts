import { changeKeptForm, type KeptFields } from "./form-draft";

/** Who can open a new space from the start. */
export const openingOrder = ["everyone_edits", "everyone_views", "invited"] as const;

export const newSpaceForm = (workspace: string) => `new-space:${workspace}`;

/** What the form for a new space begins with. */
export const beginNewSpace = (kept: KeptFields) => ({
  name: kept.text("name", ""),
  icon: kept.text("icon", ""),
  opening: kept.choice("opening", openingOrder, "everyone_edits"),
});

/** The form begins with a name that somebody has typed elsewhere. */
export const nameNewSpace = (workspace: string, name: string) =>
  changeKeptForm(newSpaceForm(workspace), beginNewSpace, () => ({ name }));
