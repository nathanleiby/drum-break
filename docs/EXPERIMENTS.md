# Experiments

UI and practice ideas we've tried, what happened, and where they stand. Anything here
that's still in the app is behind a toggle (usually Advanced View) so it can be revisited
without a code change. Add an entry when you turn something off, so the reasoning isn't
lost.

Status: **off** (in the app, disabled by default) · **removed** · **kept**.

## Shading the beat being played (off)

*Advanced View → UI → "Shade the beat being played"* (`Flags::highlight_current_beat`,
drawn in `sheet.rs`).

A faint playhead-colored band behind the whole column of the 8th note under the playhead.
The idea was to make "where am I" readable at a glance, especially on the staff.

**Why it's off:** the band jumps from cell to cell instead of moving smoothly, so it reads
as constant flashing in peripheral vision while you're trying to watch the notes. The
playhead line already moves continuously and carries the same information.

**Might revisit:** a band that slides with the playhead (not snapped), or only shading on
quarter notes / downbeats so it changes less often.

## Highlighting the count being played (off)

*Advanced View → UI → "Highlight the count being played"*
(`Flags::highlight_current_count`, `draw_counts` in `sheet.rs`).

The "1 & 2 & ..." count under the playhead sits in a playhead-colored pill (added in
692959e).

**Why it's off:** same stepping motion as the beat shading, one cell at a time, so it adds
to the flicker. With the beat shading off it's less of a problem, so it's worth trying on
its own.

**Might revisit:** only highlighting quarter-note counts, or the bar's "1".
