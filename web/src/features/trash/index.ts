export { TrashPage } from "./pages";

// What takes a page out of the trash or deletes it for good, for the screen of a trashed page.
export { ChoosePlace, type ChoosePlaceProps, type NoWayBack } from "./restore";
export {
  called,
  restoreAsk,
  useDeleteForGood,
  useRestore,
  type Restore,
  type RestoreEvents,
  type RestoreQuestion,
  type Restoring,
} from "./use-trash";
