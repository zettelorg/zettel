import type { AiDestination, AiModel, AiTools, AiTrouble } from "@/api/types";

/** What went wrong at the provider, and what to do about it. */
export const troubles: Record<AiTrouble, string> = {
  not_reached:
    "Nothing answered at this address, or not in time. Look at the address, and whether the server can reach it: in a container, localhost is the container itself.",
  address_not_allowed:
    "The name in the address leads to a place where no provider can be: where a cloud gives out the credentials of a machine, or an address that stands for no machine.",
  leads_outside:
    "The address is one of this server's own network, but its name leads to an address that is not. If the provider is outside, enter its address with https. In a network with IPv6 alone, the machine needs an address of IPv6.",
  key_refused: "The provider refused the key, or asks for one and got none.",
  no_credit: "The account at the provider has nothing left. Add credit there.",
  busy: "The provider has too much to do right now. Try again in a few minutes.",
  model_unknown:
    "The provider does not know this model, or the address has a part too much or too little. Most end with /v1.",
  bad_answer:
    "Something answered, but not the way a provider does. Look at the address and at the kind of provider.",
  refused: "The provider refused for a reason of its own.",
};

/** Where text goes, for whoever decides about it: "api.example.org". */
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

export const toolWords: Record<AiTools, string> = {
  yes: "Can look things up",
  no: "Cannot look things up",
  unknown: "Not checked",
};

const number = new Intl.NumberFormat("en");

export const tokens = (count: number) => number.format(count);

/** With less, a model searches and reads short pages, and has hardly room for more. */
const LITTLE = 8_000;

/** How much a model reads at once. */
export function readsWords({ context_tokens: context }: AiModel): string {
  return context === null
    ? "Not known"
    : `${tokens(context)} tokens${context < LITTLE ? ", too few for most questions" : ""}`;
}
