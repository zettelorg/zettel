/**
 * Comments on a page: the threads about the page under its title, the button of the top bar with
 * the number of open threads, and the panel with all of them. A page draws `CommentsButton` and
 * `PageComments`, and holds whether the panel is open. Everything behind them is fetched when a
 * page has comments or somebody asks for them.
 */
export {
  CommentsButton,
  PageComments,
  type CommentsButtonProps,
  type PageCommentsProps,
} from "./entry";
