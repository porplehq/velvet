# Manual regression pass

The automated suites (`cargo test --workspace`, web `npm test` and `npm run e2e`, `flutter test`, `tool/e2e.sh`) catch most breakage. This pass covers what they can't: how the real apps look and feel, and one walk through every main flow on each client. Run it before merging any change that touches core, sync, the server, or a client's UI. Plans name it in their wrap-up task.

Record each run in the PR description, using the table at the end.

## Rules

- **Never touch real data.** Use a local server, throwaway keys and accounts, temporary CLI data dirs (`--data <tmp>`) and the emulator. Never use the owner's server, CLI data dir, phone or Google account.
- **Fail fast.** If the emulator hangs or a page stops responding, force-stop or reboot instead of waiting, and write down what happened.
- **A failure counts even if it looks unrelated.** Before calling it pre-existing, check it against `main`.

## Setup

1. **Server.** Run it in WSL Docker. Keep `wsl -e sleep 3600` running in another terminal; otherwise the VM idles off and stops the container.
   ```sh
   wsl -e docker build -f deploy/server/Dockerfile -t velvet-server:test .
   wsl -e docker run -d --name velvet-regress -p 8080:8080 \
     -e SIGNUP=open -e RATE_SIGNUP_PER_HOUR=1000 \
     -e WEB_URL=http://localhost:5173 \
     -v velvet-regress-data:/data velvet-server:test
   curl -s http://localhost:8080/    # → "Velvet server v…"
   ```
   To clean up afterwards: `wsl -e docker rm -f velvet-regress && wsl -e docker volume rm velvet-regress-data`.
   `RATE_SIGNUP_PER_HOUR` is raised because the pass creates several throwaway accounts from one IP.
   Don't run the web e2e (`npm run e2e`) during the pass. Its tests start their own velvet-server on `127.0.0.1:8080`, which takes that address from the container, and the emulator's `10.0.2.2:8080` then reaches the test server. Before starting, check that `netstat -ano | grep 8080` shows no `velvet-server.exe`.
2. **CLI.** Build with `cargo build -p velvet-cli`, then use `alias velvet="target/debug/velvet --data $(mktemp -d)"` for each device you simulate.
3. **Web.** In `apps/web`, run `npm run wasm` (it needs the LLVM env from CONTRIBUTING), then `npm run dev`. Open `http://localhost:5173` in a new Chrome tab.
4. **Android.** Start the `Medium_Phone_API_36.0` emulator, then run `flutter run` in `apps/mobile`. The emulator reaches the host at `http://10.0.2.2:8080`.

## A. CLI (accounts)

| ID | Steps | Expected |
|---|---|---|
| A1 | Create a throwaway account, in the web (B1) or through the account API: `curl -s -X POST http://localhost:8080/account/api/signup -H 'content-type: application/json' -d '{"email":"t1@example.test","password":"<long random>","device_name":"setup"}'`. Then run `velvet login --server http://localhost:8080 --email t1@example.test`, give the same password, and press Enter at the key prompt. | The CLI shows 24 words once, then syncs. `velvet account` shows the email and this device. |
| A2 | `velvet add "CLI one"`, `velvet sync`. Then sign in on a second dir (`velvet login`) with the same email and the words from A1. | The second dir shows "CLI one". |
| A3 | At the key prompt, enter one changed word, then a valid key of the wrong account. | The changed word gives "these words have a typo: the checksum doesn't match". The wrong key gives "This key doesn't unlock this account's tasks." In both cases no session or key file is saved. |
| A4 | `velvet pair` on device 1, then `velvet join '<code>'` on a fresh dir. Type its number on device 1. Then once more with a wrong number. | The code is shown once. The new dir syncs and shows the tasks. The wrong number links nothing, and both say so. |
| A5 | Make an edit offline on device 2. On device 1, run `velvet key rotate`. Then run `velvet sync` on device 2, followed by `velvet login` with the new words. | Device 2 is told it is signed out, then that the key was replaced. The offline edit survives ("1 change from this device was added after the key change."). An edit to a task that device 1 changed later, or deleted, is reported as not added. |
| A6 | `velvet devices`, then `velvet devices revoke <device 2>`. | Device 2's next sync says "Signed out." |
| A7 | `velvet logout`, then `velvet show`. | Tasks are still shown locally. Sync asks you to sign in. |
| A8 | Taskwarrior. In WSL, run `tool/taskwarrior/check.sh` against the branch's server image ([taskwarrior-3.4.md](taskwarrior-3.4.md)). Then, on Windows, with `TASKRC` set to a temp file (never your own taskrc): `velvet taskwarrior`, decline the prompt; `velvet taskwarrior --print`; `velvet devices`. | `check.sh` ends with `PASS`. The prompt shows the `include` line, and declining says "<taskrc> wasn't changed. Add the line above to it, then run `task sync`." `--print` prints `sync.server.url=…/s/<token>/` (ending in `/`), `sync.server.client_id=…` and `sync.encryption_secret=…`. `velvet devices` lists one token named Taskwarrior, scope `sync`: the earlier one is gone. |
| A9 | With a dir signed in to account 1 and holding tasks, run `velvet login` for a different account (a second throwaway email). Then repeat with `--remove-local-tasks`, and again with `--add-local-tasks` after signing out. | Without a flag it stops with "This device has tasks from another account" and names both flags, and nothing is signed in. `--remove-local-tasks` signs in to the new account with this device's tasks gone. `--add-local-tasks` adds them to the new account, also if that account has tasks already: then both are kept. |
| A10 | Priorities and tags. `velvet add "Tagged" --priority H --tag errand`, `velvet search --tag errand`, `velvet tags rename errand shop`, `velvet undo`, `velvet sort "My Tasks" priority`, `velvet show`. Then `velvet edit <id> --tag TODO`. | The task shows `[High]` and its tag; the rename and its undo change it. The tag in capitals is refused, with the reason. |

