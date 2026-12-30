use crate::Database;
use ta_config::{AccountFilters, stored_match_name};

type Row = (i64, String, Option<String>, Option<String>, Option<String>);

/// Each stored chat of this account and its name, as title patterns see it.
/// None is a chat without a name: no pattern matches it.
pub async fn chat_match_names(
    db: &Database,
    account: i32,
) -> sqlx::Result<Vec<(i64, Option<String>)>> {
    const SQL: &str = "SELECT id,type,title,first_name,last_name FROM chats WHERE account_id=$1";
    let rows: Vec<Row> = match db {
        Database::Sqlite(p) => sqlx::query_as(SQL).bind(account).fetch_all(p).await?,
        Database::Postgres(p) => sqlx::query_as(SQL).bind(account).fetch_all(p).await?,
    };
    Ok(rows
        .into_iter()
        .map(|(id, kind, title, first, last)| {
            let name =
                stored_match_name(&kind, title.as_deref(), first.as_deref(), last.as_deref());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_type_of_a_stored_chat_chooses_its_name() {
        let db = Database::connect("sqlite::memory:").await.unwrap();
        db.migrate().await.unwrap();
        let Database::Sqlite(pool) = &db else {
            unreachable!()
        };
        sqlx::raw_sql(
            "INSERT INTO chats(account_id,id,type,ref,title,first_name,last_name,last_synced_message_id)
             VALUES (1,1,'private','a','Saved Messages','Ann',NULL,0),
                    (1,2,'bot','b','Saved Messages','Bob','Bot',0),
                    (1,3,'private','c','Saved Messages',NULL,NULL,0),
                    (1,-4,'group','d','Group','Ann',NULL,0),
                    (1,-1000000000005,'supergroup','e','Supergroup','Ann',NULL,0),
                    (1,-1000000000006,'channel','f','Channel','Ann',NULL,0)",
        )
        .execute(pool)
        .await
        .unwrap();
        let mut names = chat_match_names(&db, 1).await.unwrap();
        names.sort_by_key(|(id, _)| id.unsigned_abs());
        let names: Vec<_> = names.iter().map(|(_, name)| name.as_deref()).collect();
        assert_eq!(
            names,
            [
                Some("Ann"),
                Some("Bob Bot"),
                None,
                Some("Group"),
                Some("Supergroup"),
                Some("Channel")
            ]
        );
    }
}
