### Fixed

- Event webhooks for one message now arrive in order. Before, an edit or a deletion could arrive before the new message while the new message was retried. Events of other messages do not wait. (#1063)
