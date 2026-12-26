# Self-hosting Velvet

Velvet syncs through a server you run. One small Docker Compose stack serves
everything on one domain:

- **Caddy** gets and renews the HTTPS certificate and routes requests;
- **velvet-web** serves the web app (static files, no data);
- **velvet-server** holds your accounts and stores your devices' changes. The
  changes are encrypted on your devices with your **encryption key** before
  they are sent, so the server only ever holds ciphertext.

```
                                         +-- /sync/*  --> velvet-server --> sync-data volume
phone, browser, CLI -- HTTPS --> Caddy --+
                                         +-- the rest --> velvet-web
```

Each person has an **account**: an email address and a password. The password
signs a device in. The encryption key is separate. It is 24 words that never
leave your devices, and the server never sees it. A new device needs both, or a
**setup code** from a device that is already signed in.

## Requirements

- A machine with [Docker](https://docs.docker.com/engine/install/) and the
  Compose plugin (`docker compose version` works).
- A domain or subdomain, for example `tasks.example.com`, whose DNS points at
  that machine.
- Ports **80** and **443** reachable from the internet, so Caddy can get a
  certificate from Let's Encrypt.

HTTPS is required: the Android app only talks to HTTPS servers.

## Install

In an empty folder:

```sh
curl -fsSL -O https://raw.githubusercontent.com/porplehq/velvet/main/deploy/docker-compose.yml \
           -O https://raw.githubusercontent.com/porplehq/velvet/main/deploy/Caddyfile
echo "VELVET_DOMAIN=tasks.example.com" > .env
docker compose up -d
```

Use your own domain in the second line. [`deploy/.env.example`](../deploy/.env.example)
lists every setting: `VELVET_DOMAIN`, `VELVET_SIGNUP`, `VELVET_SMTP_URL`,
`VELVET_SMTP_FROM` and `VELVET_REQUIRE_EMAIL_CONFIRMATION`. After you change
`.env`, run `docker compose up -d` again.

After a few seconds, `https://tasks.example.com` shows the Velvet welcome screen.
If it doesn't, see [Troubleshooting](#troubleshooting).

## Create your account

Signups start out **closed**: only you, from the command line, can create an
account. Run:

```sh
docker compose exec server velvet-server admin create-user you@example.com
```

It prints a link that is valid for 7 days. Open it and choose a password. That
also confirms the address. Then, on the web app, choose **Sign in**. A new
account has no key yet, so the app makes one and shows its 24 words.

**Save the 24 words in your password manager.** They decrypt your tasks. Anyone
who has them and your password can read and change your tasks. If you lose the
words and every signed-in device, your tasks can't be recovered, and neither
the server nor you can reset the key.

## Who can sign up

Set `VELVET_SIGNUP` in `.env`:

- `closed` (the default): only `admin create-user`.
- `invite`: people sign up with an invite code. Make one with
  `docker compose exec server velvet-server admin invite`. It prints a link, valid
  for 7 days (`--expires <days>` changes that).
- `open`: anyone who can reach the server can create an account.

With `invite` or `open`, the web app's welcome screen offers **Create account**.

### Email

Without a mail server, Velvet sends no email. Accounts are not confirmed, and
nobody can reset their own password: you give them a reset link with
`admin reset-link <email>`.

To send email, set `VELVET_SMTP_URL` (for example
`smtps://user:pass@mail.example.com:465`) and `VELVET_SMTP_FROM` (for example
`Velvet <velvet@example.com>`). Set both or neither. Then:

- new accounts must confirm their address before they can sign in or sync
  (turn this off with `VELVET_REQUIRE_EMAIL_CONFIRMATION=false`);
- people can reset a forgotten password from the sign-in screen. A reset
  signs every device out. It never touches the encryption key.

## Run your server

The same image has an operator command line. It works on the databases
directly:

```sh
docker compose exec server velvet-server admin <command>
```

| Command | Does |
| ------- | ---- |
| `create-user <email>` | Creates an account and prints a link to set its password. |
| `invite` | Prints an invite link (`invite` mode) or the signup link (`open` mode). |
| `reset-link <email>` | Prints a password reset link, valid 24 hours. |
| `disable <email>`, `enable <email>` | A disabled account can't sign in or sync. Its data stays. |
| `delete <email> --yes` | Deletes the account and its tasks on the server. |
| `list` | Every account, with its last sync. |
| `orphans` | Ids with sync data that no account owns. |

[`deploy/server/README.md`](../deploy/server/README.md) has every option and
setting, including rate limits, link lifetimes and the memory bounds
`HASH_CONCURRENCY` (password hashes at once) and `SYNC_WRITE_BUDGET_MIB`
(memory for sync uploads, 256 MiB by default). Past them, requests wait up to
5 seconds and then get `503`.

## Add devices

- **Web:** open your domain. On the first device choose **Sign in**; to make a
  new account (when signups allow it), choose **Create account**. Another
  browser signs in with your password and the 24 words, or **Set up with a
  code**.
- **Android:** install the APK from
  [Releases](https://github.com/porplehq/velvet/releases), then choose **Create
  account**, **Sign in** or **Set up with a code**.
- **Command line:** build the CLI (see the [README](../README.md#command-line)),
  then `velvet login --server https://tasks.example.com/sync --email you@example.com`.

The easy way to set up a phone or the CLI is a **setup code** from a signed-in
device. Open **Settings → Account and devices → Set up another device**. It
shows a QR code and text that work once, for 10 minutes. On the new device
choose **Set up with a code** and scan or paste it, or run `velvet join` on the
CLI. There is no password or key to type. On a device that is already signed
in, `velvet pair` shows a code.

If a device already has tasks, it asks before mixing them with the account's.
On the CLI, `--merge` and `--keep-server` choose an answer.

## Access logs

velvet-server's own logs never contain session tokens. A reverse proxy's access
log is another matter. The sync address of a signed-in device is
`/sync/s/<token>/...`, so a proxy that logs request paths writes session tokens
to its log. A token is as strong as a signed-in device: whoever has it can read
and upload that account's encrypted data until you sign that device out.
Don't keep the tokens:

- Keep access logging off for `/sync/s/*`. Caddy writes no access log unless
  you add a `log` directive, and the Caddyfile in this repository has none.
- If you want access logs, redact the token. In Caddy:
  ```
  log {
  	format filter {
  		request>uri regexp /s/[^/]+/ /s/REDACTED/
  	}
  }
  ```
  Put it inside the `{$VELVET_DOMAIN}` block of the `Caddyfile`. It rewrites
  `request>uri` in each log entry. Check your log after you add it.

A different proxy has its own way to do the same.

## Backups

Everything worth keeping is in the `sync-data` volume (named `velvet_sync-data`
by Docker). It holds both databases: the accounts and sessions, and the
encrypted tasks. The web app holds no data, and Caddy can always get a new
certificate.

Back up, from the folder with `docker-compose.yml`:

```sh
docker compose stop server
docker run --rm -v velvet_sync-data:/data:ro -v "$PWD":/backup alpine \
  tar czf /backup/velvet-sync-backup.tar.gz -C /data .
docker compose start server
```

Restore:

```sh
docker compose stop server
docker run --rm -v velvet_sync-data:/data -v "$PWD":/backup alpine \
  sh -c 'rm -rf /data/* && tar xzf /backup/velvet-sync-backup.tar.gz -C /data'
docker run --rm -v velvet_sync-data:/data alpine chown -R 65532:65532 /data
docker compose start server
```

The `chown` line gives the files to the user velvet-server runs as (uid 65532).

A restore takes the server back to the moment of the backup, so back up
regularly (a nightly cron job is enough). After a restore:

- each Velvet device puts back what the server lost and that device still has,
  the next time it syncs. When two devices changed the same thing, the later
  change stays. A change that was only on a device you no longer have is lost;
- if you replaced the encryption key after the backup, sign in with your password
  on a device that has the new key: it puts your tasks back under that key. Then
  sign in on your other devices. If all you have is the key from before, sign in
  with that one;
- Taskwarrior keeps its tasks, but it can't put back what the server lost. Its
  sync fails, at the latest when it has something to send. Sync a Velvet device
  first, then [repair Taskwarrior](#taskwarrior-after-a-restore);
- an account created after the backup is gone, and so are sessions that
  signed in after it. Those devices sign in again.

The backup holds only encrypted task data, but it also holds password hashes
and session tokens, so keep it private. It is still useless without your 24
words.

### Taskwarrior after a restore

On the computer where Taskwarrior is, with [the CLI](#taskwarrior) signed in to
your account:

```sh
velvet taskwarrior --repair
```

It syncs Velvet, adds what only Taskwarrior has to your account, and has
Taskwarrior download everything again. Nothing is lost: of two changes to the
same thing the later one wins, and deleted tasks stay deleted. If nothing is
wrong, it says so and changes nothing. If it stops halfway, Taskwarrior still has
its tasks: run it again.

- Taskwarrior's old database stays beside the new one, as
  `taskchampion.sqlite3.before-repair-<time>`. Delete it once all is well. To go
  back to it, rename it to `taskchampion.sqlite3`.
- Close anything that uses Taskwarrior first.
- Task numbers change, and `task info` may no longer list a task's older
  changes. The old database has them.
- If none of Taskwarrior's tasks were ever in the account, it asks first: they may
  be another account's.
- For a Taskwarrior in WSL, use a `velvet` in WSL too: a Windows one can't reach
  it.

## Upgrades

The compose file pins every image to a version. To upgrade, change the tags in
`docker-compose.yml` (or download the latest file again), then:

```sh
docker compose pull
docker compose up -d
```

- **velvet-web and velvet-server:** pick the newest version from
  [Releases](https://github.com/porplehq/velvet/releases), and take a backup first.
  Use the same version for both. From 0.13 or older, both images have
  [new names](#upgrading-from-013). From 0.7, read
  [Upgrading from 0.7](#upgrading-from-07) first; from an older
  release, read [Upgrading from before 0.7](#upgrading-from-before-07) too.
- **Caddy:** newer `caddy:2.x` releases are usually drop-in; check
  [Caddy's release notes](https://github.com/caddyserver/caddy/releases).

## Upgrading from 0.13

From 0.14.0 the images are published under new names. Change both in
`docker-compose.yml`, then pull and start as above:

| Until 0.13.1 | From 0.14.0 |
|---|---|
| `ghcr.io/rooday/velvet-web` | `ghcr.io/porplehq/velvet-web` |
| `ghcr.io/rooday/velvet-server` | `ghcr.io/porplehq/velvet-sync` |

Nothing else changes: your `.env`, your data volume, the health check and the
`velvet-server` command inside the container stay the same. The old names keep
their versions up to 0.13.1 and get no new ones.

## Upgrading from 0.7

0.8.0 is the first release under the name Velvet. The images, the `.env`
settings, the CLI and the Android app all have new names, and the first Velvet
app that opens your tasks converts them to a new format. That can't be undone
in the app, so sync every device, back up the server and export your tasks
**before** you update anything. Don't only change the image tags: follow
[the upgrade guide](upgrading-from-prio.md) from the top. Go to 0.14.0 first:
later versions can't read the old tasks.

## Upgrading from before 0.7

Update to 0.14.0 first and start it once: it brings the account database up to
date. Later versions refuse an older one ("this database is from a release
before 0.7.0; start 0.14.0 once, then this version") and change nothing. The
steps for each older release are in
[0.14.0's guide](https://github.com/porplehq/velvet/blob/v0.14.0/docs/self-hosting.md#upgrades).

## Instant sync

Without it, the Android app learns of a change made elsewhere when you open
it, every minute while it is open, and about every 15 minutes in the
background. With it, the server sends the phone a message with no content
("sync now") after each upload, and the phone syncs within seconds. Signing a
device out reaches it within seconds too.

- **The web app** needs nothing: while a tab is visible it keeps a live
  connection to the server (`GET /sync/push/events`) and syncs when told to.
- **Android** needs a push app, a UnifiedPush distributor, installed on the
  phone. [ntfy](https://ntfy.sh) is the one this guide covers. With no push
  app, Settings → Sync says so and the phone syncs as before. Sync never
  depends on push.
- Messages are encrypted end to end between your server and the phone (RFC
  8291) and carry no task data, so the push server sees only that something
  happened.

You need a push server that both velvet-server and the phone can reach:

**Option 1: the public ntfy.sh.** Nothing to run. On the server set
`VELVET_ENDPOINT_HOSTS=ntfy.sh` in `.env` (the compose file passes it on as
`ENDPOINT_HOSTS`). On the phone, install the ntfy app and keep its default
server.

**Option 2: your own ntfy.** The compose file has an optional `ntfy` service.
Give it a host name of its own, with DNS pointing at this machine (or reachable
only on your own network, if the phone is too):

1. In `.env`: `VELVET_NTFY_DOMAIN=ntfy.example.com`,
   `COMPOSE_PROFILES=ntfy` and `VELVET_ENDPOINT_HOSTS=ntfy.example.com`.
2. In the `Caddyfile`, uncomment the ntfy block at the bottom (set
   `VELVET_NTFY_DOMAIN` first: an empty one breaks Caddy's config).
3. `docker compose up -d`. ntfy starts closed: nobody may read or write.
4. Let velvet-server publish to the UnifiedPush topics (all named `up…`):
   ```sh
   docker compose exec ntfy ntfy access '*' 'up*' write-only
   ```
   This is ntfy's documented setup for a closed server
   ([docs.ntfy.sh/config](https://docs.ntfy.sh/config/), "UnifiedPush"): the
   application server needs anonymous write access to the `up*` prefix.
5. On the phone, install the ntfy app (F-Droid or Play), open its settings and
   set the default server to `https://ntfy.example.com`.

**Untested, and not from ntfy's docs:** ntfy's docs don't say how the phone's
app is allowed to read its topics on a closed server. `write-only` doesn't
let anyone subscribe. This repository's phone test runs against an open ntfy,
so it doesn't cover this either. A likely fix, if the app can't subscribe, is
a user for the phone (`docker compose exec ntfy ntfy user add <name>`, then
`ntfy access <name> 'up*' read-write`, and signing in to that user in the
app). If that doesn't work for you, check ntfy's access-control docs. The
compose file leaves `NTFY_VISITOR_SUBSCRIBER_RATE_LIMITING` commented out: it
is untested with this setup and may make ntfy refuse publishes while no
subscriber is known.

Then open Velvet: Settings → Sync → Instant sync says "On, through ntfy". If
more than one push app is installed, it offers to choose one.

**`ENDPOINT_HOSTS`** is the list of push hosts a device may register,
comma-separated, matching the host exactly (`.example.com` allows its
subdomains). Set it on a public deployment, so the server doesn't send to
addresses of a user's choosing; empty allows any host. A registration with
another host is refused, and the phone then says instant sync isn't
available. Endpoints must be `https://`; `ALLOW_HTTP_ENDPOINTS=true` allows
`http://` for testing only. If your ntfy runs on a private network, the server
must be able to reach it: private and tailnet addresses aren't blocked.

**Limits on the live connection.** Each browser profile with a visible Velvet tab uses one connection (the tabs
share it through a SharedWorker), held in memory (a restart drops it and the
app reconnects). Past a limit the oldest
connection is closed:

| Variable | Default | Meaning |
| -------- | ------- | ------- |
| `MAX_EVENT_STREAMS_PER_SESSION` | `10` | Open connections per signed-in device. |
| `MAX_EVENT_STREAMS_PER_ACCOUNT` | `200` | Open connections per account. |
| `MAX_EVENT_STREAMS` | `10000` | Open connections on the whole server. Past it a new one gets `503`. |

`0` in any of them turns the live connection off (the web then syncs on
focus and every minute, as before; phone pushes are unaffected).

**Proxies.** The live connection is one long response that sends a short
comment every 25 seconds. A reverse proxy must not buffer it or time it out
while it is open. The Caddyfile in this repository sends it unbuffered
(`flush_interval -1`). With another proxy, turn off response buffering and
raise the read timeout for `/sync/push/events` (nginx: `proxy_buffering off`
and a long `proxy_read_timeout`; Traefik streams it as is). If it is broken,
nothing is lost: the web falls back to its one-minute sync.

**Signing out.** After a revoke or a sign-out, the notice reaches a device up
to about 5 seconds later: the server sends at most one message per device
every 5 seconds.

## Taskwarrior

Taskwarrior 3 can sync with your account as one more device. Setting it up
makes a token named **Taskwarrior** that can only sync, and gives Taskwarrior
three settings: the server URL (with the token in it), the account's client id
and the encryption key. Keep them private, like your password.

Velvet needs **Taskwarrior 3.6 or later**: its repeats are Taskwarrior's
iterative tasks, which older versions can't read. `velvet taskwarrior` runs
`task --version` and stops, changing nothing, when it finds an older one. When
it can't run `task` (Taskwarrior is on another machine), it sets up and prints
the requirement.

**On the command line**, on the machine where Taskwarrior runs:

```sh
velvet taskwarrior
```

It writes the settings to `taskwarrior.rc` in the CLI's data folder and offers
to add an `include` line for that file to your taskrc (`$TASKRC`, else
`~/.taskrc`, else `~/.config/task/taskrc`). `--yes` adds it without asking.
Then run `task sync`.

The settings file also hides Velvet's own records (one per list, and one for
settings) from Taskwarrior's reports (`task next`, `task list`, `task all` and
the others), `task export all` and `task tags`, even after Taskwarrior changes
one: it defines Velvet's attributes `velvet_kind`, `velvet_name` and
`velvet_nag` (see "Reminders" below), and adds
`velvet_kind.none:` to the filter of each built-in report that has one
(`report.all.filter=velvet_kind.none:`,
`report.next.filter=(+PENDING -WAITING limit:page) velvet_kind.none:`, and so
on). A filter your taskrc already sets is kept:
`report.next.filter=(<yours>) velvet_kind.none:`. Keep the `include` line
*below* any `report.<name>.filter` line of your own, or yours replaces the one
Velvet adds. To change your own filter later, remove the `include` line, change
the filter, and run `velvet taskwarrior` again. Reports of your own don't get
the filter: add `velvet_kind.none:` to them yourself. A bare `task export`,
`task count`, `task stats` and `task summary` still count those records.

`velvet taskwarrior --print` prints the 26 lines of `taskwarrior.rc` (the
three sync settings, Velvet's three attributes and the report filters that hide
Velvet's records) instead, for a
Taskwarrior on another machine. Use it in WSL too: a Windows `velvet` writes a
Windows path in the `include` line, which a Taskwarrior in WSL can't read. A
`taskwarrior.rc` already in the CLI's data folder is updated too, so the local
Taskwarrior keeps working. Every run, `--print` included, makes a new token and
removes the previous run's, which signs out the Taskwarrior that used it.

**In the app**, open **Settings → Account and devices → Taskwarrior** and choose
**Set up Taskwarrior**. After your password, it shows the three sync settings with
Copy buttons (not the lines that hide Velvet's records; get those from
`velvet taskwarrior --print` if you want them). Add them to your taskrc, then
run `task sync`.

Copy the settings as they are. **The server URL must end in `/`**
(`https://tasks.example.com/sync/s/<token>/`). Without it, Taskwarrior 3.4
leaves the token out; velvet-server refuses that with `401`.

Taskwarrior prints the whole URL, token included, every time it syncs and in
its errors. Treat its output as secret too: don't paste it in a bug report as
it is.

**Running it again** makes a new token. The CLI removes the token it made
before; a token made in the app stays in the devices list until you sign it
out there.

**Signing Taskwarrior out:** it is the device named Taskwarrior in
**Settings → Account and devices** (CLI: `velvet devices`, then
`velvet devices revoke <id>`). Its next `task sync` fails with
`401 Unauthorized`.

**After a password change**, every other device and token is signed out
unless you keep it, Taskwarrior included. Set it up again.

**Lists and stars.** A Velvet list is the tasks' project. A star is the tag
`starred`: `task <id> modify +starred` and `-starred` star and unstar in Velvet
too.

**Priorities.** Velvet's High, Medium and Low are Taskwarrior's `H`, `M` and `L`.
If your taskrc defines priorities of your own (`uda.priority.values`), Velvet
shows them by name and keeps them, but its apps only set the three. A list
sorted by priority has High, Medium and Low first, then your own by name, then
the tasks without one. Taskwarrior's urgency isn't used.

**Tags.** Tags are the same in both. Velvet's apps show Taskwarrior's special
tags that you add yourself, such as `next`, as ordinary ones, and the star as a
star. A new tag in Velvet can't have spaces, commas or a colon, be all capitals
(Taskwarrior reserves those), or start with a digit or one of
`+-*/()<>^!%=~`. A tag from Taskwarrior that breaks these rules still shows, and
you can remove or rename it. To rename a tag on every task, completed ones too,
use **Edit tags** in the apps or `velvet tags rename <old> <new>`.

**Reminders.** Taskwarrior doesn't notify, but the Android app reminds you of a
task whose `scheduled` date was set in Taskwarrior, once both have synced. `due`
is Velvet's deadline, and deadlines don't remind. To keep reminding every 15
minutes until the task is done: `task <id> modify velvet_nag:15` (5 to 1440;
`velvet_nag:` turns it off). Settings from before 0.12.0 don't define
`velvet_nag`: run `velvet taskwarrior` again to get it.

**Renaming a list** is best done in Velvet. Velvet keeps each list's place and
sort in a record of its own, so a rename in Taskwarrior has to change that
record as well. Renaming only the tasks' project shows an empty list with the
old name in Velvet, and a new list at the end with the default sort. To rename
`Home` to `House` in Taskwarrior:

```sh
task project.is:Home modify project:House
task rc.uda.velvet_name.type=string velvet_kind:list velvet_name.is:Home modify velvet_name:House "description:Velvet list: House"
```

Use `project.is:` and `velvet_name.is:`: plain `project:Home` also matches
`Home.Kitchen`. With settings from 0.11.0 or later, you can drop the
`rc.uda.velvet_name.type=string` part. With older settings it is needed:
without it Taskwarrior reads `velvet_name:House` as text and changes the
record's description, and after the second command the list's record shows in
`task list` and `task next` until Velvet changes that list again (change its
sort in Velvet, then back). Running `velvet taskwarrior` again gets you the new
settings.

**After a key replacement**, Taskwarrior is signed out, and its own task
database no longer matches the account (its next sync fails with `410 Gone`).
To set it up again:

1. Run `velvet taskwarrior`.
2. Run [`velvet taskwarrior --repair`](#taskwarrior-after-a-restore). It keeps
   the changes that Taskwarrior hadn't synced.

Without the CLI: sync Taskwarrior **before** you replace the key, if you can.
Afterwards move its database aside
(`mv ~/.task/taskchampion.sqlite3 ~/.task/taskchampion.sqlite3.old`), choose
**Set up Taskwarrior** in the app, and run `task sync`. Changes that weren't
synced stay only in the `.old` file.

## Replace the encryption key

If the key may have leaked, replace it in **Settings → Account and devices →
Replace encryption key**, or with `velvet key rotate`. The device uploads your
tasks under a new key, the server deletes the old data, and every other device
and token is signed out, Taskwarrior's too. On each of the others, choose
**Sign in** and enter your password and the new 24 words. Taskwarrior needs
the steps in [Taskwarrior](#taskwarrior).

A replacement protects future data only: anyone who had the old key keeps
what they already copied. In one rare case a device that had unsynced edits
can lose one of them: another device edited the same field before the offline
edit and a different field of that task after it, and the other device's value
wins. The result is still a valid state.

## Moving your server

To move Velvet to a new address (a new domain, or a new machine), the key stays
the same. The data moves, and each device changes its server address.

1. Move the `sync-data` volume to the new machine (see
   [Backups](#backups)) and make the new address serve the stack. The volume
   holds the sessions too, so devices that are signed in stay signed in: their
   session token moves with the database.
2. Make the old address answer **every** request with a `308 Permanent
   Redirect` to the same path on the new address. In Caddy:
   ```
   tasks.example.com {
   	redir https://new.example.com{uri} 308
   }
   ```
   [`deploy/Caddyfile`](../deploy/Caddyfile) has this as a commented example.
   Traefik has an equivalent redirect middleware.
3. Leave the old address doing only that until your devices have moved. Its
   access log shows when nothing hits it any more.
4. Then turn it off.

What the devices do:

- **Android and the CLI** follow the redirect on their own. They check at most
  once a day and after a sync error, then save the new address and say so
  ("Your server moved to <host>. Velvet now syncs there."). You do nothing.
- **The web app** can't follow a redirect, and its data belongs to its domain.
  Open the new address and sign in again with your password and key. Your
  tasks are on the server, so nothing is lost.
- **A device that was offline** until after you turned the old address off
  keeps showing that it's offline: "Offline · last synced …" on Android,
  "Offline. Changes will sync when you're back online" on the web. Sign out
  and sign in at the new address (CLI: `velvet login --server <url>`); keep the
  device's tasks when you sign out.

### Moving to an empty server

If the new server doesn't have your data (you didn't copy the volume), keep
one device that has your tasks and:

1. Create your account on the new server: `admin create-user` (see
   [Create your account](#create-your-account)), or sign up if it allows that.
2. On the device with your tasks, sign out (**Settings → Account and devices**,
   keep the device's tasks) and sign in at the new address with your password and
   your 24 words. The server has no tasks for the account, so the device uploads
   its own. On the CLI:
   `velvet login --server <new address> --email you@example.com`. If the upload
   stops part way, sign in there again: it goes on.
3. Set up every other device at the new address, with a setup code or by
   signing in. Each one's history no longer matches the server's, so it offers
   **Use the server's tasks** (it asks first, then replaces this device's
   tasks), **Merge**, or the same tasks under a new history.

The web app can sync only with a server at its own address, so use the web app
served from the new domain.

## Troubleshooting

**The site doesn't load, or the browser warns about the certificate.**
Caddy couldn't get a certificate. Check that the domain's DNS points at this
machine and that ports 80 and 443 are open, then read Caddy's log:

```sh
docker compose logs caddy
```

**Is the web app up?** `https://<your domain>/healthz` returns `ok`. Inside the
stack, `docker compose ps` shows `web` and `server` as `healthy`.

**The web app's sync button says "Offline" or stays on "Not synced yet".**
The app can't sync with `https://<your domain>/sync`. Check that
`docker compose ps` shows `server` running and look at
`docker compose logs server`. Check the device's server address too: the address it
signed in to (CLI: `velvet server` shows it).

**"Signed out. Sign in again to keep syncing."** This device's session was
ended: from another device, by a password change or reset, or by a key
replacement. Sign in again. Its tasks and key are still on the device.

**No confirmation or reset email arrives.** Check `VELVET_SMTP_URL` and
`VELVET_SMTP_FROM` in `.env` and `docker compose logs server`. You can always
make a link yourself: `admin create-user` and `admin reset-link` print one.

**Taskwarrior stops with an error ending in `410 Gone`.** The server was
restored from a backup older than Taskwarrior's last sync. Its tasks are still
on that computer: [repair it](#taskwarrior-after-a-restore). Velvet's own apps
carry on by themselves: see [Backups](#backups).

**"The server doesn't have all your tasks yet."** The server lost the account's
tasks, and so far only Taskwarrior has synced again. Sync a Velvet device that
had them; the message then goes away.

## Using another reverse proxy

The stack only needs two routes on one origin, so any proxy works:

- `/sync/*` → velvet-server on port 8080, **with the `/sync` prefix stripped**
  (or keep it and set `PREFIX=/sync` on the server; see
  [`deploy/server/README.md`](../deploy/server/README.md#the-prefix)), with
  response buffering and read timeouts off for `/sync/push/events` (see
  [Instant sync](#instant-sync));
- everything else → velvet-web on port 8080.

Set `TRUST_FORWARDED=true` on the server only when the proxy sets
`X-Forwarded-For`, so rate limits see the real client address. Keep
[access logs](#access-logs) free of session tokens.

Keep both routes on the same domain: **the web app can only sync with a server
at its own address** (`<the web app's origin>/sync`), because its Content
Security Policy allows connections to itself only. Android and the CLI can use
any server address. [`deploy/web/README.md`](../deploy/web/README.md) describes
the web image.
