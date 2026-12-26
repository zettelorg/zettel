import { describe, expect, it } from "vitest";

import { compileErrors } from "./compile";

/**
 * A control without a name is unusable with a screen reader. The primitives' types refuse the
 * ways to write one, so the mistake fails `check:types` and is never shipped.
 */
describe("the primitives refuse a control with no name", () => {
  const prelude = `
    import type { ReactNode } from "react";
    import type { ButtonProps, CheckboxProps, PopoverProps, TabListProps, TagProps } from "./ui";
    import type { IconButtonProps, SwitchProps, TextFieldProps } from "./ui";
    declare const icon: ReactNode;
    declare const trigger: React.ReactElement;
    declare const glyph: IconButtonProps["icon"];
  `;

  it.each([
    ["a button with text", `export const a: ButtonProps = { children: "Save" };`],
    [
      "an icon-only button with a label",
      `export const a: ButtonProps = { iconStart: icon, "aria-label": "Add" };`,
    ],
    ["a checkbox with a label", `export const a: CheckboxProps = { label: "Include subpages" };`],
    [
      "a checkbox whose label is hidden",
      `export const a: CheckboxProps = { label: "Select row", hideLabel: true };`,
    ],
    [
      "a popover with a heading",
      `export const a: PopoverProps = { trigger, title: "Share", children: null };`,
    ],
    [
      "a popover with a label",
      `export const a: PopoverProps = { trigger, "aria-label": "Share", children: null };`,
    ],
    ["a tab list with a label", `export const a: TabListProps = { "aria-label": "Views" };`],
    [
      "a tab list labelled by a heading",
      `export const a: TabListProps = { "aria-labelledby": "views-heading" };`,
    ],
    ["a plain tag", `export const a: TagProps = { children: "Sync" };`],
    [
      "a removable tag that says what it removes",
      `export const a: TagProps = { children: "Sync", onRemove() {}, removeLabel: "Remove tag Sync" };`,
    ],
  ])("accept %s", (_what, code) => {
    expect(compileErrors(prelude + code)).toEqual([]);
  });

  it.each([
    ["an icon-only button", `export const a: ButtonProps = { iconStart: icon };`],
    ["a button with nothing in it", `export const a: ButtonProps = {};`],
    ["a checkbox without a label", `export const a: CheckboxProps = {};`],
    [
      "a checkbox labelled only by children",
      `export const a: CheckboxProps = { children: "Include" };`,
    ],
    ["a switch without a label", `export const a: SwitchProps = {};`],
    ["an icon button without a label", `export const a: IconButtonProps = { icon: glyph };`],
    ["a text field without a label", `export const a: TextFieldProps = {};`],
    ["an untitled popover", `export const a: PopoverProps = { trigger, children: null };`],
    ["a tab list without a label", `export const a: TabListProps = {};`],
    [
      "a removable tag without a label for its button",
      `export const a: TagProps = { children: "Sync", onRemove() {} };`,
    ],
    [
      "a remove label on a tag that cannot be removed",
      `export const a: TagProps = { children: "Sync", removeLabel: "Remove" };`,
    ],
  ])("refuse %s", (_what, code) => {
    expect(compileErrors(prelude + code)).not.toEqual([]);
  });
});
