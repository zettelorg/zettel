/**
 * Class strings shared by more than one primitive. They are whole literals, because Tailwind
 * finds its classes by reading the source.
 */

/**
 * The layer of everything that floats over the page: dialogs, drawers, popovers, menus, selects
 * and tooltips, with their backdrops. They share it on purpose, so the one opened last is on top.
 */
export const overlayLayer = "z-(--layer-overlay)";

/** A floating surface: menus, selects, popovers. */
export const popupSurface =
  "rounded-md border border-line bg-surface text-sm text-ink shadow-md outline-none";

/** How a floating surface arrives and leaves: a short fade and a small scale from its anchor. */
export const popupMotion =
  "origin-(--transform-origin) transition-[opacity,scale] duration-(--dur-fast) data-starting-style:scale-[0.97] data-starting-style:opacity-0 data-ending-style:scale-[0.97] data-ending-style:opacity-0";

/** One row of a menu or a select list. */
export const menuRow =
  "flex min-h-control cursor-default items-center gap-2 rounded-sm px-2 py-1 outline-none select-none data-highlighted:bg-hover data-disabled:text-ink-faint data-disabled:opacity-60";

export const menuLabel = "px-2 pt-2 pb-1 text-xs font-semibold text-ink-faint";

export const menuSeparator = "mx-1 my-1 h-px bg-line";

/** The edge and fill of a text control, with its hover, focus, invalid and disabled states. */
export const controlField =
  "w-full rounded-sm border border-line-control bg-canvas text-sm text-ink transition-colors hover:border-ink-faint focus-visible:border-accent-text focus-visible:outline-2 focus-visible:-outline-offset-1 focus-visible:outline-accent-text data-invalid:border-danger data-invalid:focus-visible:outline-danger data-disabled:cursor-not-allowed data-disabled:bg-sunken data-disabled:opacity-60 pointer-coarse:text-body";

/** A one-line text control: `TextField` and whatever is built like one. */
export const textInput = `${controlField} h-field px-2.5`;

export const fieldLabel = "text-sm font-medium text-ink";

export const fieldHint = "text-xs text-ink-muted";

export const scrim =
  "fixed inset-0 z-(--layer-overlay) bg-scrim transition-opacity duration-(--dur-base) data-starting-style:opacity-0 data-ending-style:opacity-0";

/** Where a floating surface sits against its anchor. */
export type PopupSide = "top" | "bottom" | "left" | "right";
export type PopupAlign = "start" | "center" | "end";

/**
 * Where a dialog sits: a sheet at the bottom on narrow screens, above the bar that a phone has
 * there, and high in the window otherwise.
 */
export const overlayViewport =
  "fixed inset-0 z-(--layer-overlay) grid items-end justify-items-center px-2 pt-[max(0.5rem,var(--safe-top))] pb-[max(0.5rem,var(--safe-bottom))] shell:items-start shell:px-4 shell:pt-[11vh] shell:pb-4";

export const overlayPopup =
  "relative flex max-h-full w-full flex-col overflow-hidden rounded-lg border border-line bg-surface text-ink shadow-lg outline-none transition-[opacity,translate,scale] duration-(--dur-base) data-starting-style:translate-y-1.5 data-starting-style:scale-[0.985] data-starting-style:opacity-0 data-ending-style:translate-y-1.5 data-ending-style:scale-[0.985] data-ending-style:opacity-0";

export const overlayTitle = "text-lg leading-tight font-semibold text-balance";

/** The bar of actions at the bottom of a dialog. */
export const overlayFooter =
  "flex flex-wrap items-center justify-end gap-2 bg-sunken px-4.5 py-2.5";

/**
 * One row of the sidebar: a link of the shell, "New page", and whatever else stands there as a
 * row of its own. The router marks the link of the open screen as `data-status="active"`.
 */
export const sidebarRow =
  "flex h-row w-full min-w-0 shrink-0 items-center gap-2 rounded-sm px-1.5 text-left text-ink-muted hover:bg-hover hover:text-ink data-[status=active]:bg-selected data-[status=active]:font-semibold data-[status=active]:text-selected-ink";
