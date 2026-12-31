/**
 * Everything of marked text, of comments on words, of links and of a block's menu that is drawn only when somebody marks
 * text, stands in a link or opens the menu, and with it what answers no key, paste or drop: the
 * tooltips of the editor's buttons, the head of a code block with its list of languages, and the lines
 * of the menus that open while typing. It is
 * fetched when a page has nothing else to do, or when it is first needed. Only `lazy.ts` asks for this file. Whatever else imported it, or one of
 * the files behind it, would put it back into the file of the editor itself.
 */
// This file is fetched by the editor, so the editor is loaded before it. Naming the editor here
// says so to the bundler: without it, what this file and the editor both use is cut out of the
// editor's file into a third one, which is larger than a file may be.
import "../../editor";

export { Tooltip, TooltipProvider } from "@/ui";

export { commentDrawing } from "../comments/drawing";
export { CodeHead } from "../code/CodeHead";
export { BlockMenuItems } from "../handle/BlockMenu";
export { MenuLines } from "../suggest/MenuLines";
export { FormatBar } from "./FormatBar";
export { LinkEditor } from "./LinkEditor";
