/** The head of a tree that was saved in parts: which build wrote it, when, and how much there is. */
export interface SavedTreeHead {
  buster: string;
  /** When the server last answered before it was written. */
  timestamp: number;
  complete: boolean;
  /** How many parts follow, and how many pages they hold in all. */
  parts: number;
  pages: number;
}
