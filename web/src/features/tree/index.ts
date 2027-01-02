/**
 * The pages of a workspace: the tree in the sidebar, the changes to it, and what other screens
 * need of both.
 */
export { PagesLayout, WorkspacePages } from "./PagesLayout";
export { useInTree, useTree } from "./tree";
export type { TreeState } from "./store";
export { buildTree, type Tree, type TreeParent } from "./model";
// `treeActions` is the name other screens were promised. It is a hook: call it as one.
export { useTreeActions, useTreeActions as treeActions } from "./use-tree-actions";
export type {
  CreateInput,
  MoveConsent,
  MoveInput,
  MoveQuestion,
  TreeAction,
  TreeActions,
} from "./actions";
export { PagePicker, type PagePickerProps } from "./PagePicker";
export { AccessChangeConfirm, type AccessChangeConfirmProps } from "./AccessChangeConfirm";
export {
  asksToPublish,
  belowPage,
  PublicConfirm,
  unlessAskedToPublish,
  type PublicConfirmProps,
  type PublicPlace,
} from "./PublicConfirm";
export { pageIdOf, pagePath, pageRef } from "@/api/page-ref";
export { favoritesQuery, recentQuery, spacesQuery } from "./queries";
// For whatever lists pages outside the tree: a row's parts, and what things are called.
export { PageGlyph, RowTitle, signOf } from "./row-parts";
export {
  called,
  isOwnSpace,
  PLACE_DECIDES,
  PUBLIC,
  PUBLIC_MEANS,
  sentenceStart,
  SHARED_WITH_ME,
  spaceLabel,
  UNTITLED,
} from "./names";
export { copyPageLink } from "./copy-link";
export { mentionHash, mentionIn } from "./mention-link";
export { threadHash, threadIn } from "./thread-link";
export { usePlace, usePlaceState, useSpaces, type Place, type PlaceState } from "./places";
export { useNewPagePlaces, type NewPagePlace } from "./use-new-page";
export { usePageAnswers, type PageAnswer } from "./answers";
export { useWorkspaceEvents } from "./workspace-events";
export { countedPages, leftOutOfCopy } from "./names";
// A title that was typed and not saved: the field on the page keeps it as the one in the tree does.
export {
  copyTitle,
  copyTyped,
  dropTitle,
  KEPT_HERE,
  keepTitle,
  keptTitle,
  quoted,
  sayUnsavedTitle,
  type UnsavedTitle,
} from "./unsaved-titles";
