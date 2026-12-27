use chrono::NaiveDateTime;
use serde_json::{Value, json};
use ta_transcription::turns;

#[derive(sqlx::FromRow)]
pub(crate) struct Record {
    pub id: i64,
    account_id: i64,
    media_id: String,
    content_hash: Option<String>,
    idempotency_key: Option<String>,
    source: Option<String>,
    engine_name: Option<String>,
    engine_version: Option<String>,
    preset: Option<String>,
    models: Option<String>,
    language: Option<String>,
    language_confidence: Option<f64>,
    text: Option<String>,
    words: Option<String>,
    segments: Option<String>,
    confidence: Option<f64>,
    duration_s: Option<f64>,
    job_id: Option<String>,
    pub status: String,
    error: Option<String>,
    requested_at: NaiveDateTime,
    completed_at: Option<NaiveDateTime>,
    created_at: NaiveDateTime,
    job_stored_at: Option<NaiveDateTime>,
    copied_from_id: Option<i64>,
    diarize: Option<bool>,
    options_tag: Option<String>,
}

fn iso(date: NaiveDateTime) -> String {
    let format = if date.and_utc().timestamp_subsec_micros() == 0 {
        "%Y-%m-%dT%H:%M:%S"
    } else {
        "%Y-%m-%dT%H:%M:%S%.6f"
    };
    date.format(format).to_string()
}

fn list(raw: Option<String>) -> Vec<Value> {
    raw.and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

impl Record {
    pub fn payload(self, compact: bool) -> Value {
        let segments = list(self.segments);
        let mut row = json!({
            "id": self.id, "status": self.status, "error": self.error, "text": self.text,
            "language": self.language, "source": self.source, "engine_name": self.engine_name,
            "engine_version": self.engine_version, "preset": self.preset, "models": list(self.models),
            "confidence": self.confidence, "duration_s": self.duration_s,
            "requested_at": iso(self.requested_at), "completed_at": self.completed_at.map(iso),
        });
        if compact {
            row["turns"] = json!(turns(&segments));
        } else {
            row["account_id"] = json!(self.account_id);
            row["media_id"] = json!(self.media_id);
            row["content_hash"] = json!(self.content_hash);
            row["idempotency_key"] = json!(self.idempotency_key);
            row["language_confidence"] = json!(self.language_confidence);
            row["words"] = Value::Array(list(self.words));
            row["segments"] = Value::Array(segments);
            row["job_id"] = json!(self.job_id);
            row["created_at"] = json!(iso(self.created_at));
            row["job_stored_at"] = json!(self.job_stored_at.map(iso));
            row["copied_from_id"] = json!(self.copied_from_id);
            row["diarize"] = json!(self.diarize);
            row["options_tag"] = json!(self.options_tag);
        }
        row
    }
}
