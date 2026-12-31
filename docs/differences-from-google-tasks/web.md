# Web app: differences from Google Tasks (web)

This is the list of every difference that remains between the Prio web app (`apps/web`) and Google Tasks on the web, with the reason for each. Nothing here is an unnoticed gap: each item was seen and either chosen on purpose or accepted as not worth its cost.

## What was compared, and how

The sample data was created with the CLI and synced into the web app. Prio (a production build served by `npm run preview`) was opened in a Chrome tab next to Google Tasks, in a test Google account and browser profile. The comparison followed `prio-reference/checklist.md`, screen by screen, over two rounds. Prio was checked in dark and light. Google could only be observed in dark, because the test profile follows the OS dark setting. Gaps from the first round were fixed in batches (shell, cards, menus and dialogs, pickers) and the second round compared again. What is listed below is what was still different after round 2.

Google's light theme was checked against the Tasks panel in Gmail (light), which uses the same colours as Prio's light theme: accent #0B57D0, text #1F1F1F, secondary text and icons #444746, chip outlines #C4C7C5, hover rows #F0F4F9. Google's board was measured at widths from 500 to 2560 px, and Prio's matches it: cards side by side, 300 to 680 px wide, scrolling sideways once they reach 300 px.

The Chromium screenshot baselines in `apps/web/e2e/__screenshots__/` (spec: `apps/web/e2e/visual.spec.ts`) record how Prio looks today, in light and dark. See the header of that spec for how to regenerate them.

## Deliberate: branding and assets

- The app is named "Prio" and has its own check-in-circle logo, not Google's Tasks logo. Reason: no Google branding.
- The empty-state illustrations and their subtitles are our own. Reason: no Google artwork.
- The font is Roboto, not Google Sans, which is proprietary. Sizes and weights match: 14px titles and 12px chips.
- The right side of the top bar holds a sync-status icon and a Settings gear, in place of Google's apps grid and account avatar. Reason: there are no Google accounts, and sync status matters for a self-hosted app.
- A "Turn on reminders" banner shows under the top bar until the notification permission is decided. Reason: web reminders need Notification permission, and the app never asks for it on load.

## Deliberate: features out of scope for phase 2

- Attachments ("Add attachment" in the task menu) are not offered.
- "Clean up old tasks" in the list menu is not offered.
- The Help menu has no "Help" or "Send feedback", only "Keyboard shortcuts".
- There are no Google Workspace integrations (Gmail, Docs or Calendar as task sources).
- There is no "Report spam" shortcut.

## Deliberate: behaviour choices

- The light theme was checked against the Tasks panel in Gmail rather than tasks.google.com, whose light theme couldn't be shown in the test profile. Colours match; the Gmail panel strikes through completed titles, but Prio follows the full-page app, which doesn't.
- Esc in the inline editor saves, the same as Shift+Enter and clicking outside. Google treats all of these as "Exit edit mode" and saves edits live.
- Web addresses (http and https) in an opened task's title and details are links. In the list rows they are plain text, so a click there opens the task.
- The editor and the Create dialog have a star (0.13.1), and the editor of a task offers the lists: another one moves it on save. Adding from Starred offers the lists, starting at My Tasks. The next task added with Enter goes to the same list.
- Reminders fire only while a Prio tab is open. There are no push or background reminders on the web in phase 2.
- "Keep reminding" in the date picker (every 5, 15, 30 or 60 minutes until done) is only set here; the Android app does it, and the picker says so. The web reminds once.
- Sync, pairing, key and QR, Google import and JSON export are Prio-only features, in the Welcome and Settings screens.
- "Import from another app" is in Settings, and in the empty list while there are no other lists.
- **Local-only use.** Google Tasks is always signed in to an account. Prio can run on one device with no sync at all ("Use on this device only" in Welcome, or "Turn off sync on this device" in Settings), and sync can be turned on later with a three-way choice (merge, keep this device's tasks, keep the server's) when both sides already have tasks. Reason: a person who only uses one device should not need a key or a server.
- Sort changes and the keyboard move shortcuts apply only in "My order", the same as dragging. In Google, how the keyboard moves behave under the other sorts was not observed.

## Velvet's own pages

