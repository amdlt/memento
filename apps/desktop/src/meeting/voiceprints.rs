use std::collections::HashMap;

use desktop_runtime::{CancellationToken, Result, RuntimeHandle, SessionId};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::model::failure;
use crate::product::settings;

pub const VOICEPRINTS_SETTING_ID: &str = "memento_voiceprints_v1";
const SESSION_VOICEPRINTS_PREFIX: &str = "memento_session_voiceprints:";
const MAX_BLEND_SAMPLES: u32 = 10;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct StoredVoiceprint {
    pub human_id: String,
    pub name: String,
    pub embedding: Vec<f32>,
    pub sample_count: u32,
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SessionSpeakerEmbedding {
    pub channel: i32,
    pub speaker_index: i32,
    pub centroid: Vec<f32>,
    pub suggested_human_id: Option<String>,
    pub suggested_name: Option<String>,
    pub score: Option<f32>,
    #[serde(default)]
    pub dismissed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VoiceprintSuggestion {
    pub human_id: String,
    pub name: String,
    pub score: f32,
}

pub fn session_voiceprints_key(session: &SessionId) -> String {
    format!("{SESSION_VOICEPRINTS_PREFIX}{}", session.0)
}

fn parse_setting_json<T: for<'de> Deserialize<'de>>(raw: Option<&str>) -> Option<T> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(parsed) = serde_json::from_str::<T>(raw) {
        return Some(parsed);
    }
    if let Ok(Value::String(inner)) = serde_json::from_str::<Value>(raw) {
        return serde_json::from_str::<T>(&inner).ok();
    }
    None
}

fn normalize_embedding(values: &[f32]) -> Option<Vec<f32>> {
    if values.is_empty() || values.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let norm_sq: f32 = values.iter().map(|v| v * v).sum();
    if norm_sq <= f32::EPSILON {
        return None;
    }
    let norm = norm_sq.sqrt();
    Some(values.iter().map(|v| v / norm).collect())
}

pub fn blend_voiceprint_embeddings(
    existing: &[f32],
    existing_samples: u32,
    incoming: &[f32],
) -> Option<(Vec<f32>, u32)> {
    let incoming_norm = normalize_embedding(incoming)?;
    if existing.len() != incoming_norm.len() {
        return Some((incoming_norm, 1));
    }
    let Some(existing_norm) = normalize_embedding(existing) else {
        return Some((incoming_norm, 1));
    };
    let weight = existing_samples.clamp(1, MAX_BLEND_SAMPLES) as f32;
    let combined: Vec<f32> = existing_norm
        .iter()
        .zip(&incoming_norm)
        .map(|(old, new)| old * weight + new)
        .collect();
    let normalized = normalize_embedding(&combined)?;
    Some((normalized, existing_samples.saturating_add(1)))
}

async fn remember_speakers_enabled(runtime: &RuntimeHandle) -> bool {
    let Ok(reply) = settings::read(runtime) else {
        return true;
    };
    let Ok(rows) = reply.receive().await else {
        return true;
    };
    let Ok(snapshot) = settings::decode(&rows) else {
        return true;
    };
    snapshot
        .get("remember_speakers")
        .and_then(|s| s.value.as_bool())
        .unwrap_or(true)
}

pub async fn load_known_speakers(runtime: &RuntimeHandle) -> Vec<anlg_listener2_core::KnownSpeaker> {
    if !remember_speakers_enabled(runtime).await {
        return Vec::new();
    }
    let Ok(reply) = runtime.read(CancellationToken::new(), move |services| async move {
        let rows = services
            .executor
            .execute(
                "SELECT value_json FROM app_settings WHERE id = ? LIMIT 1".into(),
                vec![json!(VOICEPRINTS_SETTING_ID)],
            )
            .await
            .map_err(failure)?;
        let stored: Vec<StoredVoiceprint> =
            parse_setting_json(rows.first().and_then(|r| r["value_json"].as_str()))
                .unwrap_or_default();
        if stored.is_empty() {
            return Ok(Vec::new());
        }
        let humans = services
            .executor
            .execute(
                "SELECT id FROM humans WHERE deleted_at IS NULL".into(),
                vec![],
            )
            .await
            .map_err(failure)?;
        let active_ids: std::collections::HashSet<&str> = humans
            .iter()
            .filter_map(|row| row["id"].as_str())
            .collect();
        Ok(stored
            .into_iter()
            .filter(|vp| {
                !vp.human_id.is_empty()
                    && (active_ids.is_empty() || active_ids.contains(vp.human_id.as_str()))
            })
            .filter_map(|vp| {
                let embedding = normalize_embedding(&vp.embedding)?;
                Some(anlg_listener2_core::KnownSpeaker {
                    id: vp.human_id,
                    embedding,
                })
            })
            .collect())
    }) else {
        return Vec::new();
    };
    reply.receive().await.unwrap_or_default()
}

pub async fn persist_session_diarization(
    runtime: &RuntimeHandle,
    session: &SessionId,
    metadata: &Value,
) {
    let Some(speakers) = metadata
        .get("diarization")
        .and_then(|d| d.get("speakers"))
        .and_then(Value::as_array)
    else {
        return;
    };
    if speakers.is_empty() {
        return;
    }
    let parsed_raw: Vec<(i32, i32, Vec<f32>, Option<String>, Option<f32>)> = speakers
        .iter()
        .filter_map(|entry| {
            let channel = i32::try_from(entry.get("channel")?.as_i64()?).ok()?;
            let speaker_index = i32::try_from(entry.get("speaker_index")?.as_i64()?).ok()?;
            let centroid_vals: Vec<f32> = entry
                .get("centroid")?
                .as_array()?
                .iter()
                .filter_map(|v| v.as_f64().map(|f| f as f32))
                .collect();
            let centroid = normalize_embedding(&centroid_vals)?;
            let matched = entry
                .get("matched_human_id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let score = entry
                .get("score")
                .and_then(Value::as_f64)
                .map(|f| f as f32);
            Some((channel, speaker_index, centroid, matched, score))
        })
        .collect();
    if parsed_raw.is_empty() {
        return;
    }
    let key = session_voiceprints_key(session);
    let Ok(reply) = runtime.submit(move |services| async move {
        let vp_rows = services
            .executor
            .execute(
                "SELECT value_json FROM app_settings WHERE id = ? LIMIT 1".into(),
                vec![json!(VOICEPRINTS_SETTING_ID)],
            )
            .await
            .map_err(failure)?;
        let stored_vps: Vec<StoredVoiceprint> =
            parse_setting_json(vp_rows.first().and_then(|r| r["value_json"].as_str()))
                .unwrap_or_default();
        let human_rows = services
            .executor
            .execute(
                "SELECT id, name FROM humans WHERE deleted_at IS NULL".into(),
                vec![],
            )
            .await
            .map_err(failure)?;
        let mut names_by_id: HashMap<String, String> = stored_vps
            .into_iter()
            .filter(|vp| !vp.name.trim().is_empty())
            .map(|vp| (vp.human_id, vp.name))
            .collect();
        for row in human_rows {
            if let (Some(id), Some(name)) = (row["id"].as_str(), row["name"].as_str())
                && !name.trim().is_empty()
            {
                names_by_id.insert(id.to_owned(), name.trim().to_owned());
            }
        }
        let entries: Vec<SessionSpeakerEmbedding> = parsed_raw
            .into_iter()
            .map(
                |(channel, speaker_index, centroid, matched_id, score)| {
                    let suggested_name = matched_id
                        .as_ref()
                        .and_then(|id| names_by_id.get(id).cloned());
                    let suggested_human_id = suggested_name.as_ref().and(matched_id);
                    SessionSpeakerEmbedding {
                        channel,
                        speaker_index,
                        centroid,
                        suggested_human_id,
                        suggested_name,
                        score,
                        dismissed: false,
                    }
                },
            )
            .collect();
        let payload = serde_json::to_string(&entries).map_err(failure)?;
        services
            .executor
            .execute(
                "INSERT INTO app_settings (id, value_json) VALUES (?, ?)
                 ON CONFLICT(id) DO UPDATE SET value_json = excluded.value_json"
                    .into(),
                vec![json!(key), json!(payload)],
            )
            .await
            .map(|_| ())
            .map_err(failure)
    }) else {
        return;
    };
    let _ = reply.receive().await;
}

pub fn load_session_suggestions(
    runtime: &RuntimeHandle,
    session: &SessionId,
) -> Result<desktop_runtime::Reply<HashMap<(i32, i32), VoiceprintSuggestion>>> {
    let key = session_voiceprints_key(session);
    runtime.read(CancellationToken::new(), move |services| async move {
        let rows = services
            .executor
            .execute(
                "SELECT value_json FROM app_settings WHERE id = ? LIMIT 1".into(),
                vec![json!(key)],
            )
            .await
            .map_err(failure)?;
        let entries: Vec<SessionSpeakerEmbedding> =
            parse_setting_json(rows.first().and_then(|r| r["value_json"].as_str()))
                .unwrap_or_default();
        let single_zero_channel = !entries.is_empty() && entries.iter().all(|e| e.channel == 0);
        let mut map = HashMap::new();
        for entry in entries {
            if entry.dismissed {
                continue;
            }
            if let (Some(human_id), Some(name)) = (entry.suggested_human_id, entry.suggested_name)
                && !human_id.is_empty()
                && !name.trim().is_empty()
            {
                let suggestion = VoiceprintSuggestion {
                    human_id,
                    name,
                    score: entry.score.unwrap_or(0.0),
                };
                map.insert((entry.channel, entry.speaker_index), suggestion.clone());
                if single_zero_channel {
                    // Mono imported audio can render as ChannelProfile::MixedCapture (2).
                    map.entry((2, entry.speaker_index)).or_insert(suggestion);
                }
            }
        }
        Ok(map)
    })
}

pub async fn dismiss_session_suggestion(
    runtime: &RuntimeHandle,
    session: &SessionId,
    channel: i32,
    speaker_index: i32,
) {
    let key = session_voiceprints_key(session);
    let Ok(reply) = runtime.submit(move |services| async move {
        let rows = services
            .executor
            .execute(
                "SELECT value_json FROM app_settings WHERE id = ? LIMIT 1".into(),
                vec![json!(key)],
            )
            .await
            .map_err(failure)?;
        let mut entries: Vec<SessionSpeakerEmbedding> =
            parse_setting_json(rows.first().and_then(|r| r["value_json"].as_str()))
                .unwrap_or_default();
        let single_zero = entries.iter().all(|e| e.channel == 0);
        let mut changed = false;
        for entry in &mut entries {
            if entry.speaker_index == speaker_index
                && (entry.channel == channel || (single_zero && channel == 2 && entry.channel == 0))
            {
                entry.dismissed = true;
                changed = true;
            }
        }
        if changed {
            let payload = serde_json::to_string(&entries).map_err(failure)?;
            services
                .executor
                .execute(
                    "INSERT INTO app_settings (id, value_json) VALUES (?, ?)
                     ON CONFLICT(id) DO UPDATE SET value_json = excluded.value_json"
                        .into(),
                    vec![json!(key), json!(payload)],
                )
                .await
                .map_err(failure)?;
        }
        Ok(())
    }) else {
        return;
    };
    let _ = reply.receive().await;
}

pub async fn record_confirmed_voiceprint(
    runtime: &RuntimeHandle,
    session: &SessionId,
    channel: i32,
    speaker_index: i32,
    human_id: String,
    fallback_name: Option<String>,
) -> Option<String> {
    let remember = remember_speakers_enabled(runtime).await;
    let session_key = session_voiceprints_key(session);
    let Ok(reply) = runtime.submit(move |services| async move {
        let human_rows = services
            .executor
            .execute(
                "SELECT name FROM humans WHERE id = ? AND deleted_at IS NULL LIMIT 1".into(),
                vec![json!(human_id)],
            )
            .await
            .map_err(failure)?;
        let resolved_name = human_rows
            .first()
            .and_then(|r| r["name"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                fallback_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            });

        let rows = services
            .executor
            .execute(
                "SELECT value_json FROM app_settings WHERE id = ? LIMIT 1".into(),
                vec![json!(session_key)],
            )
            .await
            .map_err(failure)?;
        let mut session_entries: Vec<SessionSpeakerEmbedding> =
            parse_setting_json(rows.first().and_then(|r| r["value_json"].as_str()))
                .unwrap_or_default();
        let single_zero = !session_entries.is_empty() && session_entries.iter().all(|e| e.channel == 0);
        let mut matched_centroid: Option<Vec<f32>> = None;
        let mut session_updated = false;
        for entry in &mut session_entries {
            if entry.speaker_index == speaker_index
                && (entry.channel == channel || (single_zero && channel == 2 && entry.channel == 0))
            {
                matched_centroid = Some(entry.centroid.clone());
                entry.dismissed = true;
                session_updated = true;
            }
        }
        if session_updated {
            let payload = serde_json::to_string(&session_entries).map_err(failure)?;
            services
                .executor
                .execute(
                    "INSERT INTO app_settings (id, value_json) VALUES (?, ?)
                     ON CONFLICT(id) DO UPDATE SET value_json = excluded.value_json"
                        .into(),
                    vec![json!(session_key), json!(payload)],
                )
                .await
                .map_err(failure)?;
        }

        if remember
            && let (Some(centroid), Some(name)) = (matched_centroid, resolved_name.clone())
        {
            let vp_rows = services
                .executor
                .execute(
                    "SELECT value_json FROM app_settings WHERE id = ? LIMIT 1".into(),
                    vec![json!(VOICEPRINTS_SETTING_ID)],
                )
                .await
                .map_err(failure)?;
            let mut vps: Vec<StoredVoiceprint> =
                parse_setting_json(vp_rows.first().and_then(|r| r["value_json"].as_str()))
                    .unwrap_or_default();
            let now = chrono::Utc::now().to_rfc3339();
            if let Some(existing) = vps.iter_mut().find(|vp| vp.human_id == human_id) {
                if let Some((blended, count)) = blend_voiceprint_embeddings(
                    &existing.embedding,
                    existing.sample_count,
                    &centroid,
                ) {
                    existing.embedding = blended;
                    existing.sample_count = count;
                    existing.name = name;
                    existing.updated_at = now;
                }
            } else if let Some(normalized) = normalize_embedding(&centroid) {
                vps.push(StoredVoiceprint {
                    human_id: human_id.clone(),
                    name,
                    embedding: normalized,
                    sample_count: 1,
                    updated_at: now,
                });
            }
            let payload = serde_json::to_string(&vps).map_err(failure)?;
            services
                .executor
                .execute(
                    "INSERT INTO app_settings (id, value_json) VALUES (?, ?)
                     ON CONFLICT(id) DO UPDATE SET value_json = excluded.value_json"
                        .into(),
                    vec![json!(VOICEPRINTS_SETTING_ID), json!(payload)],
                )
                .await
                .map_err(failure)?;
        }

        Ok(resolved_name)
    }) else {
        return None;
    };
    reply.receive().await.ok().flatten()
}

fn is_word_boundary_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

pub fn replace_speaker_in_plain_text(text: &str, old_label: &str, new_label: &str) -> Option<String> {
    let old = old_label.trim();
    let new = new_label.trim();
    if old.is_empty() || new.is_empty() || old == new || !text.contains(old) {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    let mut changed = false;
    while let Some(rel) = text[cursor..].find(old) {
        let start = cursor + rel;
        let end = start + old.len();
        let prev_ok = text[..start]
            .chars()
            .next_back()
            .is_none_or(|ch| !is_word_boundary_char(ch));
        let next_ok = text[end..]
            .chars()
            .next()
            .is_none_or(|ch| !is_word_boundary_char(ch));
        if prev_ok && next_ok {
            out.push_str(&text[cursor..start]);
            out.push_str(new);
            cursor = end;
            changed = true;
        } else {
            out.push_str(&text[cursor..end]);
            cursor = end;
        }
    }
    if !changed {
        return None;
    }
    out.push_str(&text[cursor..]);
    Some(out)
}

fn replace_speaker_in_prosemirror_node(node: &mut Value, old_label: &str, new_label: &str) -> bool {
    let mut changed = false;
    if let Some(obj) = node.as_object_mut() {
        if obj.get("type").and_then(Value::as_str) == Some("text")
            && let Some(Value::String(text)) = obj.get_mut("text")
            && let Some(replaced) = replace_speaker_in_plain_text(text, old_label, new_label)
        {
            *text = replaced;
            changed = true;
        }
        if let Some(Value::Array(children)) = obj.get_mut("content") {
            for child in children {
                if replace_speaker_in_prosemirror_node(child, old_label, new_label) {
                    changed = true;
                }
            }
        }
    }
    changed
}

pub fn replace_speaker_label_in_body(
    body: &str,
    body_format: &str,
    old_label: &str,
    new_label: &str,
) -> Option<String> {
    let old = old_label.trim();
    let new = new_label.trim();
    if old.is_empty() || new.is_empty() || old == new || body.is_empty() {
        return None;
    }
    if body_format == "prosemirror_json" {
        let mut parsed: Value = serde_json::from_str(body).ok()?;
        if replace_speaker_in_prosemirror_node(&mut parsed, old, new) {
            return serde_json::to_string(&parsed).ok();
        }
        None
    } else {
        replace_speaker_in_plain_text(body, old, new)
    }
}

pub async fn propagate_speaker_rename(
    runtime: &RuntimeHandle,
    session: &SessionId,
    old_label: String,
    new_label: String,
) -> bool {
    let old_trimmed = old_label.trim().to_owned();
    let new_trimmed = new_label.trim().to_owned();
    if old_trimmed.is_empty() || new_trimmed.is_empty() || old_trimmed == new_trimmed {
        return false;
    }
    let session_id = session.clone();
    let Ok(reply) = runtime.submit(move |services| async move {
        let docs = services
            .executor
            .execute(
                "SELECT id, body, COALESCE(body_format, 'prosemirror_json') AS body_format
                 FROM session_documents
                 WHERE session_id = ? AND deleted_at IS NULL AND kind IN ('summary', 'template_output')"
                    .into(),
                vec![json!(session_id)],
            )
            .await
            .map_err(failure)?;
        let mut any_updated = false;
        let now = chrono::Utc::now().to_rfc3339();
        for doc in docs {
            let Some(doc_id) = doc["id"].as_str() else {
                continue;
            };
            let body = doc["body"].as_str().unwrap_or_default();
            let body_format = doc["body_format"].as_str().unwrap_or("prosemirror_json");
            if let Some(updated_body) =
                replace_speaker_label_in_body(body, body_format, &old_trimmed, &new_trimmed)
            {
                services
                    .executor
                    .execute(
                        "UPDATE session_documents
                         SET body = ?, content_revision = content_revision + 1, updated_at = ?
                         WHERE id = ? AND deleted_at IS NULL"
                            .into(),
                        vec![json!(updated_body), json!(now), json!(doc_id)],
                    )
                    .await
                    .map_err(failure)?;
                any_updated = true;
            }
        }
        Ok(any_updated)
    }) else {
        return false;
    };
    reply.receive().await.unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_speaker_in_markdown_and_prosemirror_source_chips_without_clobbering_longer_numbers() {
        let md = "- Agreed on €2.4M budget [14:18 · Speaker 1](#t=14:18)\n- Speaker 10 disagreed with Speaker 1.";
        let updated = replace_speaker_label_in_body(md, "markdown", "Speaker 1", "Marie")
            .expect("should update Speaker 1");
        assert_eq!(
            updated,
            "- Agreed on €2.4M budget [14:18 · Marie](#t=14:18)\n- Speaker 10 disagreed with Marie."
        );

        let pm = json!({
            "type": "doc",
            "content": [{
                "type": "paragraph",
                "content": [
                    {"type": "text", "text": "Action assigned to Speaker 1 "},
                    {
                        "type": "text",
                        "marks": [{"type": "link", "attrs": {"href": "#t=03:42"}}],
                        "text": "[03:42 · Speaker 1]"
                    },
                    {"type": "text", "text": " while Speaker 12 listened."}
                ]
            }]
        })
        .to_string();
        let updated_pm =
            replace_speaker_label_in_body(&pm, "prosemirror_json", "Speaker 1", "Marie")
                .expect("should update ProseMirror text nodes");
        let parsed: Value = serde_json::from_str(&updated_pm).unwrap();
        let texts: Vec<&str> = parsed["content"][0]["content"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["text"].as_str().unwrap())
            .collect();
        assert_eq!(
            texts,
            vec![
                "Action assigned to Marie ",
                "[03:42 · Marie]",
                " while Speaker 12 listened."
            ]
        );
    }

    #[test]
    fn blends_and_l2_normalizes_voiceprint_centroids_and_persists_suggestions_in_sqlite() {
        let (blended, count) =
            blend_voiceprint_embeddings(&[1.0, 0.0, 0.0], 1, &[1.0, 1.0, 0.0]).unwrap();
        assert_eq!(count, 2);
        let norm: f32 = blended.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-5);
        assert!(blended[0] > blended[1] && blended[1] > 0.0);

        let dir = tempfile::tempdir().unwrap();
        let (runtime, ready) = RuntimeHandle::start(desktop_runtime::Profile {
            database: dir.path().join("library.sqlite"),
        })
        .unwrap();
        futures::executor::block_on(ready.receive()).unwrap();

        futures::executor::block_on(async {
            runtime
                .submit(|services| async move {
                    services
                        .executor
                        .execute(
                            "INSERT INTO sessions (id, title) VALUES ('s1', 'Call 1'), ('s2', 'Call 2')"
                                .into(),
                            vec![],
                        )
                        .await
                        .map_err(failure)?;
                    services
                        .executor
                        .execute(
                            "INSERT INTO humans (id, name) VALUES ('h-marie', 'Marie')".into(),
                            vec![],
                        )
                        .await
                        .map_err(failure)?;
                    Ok(())
                })
                .unwrap()
                .receive()
                .await
                .unwrap();

            let s1 = SessionId("s1".into());
            let meta1 = json!({
                "diarization": {
                    "provider": "pyannote-local",
                    "speakers": [{
                        "channel": 1,
                        "speaker_index": 0,
                        "centroid": [0.6, 0.8, 0.0],
                        "matched_human_id": null,
                        "score": null
                    }]
                }
            });
            persist_session_diarization(&runtime, &s1, &meta1).await;
            let confirmed = record_confirmed_voiceprint(
                &runtime,
                &s1,
                1,
                0,
                "h-marie".into(),
                Some("Marie".into()),
            )
            .await;
            assert_eq!(confirmed.as_deref(), Some("Marie"));

            let known = load_known_speakers(&runtime).await;
            assert_eq!(known.len(), 1);
            assert_eq!(known[0].id, "h-marie");

            let s2 = SessionId("s2".into());
            let meta2 = json!({
                "diarization": {
                    "provider": "pyannote-local",
                    "speakers": [{
                        "channel": 1,
                        "speaker_index": 0,
                        "centroid": [0.61, 0.79, 0.0],
                        "matched_human_id": "h-marie",
                        "score": 0.82
                    }]
                }
            });
            persist_session_diarization(&runtime, &s2, &meta2).await;
            let suggestions = load_session_suggestions(&runtime, &s2)
                .unwrap()
                .receive()
                .await
                .unwrap();
            let marie = suggestions.get(&(1, 0)).expect("Marie suggestion");
            assert_eq!(marie.human_id, "h-marie");
            assert_eq!(marie.name, "Marie");

            dismiss_session_suggestion(&runtime, &s2, 1, 0).await;
            let after_dismiss = load_session_suggestions(&runtime, &s2)
                .unwrap()
                .receive()
                .await
                .unwrap();
            assert!(after_dismiss.is_empty());

            runtime.shutdown().await.unwrap();
        });
    }
}
