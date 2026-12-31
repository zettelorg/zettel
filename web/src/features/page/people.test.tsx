import { describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/react";

import type { PersonEntry } from "@/editor";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aWorkspace } from "@/test/people";
import { family } from "@/test/sharing";

import { offeredTo, searchPeople } from "./people";
import { addressOf, open, plan, serve, titleField, W } from "./testing";

const person = (n: number, name: string): PersonEntry => ({
  id: testId("UserId", n),
  name,
  hint: `${n}`,
});

describe("the people that words find", () => {
  const all = [person(1, "Cy Bell"), person(2, "Ben"), person(3, "Ana Bell"), person(4, "Bella")];
  const found = (query: string) => searchPeople(all, query).map(({ name }) => name);

  it("have every word in their names, and those that begin with the first one come first", () => {
    expect(found("bell")).toEqual(["Bella", "Ana Bell", "Cy Bell"]);
    expect(found("BELL an")).toEqual(["Ana Bell"]);
    expect(found("dora")).toEqual([]);
  });

  it("are the first ones by name without words, and never so many that no page is in view", () => {
    expect(found("")).toEqual(["Ana Bell", "Bella", "Ben", "Cy Bell"]);
    const many = Array.from({ length: 30 }, (_, n) => person(n, `Person ${n}`));
    expect(searchPeople(many, "per").length).toBeLessThan(10);
  });
});

describe("who may be offered", () => {
  const seen = [person(2, "Ben")];

  it("is for a member whom the server lists, and until it has whom they see anyway", () => {
    for (const role of ["member", "admin", "owner"] as const) {
      expect(offeredTo(role, family, seen).map(({ name }) => name)).toEqual(
        family.map(({ display_name }) => display_name),
      );
      expect(offeredTo(role, undefined, seen)).toEqual(seen);
    }
  });

  it("is for a guest nobody whom they do not see, whatever list is left from before", () => {
    expect(offeredTo("guest", family, seen)).toEqual(seen);
  });
});

describe("who is asked for", () => {
  it("is the members of the workspace", async () => {
    const served = serve({ more: { [`GET ${W}/members`]: () => listOf(family) } });
    await open(addressOf(plan), served);
    await titleField();
    await waitFor(() => expect(served.api.calls(`GET ${W}/members`)).not.toHaveLength(0));
  });

  it("is nobody for a guest, whom the server would refuse", async () => {
    const served = serve({ me: { workspaces: [aWorkspace({ role: "guest" })] } });
    await open(addressOf(plan), served);
    expect(await screen.findByRole("heading", { level: 1 })).toBeInTheDocument();
    await titleField();
    expect(served.api.calls(`GET ${W}/members`)).toHaveLength(0);
  });
});
