import { describe, expect, it } from "vitest";

import { readAddress } from "./address";
import { eraseStored } from "@/lib/storage";

import { automaticProvider, choseToStay, rememberStay, type Arrival } from "./automatic";
import { aProvider, methods } from "./testing";

const places = ["page", "dialog"] as const;
const addresses = ["", "?sso=cancelled", "?signed_out=true", "?password"] as const;
const marks = [false, true] as const;

const table = places.flatMap((place) =>
  addresses.flatMap((search) => marks.map((signedOut) => ({ place, search, signedOut }))),
);

const redirecting = methods({ redirect_to: "oidc" });

function arrival(changes: Partial<Arrival> & { search?: string } = {}): Arrival {
  const { search = "", ...rest } = changes;
  return {
    place: "page",
    address: readAddress(search),
    signedOut: false,
    formCameFirst: false,
    stayed: false,
    methods: redirecting,
    ...rest,
  };
}

describe("going to the provider without being asked", () => {
  it.each(table)(
    "in the $place, at /login$search, signed out before: $signedOut",
    ({ place, search, signedOut }) => {
      const going = automaticProvider(arrival({ place, search, signedOut }));
      const only = place === "page" && search === "" && !signedOut;
      expect(going).toEqual(only ? aProvider() : null);
    },
  );

  it("happens in exactly one of all these cases", () => {
    const going = table.filter((row) => automaticProvider(arrival(row)) !== null);
    expect(going).toEqual([{ place: "page", search: "", signedOut: false }]);
  });

  it("happens on the way to another page as well: that is where most visits begin", () => {
    expect(automaticProvider(arrival({ search: "?next=%2Fw%2Ffamily" }))).toEqual(aProvider());
  });

  it("does not happen when the password form came up before the server answered: somebody may be typing", () => {
    expect(automaticProvider(arrival({ formCameFirst: true }))).toBeNull();
    expect(automaticProvider(arrival({ formCameFirst: true, search: "?with=oidc" }))).toBeNull();
  });

  it("does not happen in a tab where somebody said to stay", () => {
    expect(automaticProvider(arrival({ stayed: true }))).toBeNull();
    expect(automaticProvider(arrival({ stayed: true, search: "?with=oidc" }))).toBeNull();
  });

  it("remembers that for the tab, until somebody signs in and the browser's notes are erased", () => {
    expect(choseToStay()).toBe(false);
    rememberStay();
    expect(choseToStay()).toBe(true);
    expect(window.localStorage.length).toBe(0);
    eraseStored();
    expect(choseToStay()).toBe(false);
  });

  it("does not happen on a server that is not set up for it", () => {
    expect(automaticProvider(arrival({ methods: methods() }))).toBeNull();
  });

  it("does not happen for a provider the server does not offer", () => {
    const gone = methods({ redirect_to: "oidc", providers: [] });
    expect(automaticProvider(arrival({ methods: gone }))).toBeNull();
    expect(automaticProvider(arrival({ methods: methods(), search: "?with=saml" }))).toBeNull();
  });

  describe("with ?with=oidc, the address a provider's launcher opens", () => {
    it("starts at once, also where the server would not go by itself", () => {
      expect(automaticProvider(arrival({ methods: methods(), search: "?with=oidc" }))).toEqual(
        aProvider(),
      );
    });

    it.each(["?with=oidc&sso=cancelled", "?with=oidc&signed_out=true", "?with=oidc&password"])(
      "waits at %s",
      (search) => {
        expect(automaticProvider(arrival({ methods: methods(), search }))).toBeNull();
      },
    );

    it("waits in the dialog, and after somebody signed out in this browser", () => {
      const search = "?with=oidc";
      expect(automaticProvider(arrival({ search, place: "dialog" }))).toBeNull();
      expect(automaticProvider(arrival({ search, signedOut: true }))).toBeNull();
    });
  });
});
