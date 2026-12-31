import {
  AtSign,
  CalendarDays,
  CircleDot,
  FileSymlink,
  Hash,
  Link2,
  List,
  type LucideIcon,
  SquareCheck,
  Tag,
  Text,
} from "lucide-react";

import type { NewPropertyKind, PropertyKind } from "@/api/types";

/** What each kind of property is called, and the sign that it has wherever one is named. */
export const kinds: Record<PropertyKind, { name: string; hint: string; icon: LucideIcon }> = {
  text: { name: "Text", hint: "Any words", icon: Text },
  number: { name: "Number", hint: "To count and to compare", icon: Hash },
  checkbox: { name: "Checkbox", hint: "Yes or no", icon: SquareCheck },
  date: { name: "Date", hint: "A day, or several in a row", icon: CalendarDays },
  select: { name: "Select", hint: "One of a few options", icon: CircleDot },
  multi_select: { name: "Multi-select", hint: "Several options", icon: List },
  tags: { name: "Tags", hint: "The tags of the workspace", icon: Tag },
  person: { name: "Person", hint: "People of the workspace", icon: AtSign },
  relation: { name: "Relation", hint: "Other pages", icon: FileSymlink },
  url: { name: "URL", hint: "An address on the web", icon: Link2 },
};

/** The kinds that somebody can make, those that most people need first. */
export const newKinds = [
  "text",
  "select",
  "date",
  "checkbox",
  "number",
  "person",
  "multi_select",
  "url",
  "relation",
] as const satisfies readonly NewPropertyKind[];

/** Kinds with options that are made while typing. */
export const hasOptions = (kind: PropertyKind): boolean =>
  kind === "select" || kind === "multi_select";
