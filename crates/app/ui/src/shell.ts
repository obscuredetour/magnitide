// The window's frame: whether the sidebar is showing, which the toolbar,
// the pages and the status bar all make room for.

import { status } from './library';
import { sidebarOpen } from './view';

/**
 * Whether the sidebar is on screen: turned on, with a library open to list.
 * It runs the window's full height, so everything else starts beside it
 * (`--side-w`, styles.css, by `data-sidebar` on the root).
 */
export const sidebarShown = () => sidebarOpen() && status().kind === 'ready';
