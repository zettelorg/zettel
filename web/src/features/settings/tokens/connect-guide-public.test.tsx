// @vitest-environment-options { "url": "https://notes.example.org/" }
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it } from "vitest";

import { renderApp } from "@/test/render-app";

import {
  backup,
  choose,
  chooseProgram,
  chooseWhere,
  EVERYWHERE,
  openForm,
  path,
  secret,
  serve,
  W,
} from "./tokens-setup";

const WHICH = "Which program do you want to connect?";

// A server that the internet reaches, as claude.ai needs it.
it("tells claude.ai the address, and the token for both forms that its dialog has", async () => {
  const user = userEvent.setup();
  serve("member", { [`POST ${W}/tokens`]: () => ({ token: backup, secret }) });
  renderApp(path);
  const form = await openForm(user);
  await user.type(within(form).getByLabelText("Name"), "Backup script");
  await chooseWhere(user, form, EVERYWHERE);
  await user.click(within(form).getByRole("button", { name: "Create token" }));
  const dialog = await screen.findByRole("dialog", { name: "Copy your new token" });
  const guide = within(dialog).getByRole("region", { name: "Connect a program" });
  await chooseProgram(user, guide, "claude.ai");

  const steps = within(guide).getAllByRole("listitem");
  expect(steps.map((step) => within(step).getAllByRole("paragraph")[0]?.textContent)).toEqual([
    "On claude.ai, open the connectors, press “Add”, and then “Add custom connector”.",
    "Paste this as the address of the server, and press “Continue”.",
    "Say how it signs in: with the token, in one of two ways.",
    "Press “Add”, and then “Connect” if the connector shows it.",
  ]);
  expect(
    within(guide).getByRole("link", { name: "Open the connectors of claude.ai" }),
  ).toHaveAttribute("href", "https://claude.ai/customize/connectors");
  expect(within(guide).getByLabelText("Address")).toHaveValue(
    "https://notes.example.org/api/mcp?tools=all",
  );

  // With "API key", claude.ai writes "Authorization: Bearer" itself: the token goes in alone.
  expect(guide).toHaveTextContent(
    "If the dialog offers “API key”: choose it, and paste the token alone, the one from the field above, with nothing before it. Under “Send as”, choose “Authorization: Bearer”: claude.ai writes those words itself.",
  );
  // Without it, the header has a name and a value, and the value is sent as it is.
  expect(guide).toHaveTextContent(
    "If it offers no “API key”: choose “No sign-in”, open “Request headers” (under “Advanced” if you do not see it), choose the name “authorization”, and paste this as its value. Here the word Bearer is part of it.",
  );
  const value = within(guide).getByLabelText("Value of the header “authorization”");
  expect(value).toHaveValue("Bearer ztl_pat_…");
  await user.click(
    within(guide).getByRole("button", { name: "Copy Value of the header “authorization”" }),
  );
  expect(await navigator.clipboard.readText()).toBe(`Bearer ${secret}`);
  expect(value).toHaveValue("Bearer ztl_pat_…");
  // Never the name and the value in one, which claude.ai would send after "Bearer" or as a value.
  expect(within(guide).queryByLabelText("Header")).not.toBeInTheDocument();
  expect(guide).not.toHaveTextContent("Authorization: Bearer ztl_pat_");

  expect(guide).toHaveTextContent(
    "If yours looks different again, what counts is that claude.ai sends the header Authorization with the value Bearer, a space, and the token.",
  );
  expect(guide).toHaveTextContent(
    "These settings cannot be changed afterwards: to correct one, remove the connector and add it again.",
  );
  // Nothing says that it cannot be reached.
  expect(within(guide).queryByRole("note")).not.toBeInTheDocument();
});

it("says to a service on the internet nothing about not reaching this server", async () => {
  const user = userEvent.setup();
  serve("member");
  renderApp(path);
  await choose(user, "Backup script", "Connect a program…");
  const dialog = await screen.findByRole("dialog");
  await chooseProgram(user, dialog, "Another program or service");
  expect(within(dialog).getByLabelText("Address")).toHaveValue("https://notes.example.org/api/mcp");
  expect(dialog).not.toHaveTextContent("cannot reach");
  expect(within(dialog).getByRole("combobox", { name: WHICH })).toHaveTextContent(
    "Another program or service",
  );
});
