import type { AiDestination } from "./types";

/** Where text goes, for whoever decides about it or whose text it is: "api.example.org". */
export function hostOf({ origin }: AiDestination): string {
  return origin.replace(/^https?:\/\//, "");
}

/** Whose machine that is, as a whole sentence. */
export function whose({ place }: AiDestination): string {
  switch (place) {
    case "outside":
      return "That is outside of this server: whoever runs it gets the text.";
    case "own_network":
      return "That is in the network of this server. Whoever runs it decides where the text goes from there.";
  }
}
