CREATE TABLE IF NOT EXISTS drafts (
    account_id INTEGER NOT NULL,
    chat_id BIGINT NOT NULL,
    top_msg_id BIGINT DEFAULT '0' NOT NULL,
    saved_peer_id BIGINT DEFAULT '0' NOT NULL,
    status VARCHAR(16) NOT NULL,
    latest_text TEXT NOT NULL,
    entities_json TEXT,
    reply_to_json TEXT,
    no_webpage INTEGER DEFAULT '0' NOT NULL,
    invert_media INTEGER DEFAULT '0' NOT NULL,
    draft_date TIMESTAMP WITHOUT TIME ZONE,
    created_at TIMESTAMP WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP WITHOUT TIME ZONE NOT NULL,
    cleared_at TIMESTAMP WITHOUT TIME ZONE,
    expires_at TIMESTAMP WITHOUT TIME ZONE,
    PRIMARY KEY (account_id, chat_id, top_msg_id, saved_peer_id)
);

CREATE TABLE IF NOT EXISTS draft_versions (
    id SERIAL NOT NULL,
    account_id INTEGER NOT NULL,
    chat_id BIGINT NOT NULL,
    top_msg_id BIGINT DEFAULT '0' NOT NULL,
    saved_peer_id BIGINT DEFAULT '0' NOT NULL,
    text TEXT NOT NULL,
    char_count INTEGER NOT NULL,
    entities_json TEXT,
    reply_to_json TEXT,
    reason VARCHAR(16) NOT NULL,
    captured_at TIMESTAMP WITHOUT TIME ZONE NOT NULL,
    expires_at TIMESTAMP WITHOUT TIME ZONE NOT NULL,
    PRIMARY KEY (id),
    FOREIGN KEY (account_id, chat_id, top_msg_id, saved_peer_id)
        REFERENCES drafts (account_id, chat_id, top_msg_id, saved_peer_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS draft_consumptions (
    account_id INTEGER NOT NULL,
    chat_id BIGINT NOT NULL,
    message_id BIGINT NOT NULL,
    consumed_at TIMESTAMP WITHOUT TIME ZONE NOT NULL,
    PRIMARY KEY (account_id, chat_id, message_id)
);

CREATE INDEX IF NOT EXISTS ix_drafts_account_updated ON drafts (account_id, updated_at DESC);

CREATE INDEX IF NOT EXISTS ix_drafts_expires_at ON drafts (expires_at);

CREATE INDEX IF NOT EXISTS ix_draft_versions_slot_captured ON draft_versions (account_id, chat_id, top_msg_id, saved_peer_id, captured_at DESC);

CREATE INDEX IF NOT EXISTS ix_draft_versions_expires_at ON draft_versions (expires_at);

CREATE INDEX IF NOT EXISTS ix_draft_consumptions_consumed_at ON draft_consumptions (consumed_at);
