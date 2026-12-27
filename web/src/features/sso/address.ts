import { useLocation } from "@tanstack/react-router";
import { useMemo } from "react";

import type { ProviderKey } from "@/api/types";

import { failureWords, type FailureWords } from "./failures";

/** The sign-in page itself, or the dialog above a page whose session has ended. */
export type Place = "page" | "dialog";

/** What the page reads from its own address. Anyone can write an address, so none of it is shown. */
export interface SignInAddress {
  /** `sso=…`: the last attempt through a provider failed, and the server says why in one word. */
  failure: FailureWords | null;
  /** `with=oidc`: start at this provider at once. A provider's own launcher opens this address. */
  with: ProviderKey | null;
  /**
   * `password`: show the password form, and send nobody anywhere. The address for a bad day. Where
   * passwords are for admins, only this one has the form, and one with a `failure` whose way on is
   * the password.
   */
  password: boolean;
  /** `signed_out`: the person has just signed out here. */
  signedOut: boolean;
}

/** Reads the part of an address after the path, with or without its `?`. */
export function readAddress(search: string): SignInAddress {
  const parameters = new URLSearchParams(search);
  const word = parameters.get("sso");
  const provider = parameters.get("with");
  return {
    failure: word === null ? null : failureWords(word),
    with: provider === "" ? null : provider,
    password: parameters.has("password"),
    signedOut: parameters.has("signed_out"),
  };
}

/**
 * The same for what is on screen. A dialog lies above some other page, whose address says nothing
 * about signing in, so it reads none of it.
 */
export function useSignInAddress(place: Place): SignInAddress {
  const search = useLocation({ select: ({ searchStr }) => searchStr });
  return useMemo(() => readAddress(place === "page" ? search : ""), [place, search]);
}
