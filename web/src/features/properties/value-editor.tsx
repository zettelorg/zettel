import { ChoiceEditor } from "./choice-editor";
import { DateEditor } from "./date-editor";
import type { Editing } from "./editing";
import { readValue } from "./read";
import { TextEditor } from "./text-editor";

/** A property that is written, and no names in it have to be known. */
const nobody = { people: [], tags: [] };

export interface ValueEditorProps extends Editing {
  /** The cell: a list or a calendar opens beside it, and a field for text lies over it. */
  anchor: Element | null;
}

/** The editor for a value of any kind. A checkbox has none: it is pressed. */
export function ValueEditor(props: ValueEditorProps) {
  const { property } = props;
  const read = (text: string) => readValue(text, property, nobody);
  switch (property.kind) {
    case "text":
      return <TextEditor {...props} lines="several" read={read} />;
    case "number":
      return <TextEditor {...props} lines="one" mode="decimal" align="end" read={read} />;
    case "url":
      return <TextEditor {...props} lines="one" mode="url" read={read} />;
    case "date":
      // Whoever begins to type a date goes on typing it. Whoever opens the cell gets a calendar.
      if (props.start !== null) return <TextEditor {...props} lines="one" read={read} />;
      return <DateEditor {...props} />;
    case "select":
    case "multi_select":
    case "tags":
    case "person":
    case "relation":
      return <ChoiceEditor {...props} />;
    case "checkbox":
      return null;
  }
}
