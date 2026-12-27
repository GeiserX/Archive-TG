### Added

- An event webhook that does not arrive is now sent again for up to 24 hours, also after a restart. Before, it was lost after 3 attempts within a few seconds. `EVENT_WEBHOOK_RETRY_HOURS` sets how long, and `0` turns this off. `EVENT_WEBHOOK_RETRY_MAX_SECONDS` sets the longest wait between two retries. The events wait in the archive database, and no migration is needed. (#1074)
- The viewer's `/api/health` shows how many event webhooks are pending, failed and dropped, so monitoring can alert on them. (#1074)

### Fixed

- Event webhooks for one message now arrive in order. Before, an edit or a deletion could arrive before the new message while the new message was retried. Events of other messages do not wait. (#1063)
