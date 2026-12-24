/**
 * A hairline along the top of a scrolling page, there only once it has
 * scrolled: the toolbar above has no line of its own, so this marks where
 * what's scrolled away goes under it. The first child of the scrolling
 * element, which must be positioned.
 *
 * No listener: the line stays at the top (sticky), and a strip of the page's
 * colour that scrolls away with the content covers it until then.
 */
export function ScrollLine() {
  return (
    <>
      <div class="pointer-events-none sticky top-0 z-2 h-0" aria-hidden="true">
        <div class="h-px bg-line" />
      </div>
      <div class="pointer-events-none absolute inset-x-0 top-0 z-3 h-px bg-bg" aria-hidden="true" />
    </>
  );
}
