# Event webhook

The event webhook sends an HTTP request to another service each time the real-time listener applies an edit or a deletion to the archive. It can also fire for each new message, so you can trigger an automation when a message arrives.

## What fires

There are three events:

| Event | Fires when |
|-------|------------|
| `message_new` | The listener added a new message to the archive, your own outgoing messages included. Off by default: name it in `EVENT_WEBHOOK_EVENTS`. Each message fires at most once. |
| `message_edited` | The listener applied an edit and the message text changed. |
| `message_deleted` | The listener processed a deletion for a message that is in the archive and not already marked deleted. Each archived message fires at most once. |

The webhook never fires for:

- reactions, pins or chat actions such as joins and title changes
- messages that only the scheduled backup, gap filling or an import stored. If a running backup stores a message before the listener handles it, `message_new` still fires once.
- an old message that the listener stores because an edit of it arrived
- edits and deletions that the listener skipped, and deletions that its [mass-operation protection](listener.md#mass-operation-protection) blocked because too many arrived at once
- an edit that only changes formatting
- changes found by the scheduled `SYNC_DELETIONS_EDITS` sweep

An album is several messages in Telegram, one per photo or video, so it fires `message_new` once for each item.

`message_new` fires as soon as the message is saved. It does not wait for the media download, so the file may not be in the archive yet. Two cases wait a little longer. When Telegram names the sender only by id, the event waits until the archive has asked Telegram for the name. If that message is edited or deleted meanwhile, those events wait behind it. They go out without the name when Telegram does not answer with one, or when about 2,000 messages already wait for a name. The event of a very long formatted message also waits, because Telegram first sends only the start of its text. The event goes out with the whole text, or with the start if the request for the rest fails. An edit with such a text waits the same way. A restart can lose an event that waits.

## Prerequisites

The webhook runs inside the [real-time listener](listener.md), so it needs:

- `ENABLE_LISTENER=true`, the default.
- `LISTEN_NEW_MESSAGES=true` for `message_new`. This is the default.
- `LISTEN_EDITS=true` for `message_edited`. This is the default.
- `LISTEN_DELETIONS=true` for `message_deleted`. This is off by default.

When a prerequisite is missing, startup logs the matching warning or warnings and the backup keeps running. The `ENABLE_LISTENER=false` warning is logged on its own. Otherwise startup logs one line for each selected event whose `LISTEN_*` flag is off. These warnings appear only when the webhook settings themselves are valid.

```text
EVENT_WEBHOOK_ENABLED has no effect with ENABLE_LISTENER=false
message_deleted webhooks cannot fire with LISTEN_DELETIONS=false
message_edited webhooks cannot fire with LISTEN_EDITS=false
message_new webhooks cannot fire with LISTEN_NEW_MESSAGES=false
```

!!! warning "Message content leaves the archive"
    The request body can carry message text, chat titles and sender names to the target. Point the webhook only at a service you trust. The backup never logs the URL, the headers or the body, so a token in the URL or in a header stays out of the logs.

## Settings

Set these in the backup service's environment, for example in `.env`.

| Variable | Default | What it does |
|----------|---------|--------------|
| `EVENT_WEBHOOK_ENABLED` | `false` | Turns the webhook on. Accepts `1`/`true`/`yes`/`on` and `0`/`false`/`no`/`off`. Any other value stops startup with an error. |
| `EVENT_WEBHOOK_URL` | empty | Target URL. Required. Must be `http://` or `https://` with a hostname. With `http://` the message text and your headers, tokens included, travel in cleartext. Use it only on a trusted, isolated network, and `https://` everywhere else. |
| `EVENT_WEBHOOK_METHOD` | `POST` | `POST` or `PUT`, in any case. |
| `EVENT_WEBHOOK_HEADERS` | empty | A JSON object whose values are all strings, sent unchanged on every request. When the object has no `Content-Type`, the backup adds `Content-Type: application/json; charset=utf-8`. Requests name themselves `User-Agent: Archive-TG/<version>` unless the object has a `User-Agent`. |
| `EVENT_WEBHOOK_EVENTS` | `message_edited,message_deleted` | Which events fire, comma-separated, in any case: `message_new`, `message_edited`, `message_deleted`. The list replaces the default, so name every event you want. |
| `EVENT_WEBHOOK_CHAT_IDS` | empty | Comma-separated chat ids to fire for. Empty means every chat the listener processes. |
| `EVENT_WEBHOOK_BODY_TEMPLATE` | empty | Request body with placeholders. Empty means the [default body](#default-body). |
| `EVENT_WEBHOOK_RETRY_HOURS` | `24` | How long an event that did not arrive is [sent again](#retries-after-an-outage). `0` turns these retries off: an event is lost after its 3 attempts, and the events that still wait from an earlier run are given up without another attempt. |
| `EVENT_WEBHOOK_RETRY_MAX_SECONDS` | `900` | The longest wait between two of these retries. The first wait is 30 seconds, and each failure doubles it up to this value. Values below 30 count as 30. |

The two retry settings take whole numbers. Any other value logs a warning, and the default applies.

`EVENT_WEBHOOK_CHAT_IDS` does not add the `-100` prefix for you, unlike the backup's chat filters. Write each id the way the archive stores it. A channel or supergroup id starts with `-100`, for example `-1001234567890`.

The URL and the headers are static. Only the body is templated.

!!! warning "A bad setting turns the webhook off quietly"
    Only an invalid `EVENT_WEBHOOK_ENABLED` stops startup. A bad URL, method, headers, events or chat id list logs one warning that names the variable and ends with `event webhook disabled`. The backup keeps running without the webhook. Check the logs after every change to an `EVENT_WEBHOOK_*` value.

When the configuration is valid, startup logs the method and the selected events, for example:

```text
EVENT_WEBHOOK enabled - POST on message_deleted, message_edited
```

When `EVENT_WEBHOOK_CHAT_IDS` is set, the line ends with `, restricted to N chat(s)`, where N is the number of ids parsed.

## Placeholders

| Placeholder | `message_new` | `message_edited` | `message_deleted` |
|-------------|---------------|------------------|-------------------|
| `event` | `message_new` | `message_edited` | `message_deleted` |
| `account_id` | Archive account id | Archive account id | Archive account id |
| `chat_id` | Chat id as the archive stores it | Chat id as the archive stores it | Chat id as the archive stores it |
| `chat_title` | Chat title from the archive | Chat title from the archive | Chat title from the archive |
| `message_id` | Telegram message id | Telegram message id | Telegram message id |
| `sender_id` | Sender's Telegram id | Sender's Telegram id | Sender's Telegram id |
| `sender_name` | Sender name | Sender name from the archive | Sender name from the archive |
| `date` | Time the message was sent, with an offset, such as `2026-09-28T10:00:00+00:00` | Telegram's edit time, with an offset, such as `2026-09-28T10:00:00+00:00`. Blank when the edit event carries no edit time, which the archive accepts only for a message that was never edited before. | Time the deletion was observed, in UTC with no offset and with microseconds, such as `2026-09-28T10:00:00.400369`. A deletion replayed after a restart carries the replay time. |
| `text` | The message text or caption | The new text | The archived text of the deleted message |
| `old_text` | Blank | The previous archived text | Blank |
| `new_text` | Blank | The new text | Blank |
| `media_type` | Media type of the message | Media type of the edited message | Archived media type |
| `is_outgoing` | `1` when the account that runs the archive sent the message, else `0` | Same | Same |

For an edit or a deletion of a message that came from a single-chat import, `is_outgoing` can be `0` for your own message. A JSON export stores the sender's id, so the next backup corrects it. An HTML export has no sender id, so that correction does not reach its messages.

`chat_title` always comes from the archived chat. For a private chat it is `First Last (@username)` when a name is stored, the bare username when only the username is stored, and blank when the archive holds neither. A chat the archive does not hold also renders blank.

## Template syntax

- A placeholder is `{name}` or `{name|filter}`.
- Every other brace passes through unchanged, so a JSON template keeps its own braces.
- Substitution runs in one pass. A value that contains `{event}` stays as the literal text `{event}`.
- A missing value renders as an empty string. So does an unknown placeholder name.
- Dates render as ISO-8601. A deletion date carries microseconds and the other dates do not, so a receiver that parses `date` should accept both forms.

The filters are:

| Filter | Effect |
|--------|--------|
| `jsonescape` | Escapes the value for use inside a JSON string. Adds no quotes. UTF-8 and emoji stay as they are. |
| `urlencode` | Percent-encodes every character that is not a letter, a digit or one of `_.-~`. |
| `raw` | Inserts the value unchanged. |

A placeholder without a filter, or with an unknown filter, gets the automatic filter. It follows the `Content-Type` header:

| Content-Type | Automatic filter |
|--------------|------------------|
| `application/json` or any `+json` type | `jsonescape` |
| `application/x-www-form-urlencoded` | `urlencode` |
| anything else | `raw` |

`jsonescape` adds no quotes, so write them yourself around string values: `"message":"{text}"`, not `"message":{text}`. With `raw`, keeping the body valid is up to you.

## Default body

With `EVENT_WEBHOOK_BODY_TEMPLATE` empty, the body is this JSON:

```json
{"event":"{event}","account_id":{account_id},"chat_id":{chat_id},"chat_title":"{chat_title}","message_id":{message_id},"sender_id":"{sender_id}","sender_name":"{sender_name}","date":"{date}","text":"{text}","old_text":"{old_text}","new_text":"{new_text}","media_type":"{media_type}","is_outgoing":{is_outgoing}}
```

`account_id`, `chat_id`, `message_id` and `is_outgoing` are JSON numbers. `sender_id` is a string. A field with no value renders as `""`.

A deletion rendered with the default body looks like this. The values are invented:

```json
{"event":"message_deleted","account_id":1,"chat_id":-1001234567890,"chat_title":"Team \"chat\"","message_id":42,"sender_id":"777","sender_name":"Sender A","date":"2026-09-28T10:00:00.400369","text":"hello\nworld {event}","old_text":"","new_text":"","media_type":"","is_outgoing":0}
```

The `jsonescape` filter escaped the quotes in the title and the line break in the text. The `{event}` inside the message text stayed as literal text.

## Recipes

Each recipe goes in `.env` next to the listener settings. Wrap any value that contains JSON in single quotes, so the `.env` parser keeps it exactly as written. Every recipe assumes the prerequisites:

```bash
ENABLE_LISTENER=true
LISTEN_DELETIONS=true
EVENT_WEBHOOK_ENABLED=true
```

### Generic JSON receiver

Leave the template empty to get the default body.

```bash
EVENT_WEBHOOK_URL=https://hooks.example.com/telegram
```

### ntfy, JSON body to the server root

The topic is part of an ntfy URL, and the URL cannot change per event. Publishing JSON to the server root lets the body set the topic and a title that names the event and the chat.

```bash
EVENT_WEBHOOK_URL=https://ntfy.example.com
EVENT_WEBHOOK_BODY_TEMPLATE='{"topic":"archive-events","title":"{event} in {chat_title}","message":"{text}"}'
```

### ntfy, plain text to a topic URL

The `text/plain` type selects the `raw` filter, so the text goes out as it is.

```bash
EVENT_WEBHOOK_URL=https://ntfy.example.com/archive-events
EVENT_WEBHOOK_HEADERS='{"Content-Type":"text/plain; charset=utf-8","Title":"Telegram archive"}'
EVENT_WEBHOOK_BODY_TEMPLATE={event} in {chat_title}: {text}
```

### ntfy with an access token

Add the token as a header to either ntfy recipe. `EVENT_WEBHOOK_HEADERS` holds every header in one JSON object. With the plain-text recipe, add `Authorization` to that recipe's object. On its own, the backup adds the JSON `Content-Type` for you.

```bash
EVENT_WEBHOOK_HEADERS='{"Authorization":"Bearer <token>"}'
```

### Form-encoded receiver

The form type selects the `urlencode` filter for every placeholder.

```bash
EVENT_WEBHOOK_URL=https://hooks.example.com/telegram
EVENT_WEBHOOK_HEADERS='{"Content-Type":"application/x-www-form-urlencoded"}'
EVENT_WEBHOOK_BODY_TEMPLATE=event={event}&chat={chat_title}&text={text}
```

### Act on new messages in one chat

This sends only ids, so no message text or name leaves the archive:

```bash
EVENT_WEBHOOK_URL=https://hooks.example.com/telegram
EVENT_WEBHOOK_EVENTS=message_new
EVENT_WEBHOOK_CHAT_IDS=-1001234567890
EVENT_WEBHOOK_BODY_TEMPLATE='{"event":"{event}","account_id":{account_id},"chat_id":{chat_id},"message_id":{message_id},"is_outgoing":{is_outgoing}}'
```

If the automation replies in the same chat, its own replies can trigger it again. How to stop that depends on who sends the reply:

- **The archived account:** ignore requests where `is_outgoing` is `1`.
- **Another bot or account:** its replies arrive with `is_outgoing` `0`. Add `"sender_id":"{sender_id}"` to the template and ignore that sender.
- **Several archived accounts in the same chat:** each one sends its own request, and a reply that is outgoing for one is incoming for the others. Act on a single `account_id`, or ignore the sender as above.

A new message fires once because the archive already holds it when Telegram delivers it again. With `DELETION_MODE=hard` a deleted message is gone, so a repeat delivery after a restart can fire a second time. If a second run would do harm, ignore repeats of the same `account_id`, `chat_id` and `message_id`.

## Delivery

The listener hands each request to a background task and never waits for it. An event gets up to 3 attempts within a few seconds. If your receiver stays unreachable, the event waits in the archive database and is [sent again](#retries-after-an-outage) for up to 24 hours. An event can still be lost, for example when the backup is killed. If your automation must not miss a message, treat the webhook as a prompt to look and also check the archive on a schedule.

- Each attempt has a 5-second timeout.
- There are up to 3 attempts. The second waits 1 second and the third waits 4 seconds.
- The backup retries three kinds of failure: transport errors, such as a timeout or a refused connection, HTTP 429, and any 5xx response.
- A retry can deliver the same event twice, for example when your receiver handled the request but answered too late.
- The events of one message arrive in order. While one of them is retried, the later edits and the deletion of that message wait behind it. If it goes to the archive database, they wait there behind it. Once it is given up, the next one goes out. Events of other messages do not wait, so they can arrive in another order.
- Any status below 300 counts as success.
- A 3xx or any other 4xx response is a permanent failure. The event is not sent again. Redirects are never followed, so set `EVENT_WEBHOOK_URL` to the final URL.
- When 100 deliveries are already in flight, new events are dropped. An event that waited for a name or a long text waits for a free place instead. At most 8,192 such events can be undelivered at once. Past that they are dropped too.
- After a restart the listener [replays what it missed](listener.md#catching-up-after-a-disconnect), so the events arrive in one burst. Edits and deletions made in supergroups and channels during the outage are not replayed, so they fire no event. With `message_new`, that includes new messages from the outage that the backup has not stored yet. Their `date` is the time they were sent. Past 100 in flight the rest are dropped, logged only at DEBUG.
- A failed or dropped event is gone, and the archive itself is unaffected.
- Shutdown gives running deliveries up to 2 seconds. Then it stores the events that have not arrived, and the next start sends them.

After the last attempt fails, the log shows one line with the event and the HTTP status or the error type:

```text
Event webhook delivery failed (<event>: <reason>)
```

An unexpected error inside the delivery task, one that is not an HTTP failure or a transport error, logs this line instead and also counts as a failure:

```text
Event webhook delivery task failed: <error type>
```

With `LOG_LEVEL=DEBUG`, each delivery also logs `Event webhook delivered (<event>)` and each drop logs `Event webhook dropped: <n> deliveries already in flight`. See [Monitoring and troubleshooting](../operations/troubleshooting.md) for reading the logs.

### Retries after an outage

When the 3 attempts fail with a transport error, HTTP 429 or a 5xx response, the backup stores the event in the archive database. It sends the event again after 30 seconds, and the wait doubles after each failure up to `EVENT_WEBHOOK_RETRY_MAX_SECONDS`. This goes on after a restart.

- While the receiver answers nothing, only 10 messages are tried at a time. The rest of the queue follows once an event gets through.
- An event is given up when its next retry would come later than `EVENT_WEBHOOK_RETRY_HOURS` after it was stored, or when the receiver refuses it with a permanent failure. An event that grew too old while the backup was off gets one last try.
- At most 8,192 events wait for each account. Past that, new events that fail are dropped.
- The request body is stored as it was rendered. The URL and the headers are not stored: a retry uses the current ones. A change of the template, the events or the chat ids does not affect events that already wait.
- Your receiver can get events that are hours old. Check `date` if that matters, or set `EVENT_WEBHOOK_RETRY_HOURS=0`. That also gives up the events that already wait.
- The stored bodies can hold message text. They are in the `app_settings` table, in rows whose key starts with `event_webhook.queue.`, and `GET /api/admin/settings` shows them to the master login. `PUT /api/admin/settings/{key}` refuses these keys. A row is deleted when its events arrive or are given up.

When the backup gives up a stored event, it logs:

```text
Event webhook given up (<event>: <reason>)
```

### Monitoring deliveries

The viewer's `GET /api/health` shows the delivery counts of the event webhook. It needs no login, so the counts hold no chat, message or account:

```json
{"status": "ok", "database": "connected", "event_webhook": {"pending": 3, "failed": 0, "dropped": 0}}
```

| Count | Meaning |
|-------|---------|
| `pending` | Events that wait in the archive database for a retry now. It returns to `0` when your receiver has them all. |
| `failed` | Events given up since the first start with these counts: too old, refused by the receiver, or not stored because of a database error. |
| `dropped` | Events dropped because too many were undelivered at once, or because a stop left no time to store them. |

`failed` and `dropped` only grow, also over restarts. Alert when one of them increases, or when `pending` stays above `0`. The counts are the sum of all accounts. The backup writes them within about 5 seconds of a change, and they stay as they are while it is off. `event_webhook` is absent until a backup with a working webhook has started. A webhook problem never changes `status`, so the container stays healthy.
