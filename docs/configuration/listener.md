# Real-time listener

## What it is

A scheduled backup only sees Telegram when it runs. The listener keeps each account connected between runs and writes changes into the archive as they happen: new messages and their media, edits, chat actions and reactions. Every five minutes it also fetches the files of [custom emoji](media.md#custom-emoji) it saw for the first time, unless a backup run is in progress.

The listener is on by default since 9.2.0. `ENABLE_LISTENER` turns it off:

```ini
ENABLE_LISTENER=false
```

With the listener off, the scheduled full pass is the only capture, and `SCHEDULE` defaults to every 6 hours instead of once a day. See [Schedule and backup tuning](schedule.md).

The supported way to run the listener is the `schedule` command. The shipped compose file runs that command in the backup container. The scheduler starts one listener per configured account, on that account's shared Telegram connection. A one-shot `archive-tg backup` never starts it.

A watchdog checks the listeners once a second and restarts a dead one after a 5-second pause. Healthy accounts are left alone.

When the archive cannot store a live update, for example because the database restarts, the listener stays connected and tries the same update again, after 1, 2, 4, 8 and 10 seconds. The log shows `Error storing a live update` once for each kind of error. Newer updates wait behind it, reactions included, so nothing is lost or stored out of order. If the last try fails too, the listener ends and the watchdog restarts it. Telegram then sends the update again, but not the reactions that came in between.

While a listener runs, it stamps a heartbeat in the database every 30 seconds. The viewer's **Live** line, Archive status and `archive-tg status` count a listener as running only while that stamp is under three minutes old, so a killed container or a power cut does not read as a running listener.

## Catching up after a disconnect

Telegram keeps the updates a client missed for a while and hands them over when the client asks for them. The official apps ask on every new connection, and the listener does the same. Each time a listener starts or restarts, it first attaches its handlers and only then reconnects and asks Telegram for what it missed. New messages from the outage are then saved in every chat as if they had just happened. Edits and deletions depend on the kind of chat:

- **Private chats and basic groups.** Telegram replays them while the listener reconnects. Deletions still need `LISTEN_DELETIONS=true`.
- **Supergroups and channels.** The listener does not record them, and no [event webhook](event-webhook.md) fires for them. To get them back, set [`SYNC_DELETIONS_EDITS=true`](schedule.md#sync_deletions_edits), which is off by default. Each backup run then reads the archived messages again, or only [the recent ones](schedule.md#sync-window), and records what changed. With the setting off, the next backup run brings only the new text of messages that arrived since the last run. It brings no deletions.

A process restart is covered the same way. The Telegram library keeps its update state in the session file, and on its first start the listener asks Telegram for everything since that state, after its handlers are attached. The log does not say how much it asks for. It shows that the listener starts and that it runs:

```text
Starting real-time listener...
Real-time listener started successfully
```

If the start fails, the log shows `Failed to start listener:` or `Cannot start listener:` with the cause, and the watchdog tries again. A new login has no saved state, so there is nothing to replay. The first start after 9.x copies the update state from the Telethon session. That line ends its brackets with `with its update state`, or with `without saved update state` when there was none to copy.

A replay is handled exactly like live updates:

- Replayed deletions, which come only from private chats and basic groups, are applied only with `LISTEN_DELETIONS=true`. They count against the [mass-operation limit](#mass-operation-protection). In a chat with more than 10 deletions during the downtime, the 11th and later are blocked and logged. They are recorded later only if `SYNC_DELETIONS_EDITS` is on (off by default), or in the [one exception](#mass-operation-protection) of an update that arrives twice.
- A replayed deletion is dated when the listener applies it, not when it happened. The soft-delete time and the webhook `date` are the replay time.
- Replayed new messages notify the viewer and Web Push like live ones.
- After a crash, up to a minute of updates can arrive twice. Most of them change nothing the second time, but this is no promise that each effect happens once. A viewer event can be sent again, and two different edits of one second can both be applied and announced again. The later one still ends up in the archive. A deletion that the limit blocked is decided again.

A short network blip that the Telegram library reconnects by itself is covered too. The handlers stay attached, and the missed updates arrive once the library notices the gap, within 15 minutes at most. This includes edits and deletions in supergroups and channels.

Some things are not replayed:

- Edits and deletions in supergroups and channels after a restart, as described at the start of [Catching up after a disconnect](#catching-up-after-a-disconnect).
- A restart after a one-shot command. Any command that connects with the same session (see [One client per session](../getting-started/telegram-login.md#one-client-per-session)) saves the current update state into it, so a listener started after it has nothing left to replay. Edits and deletions made before that are recorded only if `SYNC_DELETIONS_EDITS` is on (off by default).
- A very long outage. When Telegram answers that too much was missed, for the account or for one chat (roughly 100 or more updates in one supergroup or channel), the listener drops that replay and logs a warning that contains `replay as too long`. It names neither the chat nor its id, unless `LOG_CHAT_TITLES=true`, which adds the channel's title and id: `replay as too long: "Demo News" (id -1001234567890) (pts A→B)`. With it on, remove them from logs before you paste them anywhere. New messages from the gap still arrive with the next backup. Edits and deletions in the gap come back only if `SYNC_DELETIONS_EDITS` is on (off by default), and with `SYNC_DELETIONS_EDITS_DAYS` above 0 only for messages posted inside that window, or later when [the rotation of older messages](schedule.md#sync-rotation) reaches them, see [Checking only recent messages](schedule.md#sync-window). A message posted and deleted inside the gap cannot be recovered. The listener asks for the replay of every saved channel it has an access hash for as soon as the saved state is loaded, instead of 15 minutes later. A channel that Telegram rate-limits then (a FloodWait) is retried 15 minutes later, so on an account with many channels its gap can still grow past the limit.
- A stop during the replay. `docker stop` while the replay runs can lose the updates still being handled; the library saves its state as it shuts down.
- Reactions. They carry no update counter, so a restart does not replay them. When a listener starts after at least two minutes offline, the next backup checks recent messages once for missed reactions, unless `LISTEN_REACTIONS=false`. A listener that only loses its connection and keeps running does not cause this check. The reaction re-sweep covers both cases. It is off by default. Set `REACTION_RESWEEP_DAYS` above 0 to turn it on.
- Reactions you add from another device, which Telegram does not always push. See [Reactions](#reactions).

That is why the daily full pass stays on.

!!! warning "Standalone entry point"
    `python -m telegram_archive.listener` starts a second Telegram client per account. Use `schedule` with `ENABLE_LISTENER=true` instead. See [One client per session](../getting-started/telegram-login.md#one-client-per-session).

## Settings

The `LISTEN_*` switches and `REACTION_DEBOUNCE_SECONDS` take effect only when `ENABLE_LISTENER=true`. Boolean values accept `1`, `true`, `yes` or `on` to turn a setting on, and `0`, `false`, `no` or `off` to turn it off. Any other value stops startup with an error that names the variable.

| Variable | Default | What it does |
|----------|---------|--------------|
| `LISTEN_NEW_MESSAGES` | `true` | Save new messages as they arrive. |
| `LISTEN_NEW_MESSAGES_MEDIA` | `true` | Download the media of new messages at once instead of at the next backup run. |
| `LISTEN_EDITS` | `true` | Apply text edits and keep the previous text as a version. |
| `LISTEN_DELETIONS` | `false` | Process deletions. When off, deletions are only counted. |
| `DELETION_MODE` | `soft` | `soft` marks a message deleted and keeps it. `hard` removes it. Also governs the `SYNC_DELETIONS_EDITS` pass of the scheduled backup. |
| `LISTEN_DRAFTS` | `false` | Keep unsent drafts and their earlier versions. See [Unsent drafts](#drafts). |
| `DRAFT_RETENTION_DAYS` | `7` | How many days a lost draft and the earlier versions of a draft stay, from `1` to `36500`. Then they are deleted. |
| `LISTEN_CHAT_ACTIONS` | `true` | Save service messages such as joins, leaves, title and photo changes. |
| `LISTEN_REACTIONS` | `true` | Capture per-emoji reaction counts live. |
| `REACTION_DEBOUNCE_SECONDS` | `1.5` | How often buffered reaction updates are written. Values below `0.1` are raised to `0.1`. |

For the rate-limit settings, see [Mass-operation protection](#mass-operation-protection).

## Which chats it follows

The listener keeps a set of tracked chats. It loads the set when it connects and reloads it after every scheduled backup. If a reload fails, the previous set stays in use.

In type-based mode, only an exclusion stops live updates to a stored chat, including edits and deletions. An exclusion is a global or matching per-type exclude list, or a title that matches `EXCLUDE_CHAT_TITLE_PATTERNS`. The listener keeps the messages it already stored. A changed setting applies after a restart. A reaction that arrived just before that restart and was not written yet is dropped too.

When a new message or an edit identifies the chat type, the listener accepts a first event from an unseen chat if the backup's chat filter would accept it. That filter covers the exclude lists, the include lists, the [title patterns](choosing-chats.md#match-chats-by-title) and `CHAT_TYPES`. See [Choosing chats](choosing-chats.md). A first message from a bot is judged as a private chat until the next backup run classifies it.

Other first events from an unseen chat need an explicit include, because `CHAT_TYPES` alone does not admit them. These are chat actions, deletions, pins and reactions, and a message or an edit that Telegram sends without enough details to tell the chat type. The chat must be in an include list or an include folder, or the event must tell a title that matches `INCLUDE_CHAT_TITLE_PATTERNS`. A rename tells the new title. Deletions, pins and reactions never tell one. If you set any global include (`GLOBAL_INCLUDE_CHAT_IDS`, `GLOBAL_INCLUDE_FOLDER_IDS` or `INCLUDE_CHAT_TITLE_PATTERNS`), the per-type include lists and folders do not count.

`GLOBAL_EXCLUDE_CHAT_IDS` and `EXCLUDE_CHAT_TITLE_PATTERNS` apply to these events too. When the event does not tell the type, the listener cannot check the per-type exclude lists, so a chat that is in both an include list and a per-type exclude list can be stored.

The listener follows renames at once, also with `LISTEN_CHAT_ACTIONS=false`. The new title comes from the rename itself or from the chat details that Telegram sends with a message:

- When the new title matches `EXCLUDE_CHAT_TITLE_PATTERNS`, live updates stop. When a later title no longer matches, they start again.
- When the new title matches `SKIP_MEDIA_CHAT_TITLE_PATTERNS`, new media is no longer downloaded. When a later title no longer matches, downloads start again.
- When the new title no longer matches `INCLUDE_CHAT_TITLE_PATTERNS`, live updates of a stored chat go on, but scheduled backups leave the chat out.

A new title that changes one of the first two answers is stored in the archive, so the answer stays the same after a restart.

When `CHAT_IDS` is set, the listener processes only those chats, plus supergroups adopted through `FOLLOW_CHAT_MIGRATIONS`. `EXCLUDE_CHAT_TITLE_PATTERNS` then leaves out only adopted supergroups, never a chat in `CHAT_IDS`.

The listener skips forum topics listed in `SKIP_TOPIC_IDS`. That covers their new messages, edits, chat actions and reactions.

## New messages

With `LISTEN_NEW_MESSAGES=true`, the listener saves each new message as it arrives. It stores the text, the sender, the chat, the album id, the link preview, a poll with its question, answers and results, the forward origin and the formatting.

In a group, Telegram often sends only the sender's id. The listener then takes the name from that account's own private chat with the sender. Otherwise it asks Telegram through the same account. The message is saved and shown first, and its name appears a moment later, so a slow or refused request delays no message. A Web Push for the message waits up to 5 seconds for the name. A line such as "Someone joined the group" gets the person's name the same way. A message sent as a channel that is not archived gets the channel's title the same way. This works only when the account's session knows the channel. If it does not, the name stays empty until the next backup fills it in. When Telegram refuses that channel, the listener does not ask for it again for an hour.

A forwarded message shows "Forwarded from" and the source as soon as it arrives. The name comes from the message or from the details that Telegram sends with it. If both lack the name, the listener uses the name in that account's own chat with the source. It never uses a name that only another account has stored, and it does not ask Telegram for one. Without a name, the viewer shows the source's ID. A later edit or backup adds the name if it brings one. An open page shows what an edit adds at once, without a reload. If the edit changes nothing else, the message is not marked as edited and no earlier version is kept. When Telegram delivers the same message again, the source that was stored first stays, and open pages get that one. If the archive lacked a part of that source, the message adds it, and an open page shows it at once. An update that names another source adds nothing to the stored one.

One request serves all messages of a person that wait at that time. When Telegram asks for a flood wait, all lookups of that account pause until it ends. After `MAX_FLOOD_RETRIES` waits, or one above `MAX_FLOOD_WAIT_SECONDS`, the listener gives up on that person. At most 4096 messages per account wait at once. Messages beyond that are stored without a lookup, and the log says how many. A sender name that stays missing is filled in when a later backup reads the message again. A line that says "Someone" stays as it is.

The listener downloads the media at once by default. With `LISTEN_NEW_MESSAGES_MEDIA=false` it waits for the next scheduled backup. Each account's listener downloads at most 3 files at the same time. The message itself is saved at once and only its file waits, so a catch-up that replays many messages with media does not start every download together and run into Telegram's rate limits. It applies the same rules as the backup: the `DOWNLOAD_MEDIA` switch, the size cap, media types, document MIME types, YouTube previews, `SKIP_MEDIA_CHAT_IDS`, `SKIP_MEDIA_CHAT_TITLE_PATTERNS` and deduplication. See [Media downloads](media.md). A wait that Telegram asks for pauses files only, and the [retry limits](schedule.md) of the backup apply. A file that still fails stays pending, and a later backup tries it again within its [retry limits](media.md#across-runs) and filters.

Telegram sends only the start of a very long formatted message. The listener saves that text at once and replaces it when the rest arrives. If it stops before that, or Telegram asks for a flood wait, it asks again at the next start, for at most 512 texts at each start. The webhook of that message or edit waits for the rest. If Telegram does not send it, the webhook carries the text that arrived. When the message is edited again before the rest arrives, the saved earlier version and the old text in the webhook of the new edit keep only the start.

Telegram dates edits to the second. Two edits of one second that look the same as they arrive can share one saved version and one webhook, and that webhook can describe the earlier edit. When the request for the newest one succeeds, the archive and the viewer have the newest text. With a full queue, the request waits for the next start. After a restart, Telegram can send the same start again while a request for the rest runs. The later request then decides, and if Telegram refuses it, only the start stays.

## Edits

The listener applies an edit only when the text or the formatting changed and the edit is not older than the stored version. An edit that carries no date is applied only when the message was never edited before. An edit to a message that is not in the archive yet stores the message, with its current text and edit time, the way a new message is stored. It is stored quietly: the message is not new, so the viewer gets no new row, no notification or Web Push is sent, and no `message_edited` webhook fires. It counts as **Stored as new messages** in the listener's statistics, apart from the skipped edits. That needs `LISTEN_NEW_MESSAGES`, and the text from before the edit is not known unless a backup run read it at the same time, in which case it is kept as an earlier version.

When an edit is applied, the previous text and its formatting are saved as a version, named as seen by the listener. The viewer marks the message with a pencil and the number of saved versions, says when the last edit was, and lets you open the earlier texts. See [Reactions, edits and deletions](../viewer/using-the-viewer.md#reactions-edits-and-deletions).

![The edit history of a message edited twice](../images/screenshots/edit-history.png)

Telegram moves a message's edit time when only its reactions change, and flags that edit as one not to show. The archive keeps the flag beside the edit time, and the viewer does not mark or count such a message as edited unless it kept an earlier text.

An edit that replaces the photo or file is an edit too, even with the same caption. The old media stays in the archive, as a version beside the earlier text, and the new one is downloaded by the same rules as a new message's media: `LISTEN_NEW_MESSAGES_MEDIA`, `SKIP_MEDIA_CHAT_IDS`, `MAX_MEDIA_SIZE_MB` and the media type filters. A new file the listener does not fetch waits for the backup's pending downloads. An old file that was still downloading when the edit came can stay missing if the listener stops at that moment, because Telegram no longer has it. The sync (`SYNC_DELETIONS_EDITS`) does the same for edits it finds. Only an edit Telegram shows replaces media, or a hidden edit newer than the edit the archive holds. A reaction arrives as a hidden edit; it moves the edit time and hides the edit before it, so when it carries another photo or file than the archive holds, the media was replaced since the archive last read the message. A hidden edit at the edit time the archive holds replaces nothing. Media the archive cannot identify, from a Telegram Desktop import or an older file name that does not start with Telegram's id, is not compared. Nor is a link preview's card picture, which Telegram can change for a message nobody edited.

An edit that changes only the formatting, such as a word made bold, is an edit too: it saves a version with the old formatting, moves the edit time and fires the webhook, with the same old and new text. It needs an edit time newer than the stored one, since every edit moves it. The edit time counts whole seconds, and a bot can edit twice within one, so a live edit with other formatting at the stored edit time is applied too. The block tree of a Rich Text Editor message is formatting as well, and its old tree is kept in the version. An edit Telegram hides replaces no formatting. It only fills the formatting of a message archived before the archive kept formatting.

Since 9.0 the backup and the listener store an empty formatting list for a message with no formatting, so bold added later to a plain message is an edit too. A message archived before 9.0 has no list: its formatting is unknown, and formatting that appears on it is filled in without a version or a new edit time. A read that finds it still plain leaves it unknown.

## Polls and link previews

A poll's votes and closing, and a link preview Telegram fills in or changes later, are kept beside the first capture. The first capture stays in the message's `raw_data`. Each later state the archive sees is added as a snapshot, and a state equal to the newest kept one adds nothing. The viewer shows the newest. See [Poll and link preview snapshots](../reference/api.md#poll-and-link-preview-snapshots).

With `LISTEN_EDITS=true` the listener compares the poll and the preview of every edit event, whatever happened to the text, and keeps the poll updates Telegram sends when votes change. A poll update that names only the poll, not the message, is matched to the archived messages that hold it. That lookup reads the messages table, so its answer is kept in memory for the listener's run, and a poll the archive does not hold is not looked up again for 6 hours, unless the listener stores a message with that poll first. Telegram does not send a poll update for every vote in every chat, so the scheduled sync (`SYNC_DELETIONS_EDITS`) compares them too, on every message it reads, and so does a backup that reads a message again. A preview Telegram resolves only through a page update, with no edit of the message, is seen on the next such read. Live locations are not followed: they stay as first captured.

## Deletions

Deletions are ignored unless `LISTEN_DELETIONS=true`. `DELETION_MODE` then decides what happens:

| Mode | Effect |
|------|--------|
| `soft` (default) | The listener marks the message deleted, keeps it, and records the first deletion time. The viewer keeps its text and marks it with a faint wash and `deleted` before its time, and lists it in **What changed**. |
| `hard` | The message row is removed, together with its saved versions, its poll and link preview snapshots, its media rows, their transcripts, its reactions and their history. |

!!! tip "Keep evidence with soft mode"
    If the archive exists to keep a record of what was said, use `soft`. A hard deletion cannot be undone.

For private chats and basic groups, Telegram reports a deletion without a chat id. The listener then searches that account's archive for the message id. It skips channels and supergroups in this search. It applies the deletion only when exactly one chat holds that id. When no chat or several chats match, the deletion is skipped.

!!! warning "Only soft or hard"
    `DELETION_MODE` accepts only `soft` or `hard`. Any other value stops both the backup and the viewer at startup.

## Unsent drafts { #drafts }

Telegram syncs the text you type in a chat to all your devices, before you send it. If one app clears that text, it is gone everywhere. With `LISTEN_DRAFTS=true` the listener keeps these drafts, so you can recover a long message you lost. The setting is off by default:

```ini
LISTEN_DRAFTS=true
DRAFT_RETENTION_DAYS=7
```

`DRAFT_RETENTION_DAYS` is a whole number of days from 1 to 36,500, and 7 by default. Any other value stops startup with an error. Drafts follow the same [chat rules](#which-chats-it-follows) as messages: a draft in a chat you exclude is never stored.

Only the owner sees drafts in the viewer, that is, the master login or a proxy admin. Viewer accounts, share links and anonymous visitors get nothing. Drafts are not messages: they are in no search result, statistic, message export, share link, webhook or notification. See [Unsent drafts in the viewer](../viewer/using-the-viewer.md#drafts).

Drafts are in the archive database, in two tables of their own, `drafts` and `draft_versions`. So a full copy of the database, such as a SQLite file copy or a `pg_dump`, holds every draft that was not discarded or deleted before the copy. [Merging two archives](../operations/maintenance.md#merge-two-archives) copies the drafts too. A third table, `draft_consumptions`, holds the ids of the messages that already deleted a draft or can no longer delete one, and no text. The listener forgets an id soon after `DRAFT_RETENTION_DAYS` days, and keeps only the date up to which it forgot them. A copy you made earlier keeps its drafts, also after the archive deletes them.

### Which versions are kept { #draft-versions }

The archive always holds the current text of a draft. It also keeps an earlier version in these cases:

| Version | Kept when |
|---------|-----------|
| First | The draft appears in the archive. |
| Before shrink | A text of 20 characters or more loses at least 25% of its length, or at least 80 characters. The version is the longer text, before the cut. |
| Growth | The text has at least 250 characters more than the newest version. |
| Checkpoint | The text changed, and the newest version is at least 60 seconds old. |
| Cleared | The draft disappeared and was not sent. |

A text equal to the newest version adds nothing. A draft keeps at most 20 versions. The longest one and the newest ones stay, and the oldest of the others go first.

### When drafts are deleted { #draft-retention }

| Case | What happens |
|------|--------------|
| You send the draft | The listener deletes the draft and all its versions, because the message is now in the chat. A small change right before you send still counts as the same text. So does the first part of a long text that Telegram splits. The message must come from the same field: the same text sent in another topic, or in another chat inside Saved Messages, deletes nothing. One message deletes one draft, also when another field has the same text, when Telegram sends the message again, or after a restart. A message older than `DRAFT_RETENTION_DAYS` days deletes nothing, for example when the listener was off for longer than that. The draft then becomes a lost draft when it disappears. This stays so when you raise the number later: once the listener has forgotten which messages of a period deleted a draft, no message of that period deletes one again. A message that is older than the draft deletes nothing either, such as one that an import adds later. When Telegram says at what time the draft was cleared, a message you sent after that time deletes nothing. Another message, such as a short "ok" from a second device, does not delete the draft. |
| The draft disappears and was not sent | It becomes a lost draft. The text and its versions stay for `DRAFT_RETENTION_DAYS` days, and are then deleted. |
| The draft stays in Telegram | The current text stays too, for any length of time. Each earlier version is deleted `DRAFT_RETENTION_DAYS` days after it was kept. |
| The owner discards it in the viewer | The archive deletes the draft and all its versions. Telegram keeps its own copy, so a draft that is still in the message field comes back after the next change or within an hour, while the listener runs with `LISTEN_DRAFTS` on. |
| You exclude the chat with [`EXCLUDE_DELETE_EXISTING=true`](choosing-chats.md#changing-filters-later) | The drafts of that chat are deleted with the rest of the chat. The ids of the messages that already deleted a draft stay for the usual time. So if you include the chat again, such a message deletes no other draft. |
| You exclude the chat without that setting, or skip its topic with `SKIP_TOPIC_IDS` | The listener no longer follows these drafts. A draft that Telegram still held stays as it is, also when you send it, because the archive does not get the message. A lost draft is still deleted when its time is over. |

The listener deletes expired drafts when it starts and then once an hour, but only while `LISTEN_DRAFTS` is on. When you turn it off, the listener stops asking Telegram for drafts, and this automatic deletion stops too. The drafts it stored stay, also after `DRAFT_RETENTION_DAYS`. Two things still delete them: the owner discards one in the viewer, or you exclude the chat with [`EXCLUDE_DELETE_EXISTING=true`](choosing-chats.md#changing-filters-later). Turn `LISTEN_DRAFTS` on again to continue the automatic deletion.

When the listener starts, and then once an hour, it asks Telegram for the list of all current drafts. Drafts written while it was off are added, and a draft that disappeared in that time becomes a lost draft, unless the archive holds the message you sent. This covers every draft: in chats, in forum topics and in the chats inside Saved Messages. After a start, a message you send deletes a stored draft only when Telegram has told what became of that draft, in this list or in an update. Until then the draft stays and the message waits. At most 256 messages wait. Over that, the oldest one no longer waits, and it is not tried again when Telegram tells the state of its draft. Another message that matches the same draft, one that still waits or a later one, can still delete it once that state is known. If none does, the draft stays until Telegram tells that it is gone. If Telegram refuses the request, the log has one warning and the listener goes on.

### What Telegram does not share { #draft-limits }

- Telegram syncs only the draft of a **new message**, with the message it replies to. When you edit a message you already sent, the text you type stays on that device until you save it. Every edit you save is archived with `LISTEN_EDITS=true`. See [Edits](#edits).
- An app sends a draft after a short pause or when you leave the chat, not after each key. The archive holds what Telegram received.
- Drafts in secret chats never leave the device.

## Chat actions and pins

With `LISTEN_CHAT_ACTIONS=true`, a service message is written with its real Telegram id and date. A title or photo change also refreshes the chat row, and a new photo downloads the new avatar. Events that come without a service message are skipped.

Pins and unpins are always captured while the listener runs. No setting turns them off. They are not rate-limited and not filtered by topic.

## Reactions

With `LISTEN_REACTIONS=true`, the listener stores per-emoji counts. It never stores who reacted. Updates are buffered per message and written every `REACTION_DEBOUNCE_SECONDS`, so a burst of changes becomes one write. When an emoji disappears, the listener marks it removed and keeps the row. Every change of an emoji's count also adds a row to the reaction history, so a count that drops from 7 to 5 keeps the 7, and an emoji that is taken back and given again keeps its removal. The backup writes the same history when it reads reactions. Reactions on messages that are not in the archive are skipped.

The listener can miss some reaction changes. Telegram does not reliably push reactions that you add from another device. The listener narrows the gap by also reading the reactions carried on edits and on new messages. It skips partial reaction objects (Telegram flags them `min`), because those can leave out your own reaction. That includes live reaction updates: a partial one is not written and the viewer gets no live change for it, so the reactions catch up at the next full snapshot, from a backup or the re-sweep. To correct counts on older messages, set `REACTION_RESWEEP_DAYS` so each scheduled backup re-checks recent days. See [Schedule and backup tuning](schedule.md).

## Mass-operation protection

A burst of deletions, such as someone clearing a whole chat, could remove large parts of the archive. The listener guards against this with a rate limiter on deletions.

Edits are not limited. An edit keeps the earlier text and its formatting as a version. The only exception is a very long message that is edited again [before its whole text has arrived](#new-messages). Telegram also sends many reaction changes as edit events, so a limit on edits would let a burst of reactions block real edits.

| Variable | Default | What it does |
|----------|---------|--------------|
| `MASS_OPERATION_THRESHOLD` | `10` | Most deletions the listener applies per chat within one window. |
| `MASS_OPERATION_WINDOW_SECONDS` | `30` | Length of the sliding window. It is also how long a chat stays blocked once it goes over the limit. |

Each chat has one sliding window, and only deletions count against it, so edits never use up the budget. With the defaults, the first 10 deletions inside 30 seconds are applied. The 11th goes over the limit. The listener then blocks that chat's deletions for one more window. Edits in that chat are still applied.

The listener does not apply a blocked deletion: the message stays in the archive as it was, and the listener does not queue the deletion, update the viewer or fire a webhook. It keeps every deletion it applied before the chat went over the limit.

There is one exception. If the listener stops or loses the database before it has confirmed that update to Telegram, the next start gets the update again and decides again. When the window has ended by then, a deletion that was blocked can be applied, also with `SYNC_DELETIONS_EDITS=false`.

Every deletion event that had deletions blocked logs one warning with their message ids (never the chat id), and says how to record them:

```text
🛡️ Rate limiter blocked 3 deletion(s), not applied, message ids: 5011, 5012, 5013. SYNC_DELETIONS_EDITS is off, so they stay unrecorded; enable it for a backup run to record them
```

The `SYNC_DELETIONS_EDITS` pass of the scheduled backup re-reads every archived message and records the deletions the listener blocked. With it off, nothing else records them, except the second decision above. With [`SYNC_DELETIONS_EDITS_DAYS`](schedule.md#sync-window) above 0, the pass reads only messages posted in the last N days. A blocked deletion of an older post is recorded by a run with `SYNC_DELETIONS_EDITS_DAYS=0`, or, with [`SYNC_DELETIONS_EDITS_OLDER_PER_RUN`](schedule.md#sync-rotation) set, when the rotation of older messages reaches it. The warning says which.

`archive-tg status --json` and `GET /api/status` show, per account, `deletions_blocked`, the deletions blocked since the listener last started, and `last_rate_limit_at`, when the limiter last tripped. The count starts again at 0 each time the listener starts, a watchdog restart included; `last_rate_limit_at` is kept across restarts. The shutdown summary logs the same count as **Deletions blocked (not applied)**.

The limiter covers the listener only, the restart replay included: a burst of deletions replayed after a restart counts against it like a live one. The `SYNC_DELETIONS_EDITS` pass of the scheduled backup has no such limit.

!!! warning "Checked at startup, even with the listener off"
    Both values must be at least `1`. The backup and the viewer refuse to start otherwise.

!!! note "Retired setting"
    10.0 ignores `MASS_OPERATION_BUFFER_DELAY` with a warning. Remove it. In 9.x it did nothing, but it had to be a number.

## Checking that it runs

In the viewer, the sidebar header shows **Live**, with a green dot, under the archive's name while a listener is active. It stays **Live** while the full pass runs. Its tooltip gives the time of the last full pass. For the master login, the **Live sync** section of Archive status shows one row per account. See [Archive status](../viewer/using-the-viewer.md#archive-status).

On the command line, `archive-tg status` exits 1 when a configured account has no running listener while `ENABLE_LISTENER` is on. See [CLI](../reference/cli.md).

A listener can be running and still receive nothing, for example when the account's session stopped getting updates. Each account's `last_update_at`, in `archive-tg status --json` and `GET /api/status`, is when its listener last handled any Telegram update: a message, an edit, a deletion, a reaction, a pin or a chat action, in any chat, archived or not. It is written with the heartbeat, so it can be up to 30 seconds behind, and it is kept after the listener stops. To alert on it, compare it with the current time and pick a limit that fits how busy your chats are: an account in a few busy groups sees updates every few minutes, an account in quiet chats may see none for hours. For example, with `jq`:

```bash
archive-tg status --json | jq -r '.listeners[] | select(.active) | "\(.account_id) \(.last_update_at)"'
```

Alert when the time printed for an account is older than your limit, or `null` while the listener has been active for longer than it.

`active_since`, `last_update_at` and `last_rate_limit_at` are UTC timestamps with a trailing `Z`. A start time that 9.x wrote has no zone. It is read in the local time zone of the process that shows it, and during a repeated local hour as the first occurrence.

When a listener stops, it logs counters for edits, deletions, new messages and the rate limiter. The edit counters are:

| Counter | Counts |
|---------|--------|
| Received | Every edit event of a chat the listener follows. |
| Applied | Edits that changed the archive: a version was kept. |
| Skipped | Edits that changed nothing (already current, older, or a reaction), and edits of a message not stored yet that the listener could not store either, such as with `LISTEN_NEW_MESSAGES=false`. |
| Stored as new messages | Edits of a message the archive had not stored yet, which the listener stored with its current text. |

## How changes reach the viewer

New messages, edits, deletions, pins and reaction changes the listener applies are passed to the viewer. Service messages saved from chat actions appear after a reload. On PostgreSQL this goes through the database. On SQLite the backup container calls the viewer over HTTP.

The viewer then updates open browsers over a WebSocket, so an open chat shows new messages, edits, deletions, pins and reactions without a reload. Browser and Web Push notifications also depend on the new messages the listener captures. For setup, ports and notification modes, see [Live updates and notifications](../viewer/live-updates.md).

## Related pages

- A voice message the listener downloads can be transcribed right away. See [Voice transcription](transcription.md).
- To send an HTTP request to another system each time the listener applies an edit or a deletion or saves a new message, see [Event webhook](event-webhook.md).
