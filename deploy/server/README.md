# velvet-sync image

`ghcr.io/porplehq/velvet-sync`: velvet-server (`crates/velvet-server`), Velvet's server. It runs the
TaskChampion sync protocol (upstream `taskchampion-sync-server` 0.7.1's, in-process, on the same
SQLite database) behind accounts, serves the account API the apps sign in with, and after each
successful upload sends a content-free "sync now" message (encrypted Web Push, for UnifiedPush) to
the account's other devices and to their open live connections. There is no separate sync server.

The image is `gcr.io/distroless/cc-debian12:nonroot` with the one binary: no shell, runs as
`nonroot`.

- **Port:** `8080`.
- **Volume:** `/data` (`DATA_DIR`) holds both databases:
  - `taskchampion-sync-server.sqlite3`: the sync data (encrypted task history), in the stock sync
    server's schema.
  - `velvet-server.sqlite3`: accounts, sessions, invites, email links, pairings, pending key
    rotations, push registrations (with their keys) and the server's VAPID signing key.

  Back up the whole volume: losing it loses the tasks stored on the server and every account. A
  bind mount must be writable by uid `65532` (`nonroot`).
- **If velvet-server is down, sync is down** for every device, Taskwarrior included.

## Environment

| Variable               | Default        | Meaning |
| ---------------------- | -------------- | ------- |
| `WEB_URL`              | (required)     | The web app's `http(s)://` address, e.g. `https://tasks.example.com`. Every emailed or printed link opens it. |
| `SIGNUP`               | `closed`       | Who may create accounts: `closed` (only the operator, `admin create-user`, and with billing on whoever has a [free link](#switching-billing-on)), `invite` (with an invite code), `open` (anyone). |
| `SMTP_URL`             | unset          | SMTP server, e.g. `smtps://user:pass@mail.example.com:465`. Set it with `SMTP_FROM`, or neither: without them no email is sent (no address confirmation, no self-service reset). |
| `SMTP_FROM`            | unset          | Sender, e.g. `Velvet <velvet@example.com>`. |
| `LISTEN`               | `0.0.0.0:8080` | Address to listen on. |
| `PREFIX`               | empty          | Path the routes are mounted under (see [The prefix](#the-prefix)). |
| `DATA_DIR`             | `/data`        | Directory of the two databases. Outside the image the default is `/var/lib/velvet-server`. |
| `TRUST_FORWARDED`      | `false`        | Take the client IP for rate limits from the rightmost `X-Forwarded-For` entry instead of the socket peer. Only behind a proxy that sets it. |
| `ALLOW_HTTP_ENDPOINTS` | `false`        | Accept `http://` push endpoints. Dev only; endpoints must be `https://` otherwise. |
| `ENDPOINT_HOSTS`       | any host       | Comma-separated push endpoint hosts allowed to register (see [Endpoint hosts](#endpoint-hosts)). Your ntfy's host, or `ntfy.sh`. |
| `LOG_LEVEL`            | `info`         | `error`, `warn`, `info`, `debug` or `trace`. Other crates log at `warn` and above only. |

Billing, for a server that sells sync through Stripe. Unset, there is no billing. The first five
turn it on together (some of them is a start-up error), and it needs `SMTP_URL` and
`REQUIRE_EMAIL_CONFIRMATION`:

| Variable                | Default | Meaning |
| ----------------------- | ------- | ------- |
| `STRIPE_KEY`            | unset   | A restricted key. It also reads the two prices. |
| `STRIPE_WEBHOOK_SECRET` | unset   | The signing secret of the webhook that calls `<PREFIX>/billing/webhook`. |
| `STRIPE_PRICE_MONTH`    | unset   | The monthly price's id. |
| `STRIPE_PRICE_YEAR`     | unset   | The yearly price's id. |
| `SUPPORT_EMAIL`         | unset   | Where people write to about billing. Replies to the server's emails go there too. |
| `STRIPE_TRIAL_DAYS`     | `14`    | Length of the free trial, once per account, with a card; `0` for none. |
| `REFUND_DAYS`           | `14`    | Days after their first payment in which people can ask for it back. Refunds are made by hand; this is what the texts say. |
| `REFUND_POLICY_URL`     | unset   | Linked from the texts about refunds. |
| `TERMS_URL`             | unset   | Linked from the plan page. |
| `BILLING_COUNTRIES`     | unset   | Where it is sold, as two-letter codes: `US,CA`. The plan page then asks where people live (the answer is kept only for someone who asks for an email when it opens there), free links included. Unset: everywhere, and nobody is asked. |
| `RENEWAL_GRACE_HOURS`   | `72`    | Sync stays on this long after the paid date. The days below count from its end. |
| `LAPSE_SYNC_OFF_DAYS`   | `30`    | Until then devices can read but not upload; then sync is off. |
| `LAPSE_DELETE_DAYS`     | `90`    | Then the server's copy of the tasks is deleted. The account stays. |
| `LAPSE_WARN_DAYS`       | `7`     | An email goes out this long before each of the two. Nothing is deleted without it, or before the day it names is over everywhere. |
| `YEARLY_REMINDER_DAYS`  | `40`    | An email goes out this long before a yearly renewal. |
| `STRIPE_FREE_COUPON`    | unset   | A subscription with this coupon counts as a free account. Make it 100% off, forever. |
| `BILLING_START_ANYWAY`  | `false` | Billing stays off while accounts have no running subscription, since they would stop syncing; the log says so. `true`: switch it on. See [Switching billing on](#switching-billing-on). |

The wording itself is in `crates/velvet-server/src/billing/text.rs`. If the website has terms, keep
them in step.

Booleans take `true`/`false`, `1`/`0`, `yes`/`no` or `on`/`off`. An invalid value is a start-up
error naming the variable.

### Operator settings

Link lifetimes, rate limits, password rules and the Argon2 cost. Each is a positive whole number;
zero or an unparsable value is a start-up error naming the variable.

| Variable                     | Default | Meaning |
| ---------------------------- | ------- | ------- |
| `VERIFY_LINK_DAYS`           | `7`     | Lifetime of an email verification link. |
| `RESET_LINK_HOURS`           | `1`     | Lifetime of a password reset link a user asks for. |
| `ADMIN_RESET_LINK_HOURS`     | `24`    | Lifetime of an `admin reset-link` link. |
| `SET_PASSWORD_LINK_DAYS`     | `7`     | Lifetime of the set-password link `admin create-user` prints. |
| `INVITE_DAYS`                | `7`     | Lifetime of an invite (`admin invite` without `--expires`). |
| `PAIRING_MINUTES`            | `10`    | Lifetime of a setup code (single use). |
| `UNCONFIRMED_DAYS`           | `7`     | Decoy sessions are deleted after this; with confirmation on, so are accounts whose address is still unconfirmed (unless they hold sync data). |
| `RATE_LOGIN_PER_MIN`         | `10`    | Sign-ins per (IP, email) per minute. |
| `RATE_LOGIN_IP_PER_MIN`      | `30`    | Sign-ins per IP per minute, and separately as many reset requests. |
| `RATE_SIGNUP_PER_HOUR`       | `5`     | Signups per IP per hour. |
| `RATE_RESET_PER_HOUR`        | `3`     | Reset emails per address per hour. |
| `RATE_RESEND_PER_HOUR`       | `3`     | Verification resends per session per hour. |
| `RATE_PAIR_PER_MIN`          | `10`    | Pairing-code redemptions per IP per minute. |
| `PASSWORD_MIN_LENGTH`        | `8`     | Minimum password length in characters; can't be set below 8. Passwords are at most 1024 bytes, with no composition rules. |
| `ARGON2_M_KIB`               | `19456` | Argon2id memory cost; can't be set below the default. |
| `ARGON2_T`                   | `2`     | Argon2id iterations; can't be set below the default. |
| `ARGON2_P`                   | `1`     | Argon2id parallelism; can't be set below the default. |
| `HASH_CONCURRENCY`           | CPU count, at least `2` | Password hashes running at once; each needs `ARGON2_M_KIB` of memory. A request that waits over 5 seconds for a slot gets `503` with `Retry-After: 5`; sign-in and password changes then show a "busy" message to try again. |
| `SYNC_WRITE_BUDGET_MIB`      | `256`   | Memory, in MiB, that sync uploads (add-version, add-snapshot) may hold at once. An upload takes about its size, or all of it when it declares none; one that waits over 5 seconds gets `503` with `Retry-After: 5`; periodic sync tries again on its own. |
| `REQUIRE_EMAIL_CONFIRMATION` | `true`  | `true`/`false`. Only meaningful with SMTP: an account must confirm its address before it signs in or syncs. |

Instant sync's live connections (`GET push/events`) take three limits; unlike the rest, `0` is
allowed and turns the live channel off (the route then answers `404`; phone pushes are
unaffected). Defaults:

| Variable                        | Default | Meaning |
| ------------------------------- | ------- | ------- |
| `MAX_EVENT_STREAMS_PER_SESSION` | `10`    | Open streams per session; a new one closes the session's oldest. |
| `MAX_EVENT_STREAMS_PER_ACCOUNT` | `200`   | Open streams per account; a new one closes the account's oldest. |
| `MAX_EVENT_STREAMS`             | `10000` | Open streams on the server; past it a new one gets `503 busy` (`Retry-After: 5`). |

Raising the Argon2 costs never breaks existing passwords: each hash carries its own parameters.

## Routes

All relative to `PREFIX`, except `/healthz`. Anything else is `404`.

- `GET <PREFIX>/`: `Velvet server v<version>`.
- `GET /healthz` (always at the root, outside `PREFIX`): `200 ok`.

### Sync

The TaskChampion protocol, exactly upstream 0.7.1's: `POST v1/client/add-version/<parent>`,
`GET v1/client/get-child-version/<parent>`, `POST v1/client/add-snapshot/<version>` and
`GET v1/client/snapshot`, with the `X-Client-Id` header, bodies up to 100 MiB, and
`Cache-Control: no-store, max-age=0` on every answer. One route leads to it:

- **Session route** `<PREFIX>/s/<session token>/v1/client/*`, for the apps and Taskwarrior: their
  sync URL is `https://tasks.example.com/sync/s/<token>/`. The token must be a live session of an
  enabled account, and `X-Client-Id` that account's client id (or, during a key rotation, the
  pending id, for the device that began it). Refusals: `401 signed_out` (unknown or revoked
  session), `403 wrong_client` (another id), `403 account_disabled`, `403 email_unconfirmed`,
  `403 missing_scope` (a token without `sync`); while a rotation is pending, writes to the old id
  get `423 rotation_in_progress`. A successful upload pushes the account's other devices (an
  upload to a rotation's pending id pushes nobody). Taskwarrior syncs here with an agent token
  (`velvet taskwarrior`, or Set up Taskwarrior in the apps).
- `<PREFIX>/s/v1/client/*`, a session URL without its token, gets `401 sign_in_required`.
  Taskwarrior 3.4.2 drops the last path segment of a `sync.server.url` without a trailing slash,
  and would otherwise report success while syncing nothing.

There is no plain route (`<PREFIX>/v1/client/*`) since 0.5: it gets `401 sign_in_required` too,
so a Taskwarrior still set up on it fails instead of reporting success (it reads `404` as "no new
versions").

A rotation stops blocking writes once the device that began it is signed out (sign-out, a
password change or reset that revoked it): nobody can finish it then. `rotate/abort` from any
device, or a new `rotate/begin`, clears what it left.

### Account API

`<PREFIX>/account/api/*`, JSON in and out, bodies up to 16 KiB. Authenticated calls take
`Authorization: Bearer <session token>`. Errors are `{"error": "<code>", "message": "<text>"}`;
`429 rate_limited` carries `Retry-After`.

| Route                  | Auth              | Does |
| ---------------------- | ----------------- | ---- |
| `GET info`             | none              | `{signup, smtp, email_confirmation, version, push, vapid_public_key}`. `push` is always `true` on 0.7; a client that doesn't see it neither registers nor opens the stream. `vapid_public_key` is the server's VAPID public key (base64url, uncompressed P-256 point), which a device hands its push distributor. |
| `POST signup`          | none              | `{email, password, device_name, invite?}` → `201 {token, client_id, key_format}`. `403 signup_closed`, `403 invite_invalid`, `400 name_invalid`, `400 email_invalid` (also for an address over 254 bytes). An invite is used up by the signup it creates, or by a decoy; a `409 email_taken` leaves it unused. |
| `POST login`           | none              | `{email, password, device_name, code?, passkey?}` → `{token, client_id, key_format}`. `401 wrong_credentials`, `400 name_invalid`. With two-step sign-in on, and only after the right password: `401 second_step_required` without a `code` (the app's or a recovery code) or a `passkey` (`{id, client_data, authenticator_data, signature}`, base64url), `401 wrong_code`, `401 wrong_passkey`, and `429 too_many_codes` after 20 wrong app codes in a day (recovery codes still work). |
| `POST logout`          | session           | Revokes the calling session: `204`. Its live connections are told to sync, then closed (no push: the caller asked for it). |
| `GET me`               | `account:read`    | `{email, email_verified, client_id, key_format, second_step}`. `key_format` is always `2`. |
| `GET sessions`         | `account:read`    | The account's sessions (devices and tokens). |
| `DELETE sessions/<id>` | session           | Revokes a session: the caller's own, or another with `devices:write`. `204`. |
| `POST tokens`          | `tokens:write`    | `{name, scopes, expires_days?, expires_ms?}` (30 or 90 days, or a time) → `201 {token, id}`: an agent token. `400 name_invalid`. |
| `POST password`        | device + password | `{password, new_password, revoke?}` (session ids) → `204`: sets the password and revokes those sessions, all or nothing. |
| `POST password/check`  | device + password | `{password}` → `204`: checks the password, nothing else. |
| `POST login/second-step` | none            | `{email, password}` → `{app, passkey}`: what the account can sign in with after the password; `passkey` is `{challenge, rp_id, credentials}` or `null`. A challenge works once, within 5 minutes. |
| `GET second-step`      | device            | Two-step sign-in: `{app, passkeys, recovery_codes, rp_id}`: whether there is an authenticator app, the passkeys (`{id, name, created_ms}`), how many recovery codes are left, and the host passkeys can be made for (`null`: none). |
| `POST second-step/app` | device + password | `{password}` → `{secret, uri}`: a new secret for an authenticator app (`uri` for its QR code). It counts once confirmed, within 15 minutes. |
| `POST second-step/app/confirm` | device    | `{code}` → `{recovery_codes}`: turns it on, with ten recovery codes, or moves it to another app (`null`: the codes stay). `401 wrong_code`, `409 setup_expired`. |
| `POST second-step/recovery-codes` | device + password | `{password}` → `{recovery_codes}`: ten new ones; the old stop working. `409 second_step_off`. |
| `POST second-step/passkeys` | device + password | `{password}` → `{challenge, rp_id, algorithms, user_id, user_name, exclude}`, for the browser to make a passkey. `409 passkeys_unavailable` unless `WEB_URL` is `https://` with a host name (or `localhost`). Passkeys belong to that address: after changing it, none of the old ones work, so people need their app or a recovery code. |
| `POST second-step/passkeys/confirm` | device | `{name, id, client_data, authenticator_data, public_key}` → `{recovery_codes}` (`null` when it was on). `400 passkey_refused`, `409 setup_expired`. |
| `POST second-step/passkeys/remove` | device + password | `{password, id}` → `204`. Removing the last one, without an authenticator app, turns it off. |
| `POST second-step/off` | device + password | `{password}` → `204`: turns it off, forgetting the app, the passkeys and the recovery codes. |
| `POST verify`          | none              | `{token}` from a verification link → `204`. `400 token_invalid`. |
| `POST verify/resend`   | session           | A new verification link if the address is still unconfirmed: `202`. |
| `POST reset/request`   | none              | `{email}` → `202`, whether or not the address has an account; with SMTP, a confirmed address gets a reset link. `429 rate_limited` past `RATE_LOGIN_IP_PER_MIN` requests from one IP. |
| `POST reset/confirm`   | none              | `{token, new_password}` → `204`: sets the password, confirms the address, revokes every session, and uses up the account's other email links, all or nothing. The link stays usable after an error such as `503 busy`. |
| `POST pair`            | device            | `201 {id, expires_ms}`: starts linking a new device, which gets a full device session. The two devices exchange one message each, end-to-end encrypted with the secret in the setup code, which the server never has. |
| `POST pair/status`     | device            | `{id}` → `{state, message}`: `open`, `joined` (with the new device's message), `approved`, `linked`, `denied`, `key_changed` or `expired`. Only for the device that started it, like the next two. |
| `POST pair/approve`    | device            | `{id, message, device_name, client_id}` → `204`. `404 pairing_gone`, `409 key_changed`. |
| `POST pair/deny`       | device            | `{id}` → `204`, `409 pairing_approved`. |
| `POST pair/join`       | none              | `{id, message}` → `{wait_token}`, for the first device that asks. `404 pairing_gone`, `409 pairing_used`. |
| `POST pair/wait`       | none              | `{wait_token}` → `{state}`; once `linked`, also `{uid, client_id, key_format, message}`, and the wait token is the new device's session token. |
| `POST rotate/begin`    | device + password | `{password}` → `{pending_client_id}`: starts a key rotation; the old id is write-blocked. |
| `POST rotate/commit`   | device + password | `{password}` → `{client_id, key_format}`, from the device that began it: other sessions and tokens (Taskwarrior's too) are revoked and the old id's data purged (by the hourly sweep if that fails or the server stops first). |
| `POST rotate/abort`    | device + password | `{password}` → `204`: drops a pending rotation and what was uploaded for it. |
| `POST delete`          | device + password | `{password}` → `204`: purges the account's sync data, then deletes the account. With billing on, its subscription is cancelled at once first; if that fails, `502 billing_unavailable` and nothing is deleted. An email then says so, and whether a refund is still possible. |
| `GET billing/plan`     | none              | What the plan page says: `{month, year, trial_days, refund_days, countries, terms, refund_policy, support}`. `month` and `year` are `{amount, currency}` as Stripe has them, in cents. |
| `POST billing/checkout` | device            | `{interval, consent, code?, country?}` (`month` or `year`, the text the person agreed to, at most 500 characters, which goes into the subscription's metadata in Stripe with the time, and a promotion code for `STRIPE_FREE_COUPON`, which makes it free and needs no card; `404 code_invalid` if it can't be used) → `{url}`: Stripe's page for a new subscription. `409 already_subscribed` while one is running, `403 country_unavailable` if `country` isn't one of `BILLING_COUNTRIES`. |
| `POST billing/portal`  | device            | `{open?}` → `{url}`: Stripe's page to manage the subscription, or straight to its `cancel` or `card` step. `409 no_subscription` for an account that never had one. |
| `POST billing/cancel/request` | none        | `{email}` → `202`, whether or not the address has an account. If the account ever went to checkout, it gets an email with a link to cancel, which works as long as a reset link. |
| `POST billing/cancel`  | the emailed link | `{token}` → `{url}`: Stripe's page to cancel. `400 token_invalid` once the link has expired. |
| `POST billing/withdraw` | none             | `{name, email}` → `202`, whether or not the address has an account: a withdrawal from the contract. `SUPPORT_EMAIL` gets it by email and `email` gets a receipt with the time; the server keeps nothing, and cancels and refunds nothing. That is for you to do in Stripe, once a reply confirms who sent it: refund the last payment in full, which also cancels, or cancel a free trial. `502 mail_failed` if it couldn't be sent to `SUPPORT_EMAIL`. |
| `POST billing/waiting` | none              | `{email, country}` → `202`: emails a link that puts the address on the list of who to tell once it is sold in `country`. `400 bad_request` where it already is, or without `BILLING_COUNTRIES`. |
| `POST billing/waiting/confirm` | the emailed link | `{token}` → `{country}`. Works for `UNCONFIRMED_DAYS`, and once confirmed until the address is deleted. `409 already_open` if it is sold there by now, which deletes the address. `400 token_invalid`. |
| `POST billing/waiting/remove` | the emailed link | `{token}` → `204`: deletes the address. `400 token_invalid`. |

The `billing` routes are there only with billing on. Then `info` has `"billing": true`, and `me` has
`"billing": {status, interval, free, ends, paid_until, trial_used, sync, sync_message, sync_off_on, delete_on,
delete_warning, refund_policy, page}`, as Stripe last answered:
`status` is `none` or Stripe's own, and `paid_until` is in milliseconds. `sync` is `never`
(no subscription yet), `on`, `read_only` or `off`, and `sync_message` the sentence to show for it. A
refused sync answers `402 subscription_required` or `402 subscription_lapsed`. `delete_warning` is the
sentence to show before the account is deleted (`null` for none), and `page` the web page to subscribe
and to manage the subscription. The server asks Stripe
again when a webhook comes, once a day, and on `admin billing-refresh`; a webhook's own content is
never used. `502 billing_unavailable` when Stripe can't be reached.

**Refunds:** when a subscription's last payment has been refunded in full, by you or by Stripe, the
server cancels that subscription, at once with the webhook and else within a day. It stays cancelled
if you cancel the refund or the refund fails later. A partial refund, one of an earlier payment, and a
dispute cancel nothing. To give someone their money back and let them keep syncing, use `comp`
afterwards.

"device + password": a device session (an agent token gets `403 device_required`) and the
account's password (`401 wrong_password`). Names (`device_name`, token `name`) are trimmed and
1 to 100 characters, else `400 name_invalid`. Token scopes: `sync`, `account:read`, `devices:write`,
`tokens:write`; a device session has them all.

### Push registration

- `POST <PREFIX>/push/register` with `Authorization: Bearer <session token>` and the body
  ```json
  {"transport":"unifiedpush","endpoint":"https://…","p256dh":"<base64url>","auth":"<base64url>"}
  ```
  adds or refreshes the session's registration: `204`. `p256dh` is the device's P-256 public key
  (65 bytes, uncompressed) and `auth` its 16-byte auth secret, both from the UnifiedPush
  subscription; both are required. `DELETE` removes it: `204`. The session needs `sync`. `400` for
  bad input (bad keys, an endpoint host outside `ENDPOINT_HOSTS`, `http://` without
  `ALLOW_HTTP_ENDPOINTS`), `413` for a body over 4 KiB.
- **Pushes:** `POST <endpoint>` with the body `{"t":"sync"}` encrypted per RFC 8291
  (`Content-Encoding: aes128gcm`, a fresh key and salt per message, one record), with the headers
  `TTL: 3600`, `Urgency: high` and `Authorization: vapid t=<jwt>, k=<public key>` (RFC 8292, signed
  with the server's VAPID key; the JWT's `aud` is the endpoint's origin). At most one per device
  every 5 s; pushes inside the window are merged into one sent when it ends (so a sign-out notice
  can arrive up to about 5 s after the revoke). `404`/`410` from the endpoint deletes the
  registration; other failures are tried 3 times in all (1 s, then 2 s apart) and then dropped.
  Registrations not refreshed for 30 days are deleted; at most 20 per account (the least recently
  registered is dropped). Revoking a session removes its registration.
- **Notify before revoking:** every revoke in the running server (sign-out, revoking a device or
  token, a password change's `revoke` list, a password reset, a key replacement's commit, account
  deletion) first reads the affected sessions' registrations and open streams, revokes, then sends
  each one a push and a `sync` event and closes the streams. `velvet-server admin` runs in another
  process and doesn't: those devices learn on their next sync.

### Live events

`GET <PREFIX>/push/events` with `Authorization: Bearer <session token>` (scope `sync`) answers
`200 text/event-stream` (`Cache-Control: no-store`, `X-Accel-Buffering: no`). Each message is
`event: sync` with empty data; a comment line is sent every 25 s to keep proxies from closing the
connection. An upload sends `sync` to every open stream of the account except the uploading
session's own, at most one per 5 s per stream. The stream closes when its session is revoked or
expires, and on server shutdown; it lives in memory, so a restart drops it and clients reconnect.
Answers: `401` (unknown or revoked session), `403` (a token without `sync`), `404` when the channel is off
(`MAX_EVENT_STREAMS*` set to `0`), `429 rate_limited` past 20 connects per minute per session,
`503 busy` past `MAX_EVENT_STREAMS`. A reverse proxy must not buffer it or time it out (see
[`docs/self-hosting.md`](../../docs/self-hosting.md#instant-sync)).

## Logs

velvet-server's own logs never contain session tokens (a `/s/<token>/` path segment is logged as
`/s/<token>/`), client ids (only an 8-hex-digit hash), endpoints or bodies.

**A reverse proxy's access log is another matter.** The session token is part of the sync URL's
path, so a proxy that logs request paths writes tokens to its log. A leaked token gives what a
leaked password gives (the account's encrypted data; revoke it by signing that session out). Keep
access logging off for `/sync/s/*`, or redact that path segment.

## Operator commands

The same binary, run in the container. They work on the databases in `DATA_DIR` directly, so the
server needn't be running, and are safe while it is:

```sh
docker compose exec velvet-server velvet-server admin <command>
```

| Command | Does |
| ------- | ---- |
| `create-user <email>` | Creates an account without a password and prints `Created <email>. Set-password link (valid 7 days): <WEB_URL>/#/reset?token=…`. You never choose or see the password; opening the link also confirms the address. |
| `invite [--expires <days>]` | `SIGNUP=invite`: `Invite link (valid N days): <WEB_URL>/#/signup?invite=…`. `SIGNUP=open`: the plain signup link. `SIGNUP=closed`: an error. |
| `second-step-off <email>` | Turns two-step sign-in off, for someone who lost their app and their recovery codes. Make sure it is them first: the password is then enough. |
| `reset-link <email>` | `Reset link for <email> (valid 24 hours): …`, to pass on. |
| `disable <email>`, `enable <email>` | A disabled account can't sign in or sync; its data stays. |
| `delete <email> --yes` | Purges the account's sync data (and a pending rotation's), then deletes the account. Without `--yes` it changes nothing and exits 1 with an error asking for `--yes`. |
| `list` | `EMAIL  VERIFIED  CLIENT ID  SESSIONS  LAST SYNC  ACCOUNT ID`, one row per account. Last sync is the latest use of any of its sessions, in UTC. |
| `comp <email>` | With billing on: gives the account a free subscription, for good. |
| `billing-refresh` | With billing on: asks Stripe again what every account has paid for. |
| `waiting` | How many confirmed addresses wait for it to be sold in their country: `DE  12`, one per line. |
| `tell-waiting <country> --postal <address>` | Once `country` is in `BILLING_COUNTRIES`: emails each of them that it opened, and deletes each address once its email went out. The email names the postal address you give. Exits 1 if some couldn't be sent; run it again for those. |
| `orphans` | Client ids in the sync database that no account owns (left from before accounts), one per line, then the count. Deletes nothing. |

Each exits 0, or 1 with the error on stderr.

### Switching billing on

Do this while the server still runs without billing, so that nobody's sync stops:

1. Add the settings to the service's environment in your compose file, but don't restart the server.
2. For each account that should sync for free (`run` starts a container of its own, with the new
   settings):
   `docker compose run --rm velvet-server admin comp <email>`
3. `docker compose up -d`. If accounts would still stop syncing, the server runs without billing and
   its log says how many. Do step 2 for them, then `docker compose restart velvet-server`.

If billing was on before, run `admin billing-refresh` the same way first: people may have renewed.
Emails about a lapse count from here again, and nothing is deleted before a new one went out.

**Free links:** make a promotion code for `STRIPE_FREE_COUPON` in Stripe, with a limit and an end date if you
like, and share `<WEB_URL>/#/free/<code>`. Whoever opens it can make an account, also with `SIGNUP=closed`
(not with `invite`), and gets a free subscription without a card. Turning the code off stops new people; those
who have it keep it.

**Free accounts from Stripe's dashboard:** make a customer whose metadata has `velvet_account` set to
the ACCOUNT ID from `list`, then a subscription with the coupon. The webhook links them; if it gets
lost, send it again from Stripe. An account that already has a customer ignores a second one; use
`comp` for it.

The webhook's address is `<server>/billing/webhook`. It needs these events: `checkout.session.completed`,
`customer.subscription.created`, `customer.subscription.updated`, `customer.subscription.deleted`,
`invoice.paid`, `charge.refunded`.

**The key:** use a restricted key for `STRIPE_KEY`. It needs Write for Customers, Subscriptions, Checkout
Sessions and Customer Portal, and Read for Invoices, Prices, Coupons, Promotion Codes, and Charges and
Refunds. It can't refund or pay out anything.

### Upgrading the account database

From a release before 0.7.0, update to 0.14.0 first: later versions refuse the database and change
nothing. Steps: [`docs/self-hosting.md`](../../docs/self-hosting.md#upgrading-from-before-07).

## The prefix

The reverse proxy routes the sync path (the web app uses `<origin>/sync`) to velvet-server. Set
`PREFIX` to match what arrives at velvet-server:

- the proxy **strips** `/sync` (Caddy `handle_path /sync/*`, Traefik `StripPrefix`): leave
  `PREFIX` empty;
- the proxy **keeps** it (Caddy `handle /sync/*`, a Traefik router without the middleware): set
  `PREFIX=/sync`.

Either way a device syncs through `https://tasks.example.com/sync/s/<token>/`, calls
`https://tasks.example.com/sync/account/api/…` and registers at
`https://tasks.example.com/sync/push/register` (and opens `…/sync/push/events`).

## Endpoint hosts

By default any `https://` endpoint can be registered by any signed-in device, so velvet-server will
POST an encrypted (`aes128gcm`) "sync now" message to a URL of a user's choosing. On a public deployment, set `ENDPOINT_HOSTS` to
the distributor your devices use: your ntfy host (`ENDPOINT_HOSTS=ntfy.example.com`) or the public
one (`ENDPOINT_HOSTS=ntfy.sh`).

- Entries are comma-separated and match the endpoint's host exactly, ignoring case (the port isn't
  part of it).
- An entry with a leading dot, `.example.com`, allows any subdomain of `example.com` but not
  `example.com` itself; list both to allow both.
- A registration with any other host is refused with `400`.
- Private and tailnet addresses aren't blocked, so an ntfy on a tailnet works (list its hostname or
  address).

## Health check

The image has no shell or curl; the binary checks itself (`/healthz` on the `LISTEN` port):

```yaml
healthcheck:
  test: ["CMD", "/usr/local/bin/velvet-server", "healthcheck"]
```

## Tags

As for velvet-web: a release tag `vX.Y.Z` publishes `X.Y.Z`, `X.Y` and `latest`; pushes to `main`
publish `main` and `sha-<short>` only.

Build locally from the repository root: `docker build -f deploy/server/Dockerfile -t velvet-server .`
