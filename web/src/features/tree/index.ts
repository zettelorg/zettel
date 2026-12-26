/**
 * The pages of a workspace: the tree in the sidebar, the changes to it, and what other screens
 * need of both.
 */
export { PagesLayout } from "./PagesLayout";
export { useTree } from "./tree";
export type { TreeState } from "./store";
export type { Tree, TreeParent } from "./model";
// `treeActions` is the name other screens were promised. It is a hook: call it as one.
export { useTreeActions, useTreeActions as treeActions } from "./use-tree-actions";
export type { CreateInput, MoveInput, TreeAction, TreeActions } from "./actions";
export { PagePicker, type PagePickerProps } from "./PagePicker";
export { AccessChangeConfirm, type AccessChangeConfirmProps } from "./AccessChangeConfirm";
export { pageIdOf, pageRef } from "./page-ref";
export { favoritesQuery, recentQuery, spacesQuery } from "./queries";
export { useWorkspaceEvents } from "./workspace-events";
