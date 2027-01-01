/**
 * The view of a page moves only when somebody has asked for that, and a browser moves it for every `focus()` that does not
 * say otherwise. So the focus is given, and an element scrolled to, by the functions of two files, each of which says by
 * its name what becomes of the view.
 */
export const VIEW_DOORS = ["src/lib/focus.ts", "src/editor/focusText.ts"];

const INSTEAD = {
  focus:
    "It moves the view to whatever gets the focus. Use focusStill or focusShown from @/lib/focus, and focusText for the text of a page.",
  scrollIntoView:
    "Use bringIntoView or leadThere from @/lib/focus. A change to the text says so itself: tr.scrollIntoView().",
};

/** @param {string} name */
const called = (name) =>
  `MemberExpression.callee:matches([property.name='${name}'][computed=false], [property.value='${name}'])`;

/** @type {import("eslint").Rule.RuleModule} */
const throughDoor = {
  meta: { type: "problem", schema: [], messages: INSTEAD },
  create: (context) => {
    /**
     * @param {keyof typeof INSTEAD} messageId
     * @returns {(node: import("eslint").Rule.Node) => void}
     */
    const refuse = (messageId) => (node) => context.report({ node, messageId });
    return {
      [`CallExpression > ${called("focus")}`]: refuse("focus"),
      // A transaction of ProseMirror and a chain of Tiptap take nothing, and ask for a move.
      [`CallExpression[arguments.length>0] > ${called("scrollIntoView")}`]:
        refuse("scrollIntoView"),
    };
  },
};

export const viewRules = { rules: { "through-door": throughDoor } };
