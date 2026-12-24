// Shared button styles, so buttons side by side are the same height. Each
// has a fixed height and a border (transparent where it isn't seen): a border
// on only some of them made those 2px taller.

const base =
  'inline-flex cursor-pointer items-center justify-center gap-1.5 rounded-control border whitespace-nowrap disabled:cursor-default disabled:opacity-50';

/** The main action of a dialog: Save, Send, Import… */
export const primaryButton = `${base} h-8 border-transparent bg-accent px-4 text-sm font-semibold text-on-accent hover:brightness-110 disabled:hover:brightness-100`;

/** Other dialog actions: Cancel, Previous, Search… */
export const secondaryButton = `${base} h-8 border-line bg-element px-4 text-sm font-medium hover:bg-hover`;

/** A destructive main action: Move to Trash, Remove… */
export const dangerButton = `${base} h-8 border-transparent bg-danger px-4 text-sm font-semibold text-on-status hover:brightness-110`;

/**
 * What the toolbar's named buttons share (the page switch, the library, the
 * device, the Reading page's own), so they sit at one height in one size of
 * text: 30px tall, 13px.
 */
export const toolbarButton =
  'h-[30px] items-center rounded-control text-[13px] font-medium hover:bg-hover aria-expanded:bg-hover';

/** A row of the sidebar: All Books, a shelf, a device, the library. */
export const sidebarRow =
  'group flex h-7 w-full cursor-default items-center gap-2 rounded-control px-2 text-left text-sm outline-none hover:bg-hover focus-visible:ring-2 focus-visible:ring-focus aria-expanded:bg-hover aria-[current=true]:bg-highlight aria-[current=true]:text-accent';

/** A menu's button in the status bar: the library and the device, while the sidebar is hidden. */
export const statusButton =
  'flex h-5 min-w-0 cursor-default items-center gap-1.5 rounded-control px-1.5 text-[12.5px] hover:bg-hover hover:text-fg aria-expanded:bg-hover aria-expanded:text-fg';

/** An icon button in the status bar: the theme, settings. */
export const statusIcon =
  'grid h-5 w-6 cursor-default place-items-center rounded-control hover:bg-hover hover:text-fg aria-expanded:bg-hover aria-expanded:text-fg';

/** A menu that opens upward, for buttons along the window's bottom. */
export const menuAbove = 'top-auto! bottom-full mb-1.5';

/** Smaller actions inside forms and settings (as tall as their h-7 inputs). */
export const smallButton = `${base} h-7 border-line bg-element px-2.5 text-xs font-medium hover:bg-hover`;
