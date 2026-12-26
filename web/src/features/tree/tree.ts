/**
 * The pages of the open workspace, as far as they are loaded. Until the tree is built there is
 * only the state before the first answer; `ready`, with the tree, comes with it.
 */
export interface TreeState {
  status: "loading";
}

const loading: TreeState = { status: "loading" };

/** The tree of the workspace in the address. */
export function useTree(): TreeState {
  return loading;
}