Google Tasks has no search, no agenda, no page for one list, no priorities and no tags; its Starred has no sort. These follow Google's other apps.

- **Search**: a search button in the top bar (and Ctrl+F; Cmd+F on a Mac, where Ctrl+F in a text field moves the cursor) opens a field there, as in Google's other apps; the results replace the board, grouped by list. Filters (status, title or details, lists, priority, tags) are small menus next to the field, or under it in a narrow window. With a priority or tag chosen, the field can be empty. The address is `/search?q=…&priority=H&tag=phone`, so Back closes it. A second Ctrl+F (Cmd+F) in the field is the browser's find.
- **Agenda**: every dated task by day, after Google Calendar's Schedule view, at `/agenda`. A task with a date and a deadline on different days shows on both.
- **One list's page**: the Starred page's title is a menu of Starred and every list; each has its address (`/list/<name>`; a list named "." or ".." is `/list?name=..`, as browsers resolve those path segments). A card's title on the board opens its list's page.
- **On a phone** (a window under 600 px wide): the sidebar slides over the tasks, starts closed and closes once something in it is chosen. A tap on a list there opens its page; its checkbox still shows or hides it on the board. The board shows one list at a time, with the next one's edge in view, and a swipe goes to it. The help menu, which has only the keyboard shortcuts, is left out.
- **Starred's menu** has its sort (Starred recently, date, deadline, priority, title), synced; nothing else.
- **Priority** (0.13.0): High, Medium or Low, as a coloured flag and word on the line under the title. A priority of the user's own from Taskwarrior has an outlined grey flag and its own text. It is set in the editor, in the task's menu, or with 1, 2, 3 and 0 (none) on a focused task. Lists and Starred can be sorted by it, with a heading for each.
- **Tags** (0.13.0): grey chips after the dates. They are added in a picker in the editor; a click on one searches for it. "Edit tags", in the sidebar and the picker, renames or deletes a tag on every task, after Google Keep's "Edit labels". Completed rows show neither tags nor priority.
- The Create dialog has no priority or tags; both can be added once the task exists.

## Motion and date headings

- Rows slide when a task is added, completed, moved or changed by a sync, with timings measured from Google Tasks (300 ms to add, a 500 ms stay then a 150 ms close for a completed task, 150 ms for moves). The numbers come from observing Google; its exact easing curves aren't public, so Prio uses CSS `ease` for row slides. Deliberate.
- The inline editor opens and closes with a 250 ms height slide, `cubic-bezier(0.4, 0, 0.2, 1)`, chosen by eye. Google's exact editor transitions (and its transitions while the details grow) were not measured. Prio doesn't animate height changes while typing. Guess.
- A task moved to another list doesn't fly between lists, as in Google; the row leaves one card and arrives in the other. The "Task moved to..." snackbar with Undo is kept (Android shows no message). Deliberate.
- A task shown in two cards (Starred and its own list) stays in both for the 500 ms after it's completed. Google's behaviour here was not observed. Guess.
- Reduced motion (`prefers-reduced-motion: reduce`) turns every slide off. Google's behaviour was not observed.
- Date headings: Google's date sort was observed (Past in red, Today in blue, Tomorrow, one grey heading per later date, No date last). Google's deadline sort was observed only for "No deadline", because the test tasks had no deadlines. Prio's deadline-sort groups are inferred from the date sort, by deadline. Guess.
- A completed repeating task: the next occurrence is hidden for the 500 ms and then appears where the sort puts it. Google's exact order of events was not observed. Guess.

## Library limits (accepted)

- The calendar is the MUI X DateCalendar. Spacing and the day-cell size differ slightly from Google's; the structure (month header, arrows, S-S grid, today ringed, selection filled) matches.
- The time field is an MUI Autocomplete with 30-minute steps that also accepts typed times. On first open it does not scroll to 9:00 AM.
- MUI menus, dialogs and snackbars have slightly different shadows and animations.
- Dragging uses dnd-kit. The drag preview and the drop animation differ from Google's, and there is no touch dragging yet.

## Minor visual differences seen in round 2 (not worth the cost)

- In the Create dialog, the "Add title" field spans the icon column. In Google it starts at the field column.
- The editor's drag handle (the six dots on the left edge) is not shown while editing.
