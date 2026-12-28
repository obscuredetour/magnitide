# Pagebound

Sends the reading your e-reader recorded to [Pagebound](https://pagebound.co):
each book's progress, a day at a time, from Magnitide's reading log. A
library action on the plugin API (0.2: `reading`, `secrets`, a trigger).

**Not yet tried against a real account.** The sign-in, shelf and progress
calls are written from ShelfSync's and have only been tested on made-up
answers; the book search has been tried live. Expect the first real run to
turn something up; the plugin's log (Settings › Plugins) has each call's
status and what Pagebound said when it refused.

## What it does

Plugins › Pagebound has:

- **Sign In…** asks for your email and, in a masked field, your password.
  The password goes to Pagebound's sign-in once and isn't kept; what's
  kept, in the system keychain, is the refresh token the sign-in returns.
- **Review and Sync…** matches the books you've read lately to Pagebound's
  (asking when the search isn't sure), lists the books with what it would
  send for each, and sends the ones you leave ticked. A book you untick is
  held back, from Sync Now too, until you tick it at a later review. A
  book read to the end that isn't on a shelf starts unticked.
- **Sync Now** sends without asking. It's what runs by itself when the
  reading log gains reading (an e-reader plugged in, statistics arriving
  over Wi-Fi), and it does nothing until you've been through Review and
  Sync once. Books it can't match wait for the next review.
- **Day Starts At…** sets the hour a reading day begins (4 by default), so
  a sitting that runs past midnight counts as the day it started.
- **Sign Out** deletes the token.

## What gets sent

For each book, where each day's reading ended, as a percent (and the page
that percent is of Pagebound's edition, when it knows the length).

- Progress never goes backwards. Days that end no further than Pagebound
  already has are skipped, so days you logged by hand are left alone and
  only what's missing after them is filled in.
- **Send Each Day** sends an update per day, dated that day, oldest first,
  with only the last one going to your feed. **Send Latest Only** sends
  where each book stands now, dated the day you last read it. Review asks
  which when there's more than one day; Sync Now does what you chose last.
- A book that isn't on a shelf is added to Currently Reading, started on
  the first day you read it; one you were interested in or had paused is
  moved there. A book that's Finished or Did Not Finish on Pagebound is
  left alone.
- Nothing is marked finished, and no notes or reviews are posted.

Kept in the plugin's settings: your email, which Pagebound book each of
the log's books is, how far each was last sent, and your choices.

## Open questions

Things only a real account will answer:

- Whether Pagebound keeps the `date` of an update that isn't today's. If it
  stamps them all today, use Send Latest Only.
- Whether `no_broadcast` keeps an update out of the feed.
- What `format` a new book should have (ShelfSync sends `print`; this does
  too).

## Thanks

Pagebound has no public API. This speaks the one its website uses, as
[ShelfSync](https://github.com/Lyfts/ShelfSync) (MIT) by Lyfts worked it
out for KOReader: which calls, in what order, with what in them. It can
break whenever the site changes, and Pagebound hasn't said it's welcome.
The two keys in the source are the website's own public client keys, the
same for everyone.

- Build: `scripts/build-plugin.sh plugins/pagebound-sync` (from the
  Magnitide repository) → `target/plugins/pagebound-sync.mgp`; add it in
  Settings › Plugins.
- Test: `cargo test` in this folder checks what gets sent and how the
  requests are written; `cargo test -p magnitide-plugins-wasm the_pagebound`
  runs the built plugin as far as it goes without the network.