## B. Web (Chrome)

The web keeps the default server on the sign-in form, `http://localhost:5173/sync` (the dev server proxies `/sync` to the container). Use a Chrome profile without a password-manager extension: its inline menu on password fields blocks the automation extension. A second origin works as the "second browser": start the dev server with `--host ::`, then open `http://127.0.0.1:<port>` in one tab and `http://[::1]:<port>` in the other. Each origin has its own storage.

| ID | Steps | Expected |
|---|---|---|
| B1 | First load. Create account with a throwaway email and a password: watch the strength meter while typing. | The 24 words show once, with "Save these in your password manager. Without them, nobody can recover your tasks." The meter moves with the password. After confirming the words, "My Tasks" is empty and Sync shows OK. |
| B2 | Add three tasks with Enter. Edit a title and its details inline. Add a date and time. Star one. | Each change shows at once and survives a reload. |
| B2a | Type several titles quickly, pressing Enter after each, without pausing. | No letter is lost, and the tasks are in order, the newest on top. |
| B2b | Put `https://example.com` in a task's title and another in its details, with text around them. Open the task and click each link, then click beside one and type. On Starred, add a task to another list. | Each opens in a new tab and the editor stays open. Beside a link you edit as usual. In the list row they are plain text. The task is starred, in the chosen list. |
| B3 | On a focused task row, press Ctrl+] to indent it into a subtask and Ctrl+[ to unindent it. Reorder by dragging or with Ctrl+Shift+Up/Down. Drag a subtask to another list. Open a task with Enter and close it with Escape. | Order and nesting match what you did, and survive a reload. The subtask is a top-level task in the other list. After Escape the task's row has the focus, so the arrow keys work at once. |
| B4 | Complete a task, then undo it from the snackbar. Delete a task, then undo it. | Both undos restore the task exactly. Wait until the edit has synced, then Undo still works; Ctrl+Z says "Undone". Running another command hides the Undo button. Change the same field on another device first and Undo says "Couldn't undo". |
| B5 | Create a repeating task (every week, Mon and Wed). Complete it. | The next instance appears at once, in the same place, with the right date; the message names that date, and Undo brings back the first. |
| B6 | Create a list, rename it, move a task into it, then delete the list (confirm). | The list and its tasks are gone. "My Tasks" is untouched. |
| B7 | Check the Starred view, the All tasks board, the list sort modes (My order, Date, Starred recently, Deadline, Title), and the Completed section with "Delete all completed tasks". | Each works as named. |
| B8 | Set up the CLI with a setup code from Settings → Account and devices → Set up another device: `velvet join '<code>'` on a fresh CLI dir, and choose its number on the web. Then add in the CLI and sync, and edit on the web. | The CLI signs in to the account without a password or key. Changes flow both ways within one sync. |
| B9 | Settings: switch theme light, dark and system; change the reminder default time; export; import a Google Takeout file (a test file, never a real export). | Each works. The export is valid JSON. |
| B10 | Look at the branding: the browser tab favicon, and the top-bar mark in light and dark themes. | It's the Velvet mark: accent top row, faded lower rows, crisp at tab size. |
| B11 | Watch the console for the whole pass (`read_console_messages`). | No errors, and no warnings beyond known ones. No token, key, password or setup code in any message. |
| B12 | Settings → Account and devices → Sign out. Then Sign in again with the same email and password. | Signed out, the tasks stay. Signing back in asks for no key and syncs. |
| B13 | Settings → Account and devices → Devices: show a setup code (check its QR and countdown), create a token (shown once), then revoke the CLI device from B8. | The setup code and its QR show. The token shows once. The revoked CLI's next `velvet sync` says it is signed out. |
| B14 | Sign in on a second browser. On the first, Change password. | The second browser is signed out ("Signed out. Sign in again to keep syncing."); the first stays signed in. Signing in on the second with the new password works. |
| B15 | Encryption key: Show (asks for the password), then Replace (read the warning, confirm). On the second browser, sign in again with the new words. | Show gives the 24 words. Replace shows new words once; the second browser is signed out, is asked for the key ("This account's encryption key was replaced on another device: enter the new one." when it held the old one), and syncs with the new words. |
| B16 | `wsl -e docker exec velvet-regress velvet-server admin reset-link <email>`, open the printed `#/reset` link in Chrome, set a new password. | The page sets the password; signing in with it works on both browsers. |
| B17 | Settings → Account and devices → Taskwarrior → Set up Taskwarrior (before B14 and B15), then Hide. Look at the panel again after B14 and after B15. | The password prompt, then the three settings, each with Copy; the URL ends in `/`. Devices lists a token named Taskwarrior. After B14: "Taskwarrior was signed out. Set it up again here." After B15: the same, but with the steps `velvet taskwarrior`, then `velvet taskwarrior --repair`. |
| B18 | Sign out of an account that holds tasks, then sign in (or create an account) as a different one. Choose "Remove them from this device" (it asks first and offers an export), then repeat and choose "Add them to <email>". Open Settings and look at About. | The dialog "This device has tasks from another account" shows before the sign-in finishes. Remove leaves only the new account's tasks; Add puts this device's tasks in the new account. About shows Version (`0.19.0`), Build (a short commit, or `dev` for a local build) and Server (the server's version, `0.19.0`) above Source code and Open-source licenses, and both links open. |
| B19 | Instant sync, web. Open the web app signed in on one origin (tab visible). From a CLI dir signed in to the same account: `velvet add "live"`, `velvet sync`. Then revoke the tab's device from the CLI (`velvet devices revoke`) while the tab is visible and still. | The visible tab shows "live" within a few seconds without a click, focus change or the 60 s timer. The revoked tab shows "Signed out" within a few seconds (allow up to about 5 s: pushes are coalesced). With the server's `MAX_EVENT_STREAMS=0`, the tab still syncs on focus and the 60 s timer, and the console shows no error loop. |
| B20 | Motion, web. With a few tasks in a list, add one with Enter; complete one (watch the circle fill, the row stay about half a second, then the rows close the gap); complete three in a row quickly; use "Move to top" on a task in My order; move a task to another list from its menu. | Each change slides the rows that moved, and nothing else. Typing, clicking and the next complete work at once, mid-slide. A completed task never shows twice or jumps. Focus and the Tab stop stay on the same row. |
| B21 | Sync change, web. Two origins on one account. On the second, add, complete, delete and reorder tasks. On the first, watch, and make an edit of your own while a slide is running. | A change from the other device animates the same way as your own. An edit made mid-slide doesn't make a row jump, flicker or show twice. |
| B22 | Reduced motion. Turn on the operating system's reduced-motion setting (or emulate `prefers-reduced-motion: reduce` in DevTools) and repeat B20. | Everything is instant, as before 0.10. A completed task leaves at once. |
| B23 | Headings, web. Sort a list by Date: give tasks past, today, tomorrow, a later date, another year and no date. Then sort by Deadline with deadlines set. Check My order, Title, Starred recently and the Starred view. With a task due tomorrow, leave the tab open across midnight (or set the system clock past it). | Date sort shows Past (red), Today (blue), Tomorrow, one grey heading per later date ("Sat, Dec 19", with the year when it isn't this year), then No date last; subtasks stay under their parent. Deadline sort shows the same groups with No deadline last. The other sorts and Starred show no headings. After midnight "Tomorrow" becomes "Today" with no reload. Completing a task in a group removes the group's heading when it empties. |
| B24 | Long lists, web. Generate a list of a few thousand tasks (with the CLI). Open it, scroll to the end and back, use Home, End and the arrow keys, drag a task while the board scrolls, open an editor and scroll it away and back. Expand a long Completed section. Print the list. | It opens without a wait, no blank stretch stays on screen, and nothing jumps while you scroll. The editor keeps what was typed. The print preview has every task. |
| B25 | Versions, web. Run the app against a server of another version (any difference counts). | A small dot on Settings. Settings says which side is older. With the same version, neither shows. |
| B26 | Missed repeats, web. With the CLI, add a daily and a weekly repeat (`--repeat FREQ=DAILY`, `--repeat FREQ=WEEKLY`) dated three days ago, and a task timed two minutes from now. Keep the tab open. | The daily one shows Today, not red. The weekly one keeps its missed date, in red. The timed one turns red when its time passes, with no reload. Completing the daily one gives tomorrow; Undo brings back today. |
| B27 | Keep reminding, web. Open a task with a date, open the date picker, and choose "Every 15 min" under Keep reminding. Save. Then remove the date. | The picker says "Repeats on Android". The row's date has a bell; the web reminds once. Without a date the bell and the setting are gone, and Undo brings both back. |
| B28 | Priority, web. Set one in the editor, one in a task's menu, and others with 1, 2 and 3 on a focused task; take one off with 0. Set one of your own in Taskwarrior (`later`, defined in `uda.priority.values`). Sort the list and Starred by priority. Look at it in light and dark, and print the list. | High, Medium and Low have their colours, `later` an outlined grey flag. Headings: High, Medium, Low, later, No priority. The keys do nothing while you type in a field. The print has the priorities. |
| B29 | Tags, web. In the editor open the tag picker: tick two, create one, type one with a space after it, try `TODO`. Click a tag on a row. Open Edit tags with that search open: rename the tag, Undo, rename it to one that exists, delete one, Undo. Do the same from the picker with an unsaved title. | Spaces turn into `-`, and none is left at the end. `TODO` is refused, with the reason. A click searches for the tag and opens no editor. The search follows the rename and the Undo; the unsaved title stays. The delete keeps the tasks. |
| B30 | Search filters, web. With an empty field choose two priorities, then two tags. Reload, go Back, and repeat at 400 px wide. | Tasks with any of the chosen priorities and any of the chosen tags. The filters survive the reload. Nothing overlaps. |

## C. Android (emulator)

Always a full pass on the emulator, even when the change is web-only: velvet-core sits under the app. The app signs in to accounts like the web does, so start from an account made in the web (B1) or on the emulator (C2).

| ID | Steps | Expected |
|---|---|---|
| C1 | Look at the launcher icon. Long-press for the themed icon with Material You themed icons on, if available. | The new Velvet icon, unclipped. The themed version is the plain mark. |
| C2 | First run. Create an account with server `http://10.0.2.2:8080`, a throwaway email and a password: watch the strength meter while typing. | The 24 words show once, with the save-these note. The meter moves with the password. After confirming the words, the list is empty and Sync shows OK. |
| C3 | Use the add button's bottom sheet: title, details, date and star. | The task appears at the top of the list, with its details under the title (two lines at most). A long title wraps while typing, and the keyboard's Done key saves it. |
| C3a | Watch the icon at the top left while a sync runs, then turn on airplane mode and tap it. Hold it for its text. Turn airplane mode off. | The icon changes; nothing else on the screen moves. Offline shows the crossed-out cloud, and the text says when it last synced. |
| C3b | Open another list, force-stop the app and start it again. Then set Settings → Open on to Starred and do the same from a list. | It opens on that list, then on Starred. |
| C4 | Complete a task with its circle, then tap Undo. A sideways swipe switches lists; it doesn't complete. Long-press and drag to reorder. Drag right or left to make or unmake a subtask. | Each works and survives an app restart. |
| C4a | Open a task with a link in its title and another in its details. Tap each, then tap beside one, type, and go back. On Starred, add a task to another list. | A link opens the browser. Beside it the keyboard opens and the edit is saved. The task is starred, in the chosen list. |
| C5 | Open the task detail screen. Edit every field, including repeat and move to another list. | All changes persist. |
| C6 | Set a timed task 2 minutes ahead and wait. | The notification shows with the new small icon (the white mark). Tapping it opens the task. |
| C7 | Set up the app with a setup code, on a fresh install, twice. First from the web: Settings → Account and devices → Set up another device, then "Set up with a code" in the app and paste it. Then from the CLI: `velvet pair` on a signed-in dir, and paste that code. Each time choose the app's number on the other device. Edit on both sides each time. On the emulator, a code made in the web or the CLI names `127.0.0.1` or `localhost`, which the emulator reaches after `adb reverse tcp:8080 tcp:8080`. Don't change the code: it is refused then. | The app signs in with no password and no key, then syncs. Changes flow both ways. A used or expired code is refused. |
| C8 | Turn on dark mode. On Android 12 or later, also turn on Settings → Wallpaper colors, then off again. | Velvet's violet by default, the wallpaper's colors while it is on. No unreadable text or broken surfaces. |
| C9 | Throughout the pass, watch for ANRs, jank, or CPU stuck high (`adb shell top -n 1`). | None. |
| C10 | On a fresh install, open "Set up with a code" and tap "Scan a QR code". Show the web's setup QR to the emulator's camera: Extended controls → Camera → virtual scene, with an image of the QR on the wall. If the emulator can't show it, record "checked by the widget test only". | The scan signs the app in, as C7 does. |
| C11 | Settings → Account and devices → Sign out, then Settings → Sign in with the same email and password. | Signed out, the tasks stay. Signing back in asks for no key and syncs. |
| C12 | Settings → Account and devices: revoke the CLI device from C7, show a setup code (check its QR and countdown), create a token (shown once), then change the password with "sign out other devices" ticked. | The revoked CLI's next `velvet sync` says it is signed out. The setup code shows. The token shows once. The password change signs the other devices out. |
| C13 | Encryption key: Show (asks for the password), then Replace (read the warning, confirm). In the web, which is signed in on this account, run a sync. | Show gives the 24 words. Replace shows new words once. The web is signed out, signs in with the new words, and syncs. |
| C14 | Revoke the app's session from the web (Devices → Revoke), then open the app or tap Sync now. | The app reads "Signed out" and keeps its tasks. Signing in again works. |
| C15 | Settings → Account and devices → Taskwarrior → Set up Taskwarrior (before C12 and C13). Look at the section again after C12 and after C13. | As B17: the password prompt, the three settings with Copy, a token named Taskwarrior in the devices list, and the same two notices after the password change and the key replacement. |
| C16 | Sign out of an account that holds tasks, then sign in as a different one. Choose "Remove them from this device" (it asks first and offers an export), then repeat and choose "Add them to <email>". Open Settings and look at About. | The dialog "This device has tasks from another account" shows before the sign-in finishes, and the two choices act as named. About shows Version (`0.19.0 (25)`), Build (`dev` for a local build) and Server above Source code and Open-source licenses (the licenses page lists packages and Rust crates) and Privacy policy. Source code opens the repository, and Privacy policy the website's page. |
| C17 | Instant sync, phone. Needs a UnifiedPush distributor, so run the automated scenario: `apps/mobile/tool/e2e.sh instant_sync` (a local ntfy in Docker through WSL, and the ntfy app's APK, downloaded and checked by hash; see the script's header). It signs in, checks Settings says "On, through ntfy", kills the app and checks a CLI edit arrives within 10 s, repeats with the app open and sent home, and checks a revoked session reads signed out within 10 s. Then by hand on the emulator with the ntfy app installed and a different edit from the web: look at Settings → Sync → Instant sync, turn its switch off and on, and uninstall ntfy. | The scenario passes. The row reads "On, through ntfy" with a working switch; off reads "Off" and the phone stops getting pushes (edits arrive by the timer); without a push app it shows the install line, with no prompt or dialog. |
| C18 | Motion, Android. Repeat B20 on the emulator: add, complete (the circle fills, the row stays about half a second), three completes in a row, move to top, and move a task to another list from its detail screen, then go back. Scroll a list of a few thousand tasks (generate them with the CLI) while a sync lands. Turn on Settings → Accessibility → Remove animations and repeat. | The rows slide into place and the Tab order is unchanged. After a move you stay on the list you came from, its gap closes as the screen returns, and no "moved" message shows. A long list scrolls as before, with no ANR or CPU stuck high. With animations removed everything is instant. |
| C19 | Headings, Android. Repeat B23 on the emulator, in a list and on Starred. | The same headings, colours and order as the web. No headings under My order, Title, Starred recently or on Starred. |
| C20 | Versions and setup, Android. As B25. Then sign in on a fresh install to an account with thousands of tasks. | The same dot and note. The spinner keeps turning during the download, and after a few seconds a second line says it is still working. |
| C21 | Missed repeats, Android. As B26, on the emulator. Then set a daily repeat for a few minutes from now, let its reminder show, move the clock to the next day and tap "Mark completed" on it. | As on the web. Today's occurrence stays open: the notification was for yesterday's. Today's reminder still comes. |
| C22 | Keep reminding. Set a task 2 minutes ahead with "Every 5 min", and a second one with another interval. Close the app. Let two reminders of each come; swipe one away in between. Restart the phone without opening the app. Mark one completed on its notification and the other in the web. | Each sounds every time, and a task never has more than one notification. The swiped one comes back at its next time. After the restart both go on in the same rhythm. Completed, a task's notification goes and doesn't come back (the one done in the web, once the phone has synced). |
| C23 | List widget. Place it and choose a list. With the app closed, tick a task off, tick one twice quickly, open one, tap "+", and switch to Starred from its name. Then change a task in the app and in the web. Resize it from 2x2 to full width; look at it in light and dark, and with more than 200 tasks. | The ticked row shows as done at once and goes half a second later, with its subtasks and, if it was the last one, its priority heading; a repeat ticked twice moves on once. A row opens its task, "+" the add sheet on that list. Changes show without opening the app. After 200 rows it says "Open Velvet to see the rest". |
| C24 | Agenda and New task widgets. Place both. Have a past task, one today, a timed one tomorrow, a deadline and an empty today. Leave it across midnight. | Days at the left, today's in a circle, "Past" in red first, "Nothing today" when so. "+" opens the add sheet with today's date. Yesterday's tasks are never under today. New task opens the add sheet on My Tasks, where the list can be changed. |
| C25 | Sign out and choose to remove the data, with widgets placed. | The widgets say "Open Velvet" at once and show no task. |
| C26 | Priority and tags, Android. As B28 and B29, with the flag in the add sheet and the task's page. In a row, tap a tag; then tap one on the task's page. Rename a tag while a slow sync runs (turn the network to EDGE) and cancel. Repeat with the largest text and in landscape. | As on the web. In a row the tap opens the task; on its page it saves and searches. A rename that went through after Cancel says so, with Undo. Nothing is cut off, and the list's menu scrolls to Edit tags. |
| C27 | Search filters, Android. As B30. Then filter by "No priority" with a few thousand tasks and scroll. | As on the web. It opens without a wait and scrolls smoothly. |
| C28 | Priority and tags in the widgets. A list widget and an Agenda widget with tasks that have a priority, dates and several tags, one of them long; sort the list by priority. Resize, light and dark, largest text. Change a tag in the app. | The same line under the title as in the app, with the list's headings. The widgets follow the change. Past 200 rows they still draw. |

## D. Cross-client

Put Android and the web on one account. Where a step names two clients, use Android on one side and the web or the CLI on the other.

| ID | Steps | Expected |
|---|---|---|
| D1 | Put Android and the web (or the CLI) on one account. Complete a repeating task offline on both, then sync both. | Exactly one successor exists. |
| D3 | As D1, with a daily repeat that was missed for a few days. | Both show today's date before and after a sync. Completed on both, there is one next occurrence, tomorrow's. |
| D2 | Rename a list on one client while adding a task to it offline on another. | The rename holds, and the offline task arrives in an auto-surfaced list with the old name (the v1 spec §7 trade-off). Nothing is lost. |
| D4 | Offline on both, add a different tag to the same task on each and set its priority on one. Sync both. Then rename a tag on one while the other, offline, adds it to a new task. | Both tags and the priority are there. After the rename the new task still has the old tag; nothing is lost. |

## Record

Copy this into the PR:

```
Manual regression (docs/testing/manual-regression.md), <date>, <commit>
Server: velvet-server <version> in WSL Docker
A1-A10: pass | fail (<id>: <what happened>)
B1-B30: …
C1-C28: …
D1-D4: …
Skipped: <id> (<why>)
```
