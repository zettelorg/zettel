/**
 * A change that is sent to the server, and how its failure is said: for every screen that changes
 * something, in the settings or in a workspace.
 */
export {
  couldNotAsk,
  outcomeWords,
  READ_AFTER_MS,
  useChange,
  type ChangeOptions,
  type Failure,
} from "./change";
export { Failures } from "./failures";
export { useNamesToAdd, type Added } from "./names-to-add";
export { showAtOnce } from "./optimistic";
export {
  problemIn,
  refusals,
  refusalsAbout,
  said,
  shownHere,
  type ProblemWords,
  type Refusals,
  type RefusalsAbout,
} from "./refusals";
export { inviteId, tokenId, useRemake } from "./remake";
export { TypedBefore } from "./typed-before";
