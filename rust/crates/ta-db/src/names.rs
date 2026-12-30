use crate::Database;
use ta_config::{AccountFilters, chat_match_name};

type Row = (i64, Option<String>, Option<String>, Option<String>);

/// Each stored chat of this account and its name, as title patterns see it.
/// None is a chat without a name: no pattern matches it.
pub async fn chat_match_names(
    db: &Database,
    account: i32,
) -> sqlx::Result<Vec<(i64, Option<String>)>> {
    const SQL: &str = "SELECT id,title,first_name,last_name FROM chats WHERE account_id=$1";
    let rows: Vec<Row> = match db {
        Database::Sqlite(p) => sqlx::query_as(SQL).bind(account).fetch_all(p).await?,
        Database::Postgres(p) => sqlx::query_as(SQL).bind(account).fetch_all(p).await?,
    };
    Ok(rows
        .into_iter()
        .map(|(id, title, first, last)| {
            let name = chat_match_name(title.as_deref(), first.as_deref(), last.as_deref());
            (id, name)
        })
        .collect())
}

/// Apply the media skip patterns to the stored chat names, for work that
/// starts from the archive and not from Telegram's dialogs.
pub async fn observe_stored_titles(
    db: &Database,
    account: i32,
    filters: &mut AccountFilters,
) -> sqlx::Result<()> {
    if !filters.skip_media_title_patterns.is_empty() {
        for (id, name) in chat_match_names(db, account).await? {
            filters.observe_title(id, name.as_deref());
        }
    }
    Ok(())
}
