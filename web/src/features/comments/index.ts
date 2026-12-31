/**
 * Comments on a page: the threads about the page under its title, the button of the top bar with
 * the number of open threads, and the panel with all of them, with one, or with the field for a
 * comment on marked words. A page draws `CommentsButton` and `PageComments`, and gives its text
 * what `usePageComments` has for it. Everything behind them is fetched when a page has comments
 * or somebody asks for them.
 */
export {
  CommentsButton,
  PageComments,
  type CommentsButtonProps,
  type PageCommentsProps,
} from "./entry";
export { KeptComments } from "./kept";
export { useNamedInComments } from "./named";
export { type PageCommentsState, usePageComments } from "./use-comments";
