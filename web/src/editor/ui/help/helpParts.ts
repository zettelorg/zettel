/**
 * Everything of help with the text but the way to it. Only `lazy.ts` asks for this file.
 */
// As in `format/formatParts.ts`: the editor is loaded before it, and the bundler has to know.
import "../../editor";

export { helpDrawing } from "./drawing";
export { HelpCard } from "./HelpCard";
