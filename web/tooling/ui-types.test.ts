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

/**
 * A dialog that nothing can open, or that nothing can close, is a dead end. So is a select whose
 * owner holds the value and never hears of a change.
 */
describe("the primitives refuse state that cannot change", () => {
  const prelude = `
    import type { AlertDialogProps, DialogProps, MenuProps, PopoverProps, SelectProps } from "./ui";
    declare const trigger: React.ReactElement;
    declare const onOpenChange: (open: boolean) => void;
    declare const options: readonly { value: "a" | "b"; label: string }[];
    const alert = { title: "Delete?", description: "For good.", confirmLabel: "Delete", onConfirm() {} };
  `;

  it.each([
    ["a dialog with a trigger", `export const a: DialogProps = { title: "Share", trigger };`],
    [
      "a dialog with a trigger that starts open",
      `export const a: DialogProps = { title: "Share", trigger, defaultOpen: true };`,
    ],
    [
      "a dialog held by its owner",
      `export const a: DialogProps = { title: "Share", open: true, onOpenChange };`,
    ],
    [
      "a dialog held by its owner, with a trigger too",
      `export const a: DialogProps = { title: "Share", trigger, open: false, onOpenChange };`,
    ],
    ["an alert dialog with a trigger", `export const a: AlertDialogProps = { ...alert, trigger };`],
    [
      "an alert dialog held by its owner",
      `export const a: AlertDialogProps = { ...alert, open: true, onOpenChange };`,
    ],
    [
      "a menu that reports its state",
      `export const a: MenuProps = { trigger, children: null, onOpenChange };`,
    ],
    [
      "a popover held by its owner",
      `export const a: PopoverProps = { trigger, title: "Share", children: null, open: true, onOpenChange };`,
    ],
    [
      "a select that holds its own value",
      `export const a: SelectProps<"a" | "b"> = { label: "Role", options, defaultValue: "a" };`,
    ],
    [
      "a select held by its owner",
      `export const a: SelectProps<"a" | "b"> = { label: "Role", options, value: "a", onValueChange() {} };`,
    ],
  ])("accept %s", (_what, code) => {
    expect(compileErrors(prelude + code)).toEqual([]);
  });

  it.each([
    ["a dialog that can never open", `export const a: DialogProps = { title: "Share" };`],
    [
      "a dialog that can never close",
      `export const a: DialogProps = { title: "Share", open: true };`,
    ],
    [
      "a dialog that only starts open, with nothing to open it again",
      `export const a: DialogProps = { title: "Share", defaultOpen: true };`,
    ],
    [
      "a dialog with both open and defaultOpen",
      `export const a: DialogProps = { title: "Share", trigger, open: true, defaultOpen: true, onOpenChange };`,
    ],
    ["an alert dialog that can never open", `export const a: AlertDialogProps = { ...alert };`],
    [
      "an alert dialog that can never close",
      `export const a: AlertDialogProps = { ...alert, open: true };`,
    ],
    [
      "a menu held open with no way to close it",
      `export const a: MenuProps = { trigger, children: null, open: true };`,
    ],
    [
      "a popover held open with no way to close it",
      `export const a: PopoverProps = { trigger, title: "Share", children: null, open: true };`,
    ],
    [
      "a select whose value can never change",
      `export const a: SelectProps<"a" | "b"> = { label: "Role", options, value: "a" };`,
    ],
    [
      "a select with both value and defaultValue",
      `export const a: SelectProps<"a" | "b"> = { label: "Role", options, value: "a", defaultValue: "b", onValueChange() {} };`,
    ],
    [
      "a select with a value it does not offer",
      `export const a: SelectProps<"a" | "b"> = { label: "Role", options, defaultValue: "c" };`,
    ],
  ])("refuse %s", (_what, code) => {
    expect(compileErrors(prelude + code)).not.toEqual([]);
  });
});

describe("the primitives refuse a control that looks alive and never moves", () => {
  const prelude = `
    import type { AppShellProps, CheckboxProps, SwitchProps, TabsProps } from "./ui";
    declare const onChange: (on: boolean) => void;
    const shell = { sidebar: null, topBar: null, children: null };
  `;

  it.each([
    [
      "a checkbox that holds its own state",
      `{ label: "Subpages", defaultChecked: true }`,
      "CheckboxProps",
    ],
    [
      "a checkbox held by its owner",
      `{ label: "Subpages", checked: true, onCheckedChange: onChange }`,
      "CheckboxProps",
    ],
    [
      "a checkbox that only shows a state",
      `{ label: "Subpages", checked: true, readOnly: true }`,
      "CheckboxProps",
    ],
    [
      "a switch held by its owner",
      `{ label: "Public", checked: false, onCheckedChange: onChange }`,
      "SwitchProps",
    ],
    ["tabs that hold their own state", `{ defaultValue: "table" }`, "TabsProps"],
    ["tabs held by their owner", `{ value: "table", onValueChange() {} }`, "TabsProps"],
    ["a shell that keeps its drawer", `{ ...shell }`, "AppShellProps"],
    [
      "a shell whose owner holds the drawer",
      `{ ...shell, sidebarOpen: false, onSidebarOpenChange: onChange }`,
      "AppShellProps",
    ],
  ])("accept %s", (_what, props, type) => {
    expect(compileErrors(`${prelude} export const a: ${type} = ${props};`)).toEqual([]);
  });

  it.each([
    [
      "a checkbox whose state can never change",
      `{ label: "Subpages", checked: true }`,
      "CheckboxProps",
    ],
    [
      "a checkbox with both checked and defaultChecked",
      `{ label: "Subpages", checked: true, defaultChecked: true, onCheckedChange: onChange }`,
      "CheckboxProps",
    ],
    ["a switch whose state can never change", `{ label: "Public", checked: true }`, "SwitchProps"],
    ["tabs whose selection can never change", `{ value: "table" }`, "TabsProps"],
    ["a shell whose drawer can never close", `{ ...shell, sidebarOpen: true }`, "AppShellProps"],
  ])("refuse %s", (_what, props, type) => {
    expect(compileErrors(`${prelude} export const a: ${type} = ${props};`)).not.toEqual([]);
  });
});
