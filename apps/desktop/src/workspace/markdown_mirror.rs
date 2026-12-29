use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use desktop_runtime::{CancellationToken, Result, RuntimeHandle, ServiceError, SessionId};
use serde_json::{Value, json};

use crate::{
    meeting::{context, store::TranscriptStore},
    product::settings,
};

const MIRROR_INDEX_SETTING_ID: &str = "memento_markdown_mirror_index";

fn failure(error: impl std::fmt::Display) -> ServiceError {
    ServiceError::Failed(error.to_string().into())
}

pub fn default_mirror_directory() -> Option<PathBuf> {
    std::env::home_dir().map(|home| home.join("Documents").join("Memento"))
}

pub async fn resolve_mirror_directory(runtime: &RuntimeHandle) -> Option<PathBuf> {
    if let Ok(reply) = settings::read(runtime)
        && let Ok(rows) = reply.receive().await
        && let Ok(snapshot) = settings::decode(&rows)
        && let Some(configured) = snapshot
            .get("automation_markdown_export_directory")
            .and_then(|s| s.value.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        return Some(PathBuf::from(configured));
    }
    default_mirror_directory()
}

pub fn trigger_live_mirror(runtime: &RuntimeHandle, session: SessionId, is_test: bool) {
    if is_test || session.0.as_ref() == "anarlog-onboarding-demo-v1" {
        return;
    }
    let runtime = runtime.clone();
    std::thread::spawn(move || {
        let _ = futures::executor::block_on(async move {
            let Some(root) = resolve_mirror_directory(&runtime).await else {
                return;
            };
            let _ = mirror_session_to_root(&runtime, &session, &root).await;
        });
    });
}

fn sanitize_component(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '-',
            ch if ch.is_control() => ' ',
            ch => ch,
        })
        .collect();
    let collapsed = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(['.', ' '])
        .to_owned();
    if collapsed.is_empty() {
        fallback.to_owned()
    } else {
        collapsed.chars().take(120).collect()
    }
}

fn sanitize_folder_subpath(folder_path: &str) -> PathBuf {
    let mut sub = PathBuf::new();
    for part in folder_path.split('/') {
        let trimmed = part.trim();
        if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
            continue;
        }
        sub.push(sanitize_component(trimmed, "Folder"));
    }
    sub
}

fn format_mm_ss(ms: i64) -> String {
    let total_secs = (ms.max(0) / 1000) as u64;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}

fn escape_yaml_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " ")
}

fn file_belongs_to_session(path: &Path, session_id: &str) -> bool {
    let Ok(existing) = std::fs::read_to_string(path) else {
        return false;
    };
    let marker = format!("memento_id: \"{}\"", escape_yaml_string(session_id));
    existing.contains(&marker)
}

pub fn render_mirrored_markdown(
    session_id: &str,
    title: &str,
    date: &str,
    folder_path: &str,
    unified_md: &str,
    raw_notes_md: &str,
    transcript_lines: &[String],
) -> String {
    let clean_title = if title.trim().is_empty() {
        "Untitled Note"
    } else {
        title.trim()
    };
    let unified = unified_md.trim();
    let raw = raw_notes_md.trim();

    let mut out = String::new();
    out.push_str("---\n");
    out.push_str(&format!("title: \"{}\"\n", escape_yaml_string(clean_title)));
    if !date.trim().is_empty() {
        out.push_str(&format!("date: \"{}\"\n", escape_yaml_string(date.trim())));
    }
    out.push_str(&format!(
        "folder: \"{}\"\n",
        escape_yaml_string(folder_path.trim())
    ));
    out.push_str(&format!(
        "memento_id: \"{}\"\n",
        escape_yaml_string(session_id)
    ));
    out.push_str("---\n\n");
    out.push_str(&format!("# {clean_title}\n\n"));

    let primary_body = if !unified.is_empty() { unified } else { raw };
    if !primary_body.is_empty() {
        out.push_str(primary_body);
        out.push_str("\n\n");
    }

    let show_raw_in_sources = !unified.is_empty() && !raw.is_empty();
    let show_transcript = !transcript_lines.is_empty();
    if show_raw_in_sources || show_transcript {
        out.push_str("<details>\n");
        out.push_str("<summary>Sources (Original Raw Notes &amp; Transcript)</summary>\n\n");
        if show_raw_in_sources {
            out.push_str("### Original Raw Notes\n\n");
            out.push_str(raw);
            out.push_str("\n\n");
        }
        if show_transcript {
            out.push_str("### Transcript\n\n");
            for line in transcript_lines {
                out.push_str(line);
                out.push('\n');
            }
            out.push('\n');
        }
        out.push_str("</details>\n");
    }

    out
}

fn parse_index(raw: Option<&str>) -> HashMap<String, String> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return HashMap::new();
    };
    if let Ok(parsed) = serde_json::from_str::<HashMap<String, String>>(raw) {
        return parsed;
    }
    if let Ok(Value::String(inner)) = serde_json::from_str::<Value>(raw) {
        return serde_json::from_str::<HashMap<String, String>>(&inner).unwrap_or_default();
    }
    HashMap::new()
}

fn prune_empty_ancestors(mut dir: Option<&Path>, stop_at: &Path) {
    while let Some(current) = dir {
        if current == stop_at || !current.starts_with(stop_at) {
            break;
        }
        let is_empty = std::fs::read_dir(current)
            .ok()
            .is_some_and(|mut entries| entries.next().is_none());
        if !is_empty || std::fs::remove_dir(current).is_err() {
            break;
        }
        dir = current.parent();
    }
}

pub async fn mirror_session_to_root(
    runtime: &RuntimeHandle,
    session: &SessionId,
    mirror_root: &Path,
) -> Result<Option<PathBuf>> {
    if session.0.as_ref() == "anarlog-onboarding-demo-v1" {
        return Ok(None);
    }
    let sid = session.clone();
    let row_opt = runtime
        .read(CancellationToken::new(), move |services| async move {
            let rows = services
                .executor
                .execute(
                    "SELECT s.id, s.title, COALESCE(s.folder_path, '') AS folder_path,
                            COALESCE(NULLIF(s.started_at, ''), s.created_at) AS timestamp_iso,
                            s.locked, s.deleted_at,
                            CASE WHEN json_valid(s.event_json) THEN json_extract(s.event_json, '$.tracking_id') END AS tracking_id,
                            (SELECT json_object('body', m.body, 'body_format', COALESCE(m.body_format, 'prosemirror_json'))
                             FROM session_documents m
                             WHERE m.session_id = s.id AND m.kind = 'note' AND m.deleted_at IS NULL
                             ORDER BY m.id = m.session_id DESC, m.created_at, m.id LIMIT 1) AS memo,
                            (SELECT json_object('body', d.body, 'body_format', COALESCE(d.body_format, 'prosemirror_json'))
                             FROM session_documents d
                             WHERE d.session_id = s.id AND d.kind IN ('summary', 'template_output')
                               AND d.deleted_at IS NULL AND TRIM(d.body) <> ''
                             ORDER BY d.sort_order, d.updated_at DESC, d.id LIMIT 1) AS unified,
                            (SELECT value_json FROM app_settings WHERE id = ? LIMIT 1) AS mirror_index
                     FROM sessions s
                     WHERE s.id = ?
                     LIMIT 1"
                        .into(),
                    vec![json!(MIRROR_INDEX_SETTING_ID), json!(sid)],
                )
                .await
                .map_err(failure)?;
            Ok(rows.into_iter().next())
        })?
        .receive()
        .await?;

    let Some(row) = row_opt else {
        return Ok(None);
    };
    if row["deleted_at"].as_str().is_some_and(|d| !d.is_empty())
        || row["locked"].as_i64().unwrap_or(0) != 0
        || row["tracking_id"].as_str() == Some("anarlog-onboarding-demo-v1")
    {
        return Ok(None);
    }

    let title = row["title"].as_str().unwrap_or_default().to_owned();
    let folder_path = row["folder_path"].as_str().unwrap_or_default().to_owned();
    let date: String = row["timestamp_iso"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(10)
        .collect();

    let decode_doc = |col: &Value| -> String {
        let parsed: Option<Value> = match col {
            Value::Object(_) => Some(col.clone()),
            Value::String(s) => serde_json::from_str(s).ok(),
            _ => None,
        };
        let Some(obj) = parsed else {
            return String::new();
        };
        let body = obj["body"].as_str().unwrap_or_default();
        let fmt = obj["body_format"].as_str().unwrap_or("prosemirror_json");
        context::markdown(body, fmt).unwrap_or_default()
    };

    let raw_notes_md = decode_doc(&row["memo"]);
    let unified_md = decode_doc(&row["unified"]);

    let transcript_loaded = TranscriptStore(runtime.clone())
        .load(session.clone(), CancellationToken::new())
        .ok();
    let transcript_lines: Vec<String> = match transcript_loaded {
        Some(reply) => match reply.receive().await {
            Ok(tx) => tx
                .segments
                .into_iter()
                .filter(|seg| !seg.text.trim().is_empty())
                .map(|seg| {
                    let ts = format_mm_ss(seg.start_ms);
                    let speaker = if seg.speaker_label.trim().is_empty() {
                        "Speaker"
                    } else {
                        seg.speaker_label.trim()
                    };
                    format!("- **[{ts}] {speaker}:** {}", seg.text.trim())
                })
                .collect(),
            Err(_) => Vec::new(),
        },
        None => Vec::new(),
    };

    // Skip mirroring completely blank brand-new notes until they have a title, content, or transcript.
    if title.trim().is_empty()
        && unified_md.trim().is_empty()
        && raw_notes_md.trim().is_empty()
        && transcript_lines.is_empty()
    {
        return Ok(None);
    }

    let markdown = render_mirrored_markdown(
        session.0.as_ref(),
        &title,
        &date,
        &folder_path,
        &unified_md,
        &raw_notes_md,
        &transcript_lines,
    );

    let folder_subpath = sanitize_folder_subpath(&folder_path);
    let target_dir = mirror_root.join(&folder_subpath);
    std::fs::create_dir_all(&target_dir).map_err(failure)?;

    let stem = sanitize_component(&title, "Untitled Note");
    let mut candidate = target_dir.join(format!("{stem}.md"));
    if candidate.exists() && !file_belongs_to_session(&candidate, session.0.as_ref()) {
        let short_id: String = session.0.chars().take(8).collect();
        candidate = target_dir.join(format!("{stem} ({short_id}).md"));
    }

    let temp_path = target_dir.join(format!(
        ".memento-tmp-{}.md",
        sanitize_component(session.0.as_ref(), "note")
    ));
    std::fs::write(&temp_path, markdown.as_bytes()).map_err(failure)?;
    std::fs::rename(&temp_path, &candidate).map_err(|err| {
        let _ = std::fs::remove_file(&temp_path);
        failure(err)
    })?;

    let new_rel = candidate
        .strip_prefix(mirror_root)
        .unwrap_or(&candidate)
        .to_string_lossy()
        .into_owned();
    let mut index = parse_index(row["mirror_index"].as_str());
    if let Some(prev_rel) = index.insert(session.0.to_string(), new_rel.clone())
        && prev_rel != new_rel
    {
        let prev_path = mirror_root.join(&prev_rel);
        if prev_path != candidate && file_belongs_to_session(&prev_path, session.0.as_ref()) {
            let _ = std::fs::remove_file(&prev_path);
            prune_empty_ancestors(prev_path.parent(), mirror_root);
        }
    }
    let serialized = serde_json::to_string(&index).map_err(failure)?;
    let _ = runtime
        .submit(move |services| async move {
            services
                .executor
                .execute(
                    "INSERT INTO app_settings (id, value_json) VALUES (?, ?)
                     ON CONFLICT(id) DO UPDATE SET value_json = excluded.value_json"
                        .into(),
                    vec![json!(MIRROR_INDEX_SETTING_ID), json!(serialized)],
                )
                .await
                .map(|_| ())
                .map_err(failure)
        })?
        .receive()
        .await;

    Ok(Some(candidate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrors_nested_folder_hierarchy_with_sources_block_and_cleans_up_on_rename_or_move() {
        let profile_dir = tempfile::tempdir().unwrap();
        let mirror_dir = tempfile::tempdir().unwrap();
        let (runtime, ready) = RuntimeHandle::start(desktop_runtime::Profile {
            database: profile_dir.path().join("library.sqlite"),
        })
        .unwrap();
        futures::executor::block_on(ready.receive()).unwrap();

        futures::executor::block_on(async {
            let sid = SessionId("sess-acme-1".into());
            runtime
                .submit(|services| async move {
                    services
                        .executor
                        .execute(
                            "INSERT INTO sessions (id, title, folder_path, created_at)
                             VALUES ('sess-acme-1', 'Acme Q1 Kickoff', 'Deals/Acme', '2026-12-29T10:00:00Z')"
                                .into(),
                            vec![],
                        )
                        .await
                        .map_err(failure)?;
                    services
                        .executor
                        .execute(
                            "INSERT INTO session_documents (id, session_id, kind, title, body_format, body, sort_order)
                             VALUES
                               ('sess-acme-1', 'sess-acme-1', 'note', '', 'markdown', '- Ask about budget', 0),
                               ('sum-1', 'sess-acme-1', 'summary', 'Summary', 'markdown', '## Budget\n- Confirmed €2.4M [00:12 · Marie](#t=00:12)\n- [ ] Send term sheet', 0)"
                                .into(),
                            vec![],
                        )
                        .await
                        .map_err(failure)?;
                    services
                        .executor
                        .execute(
                            r#"INSERT INTO transcripts (id, session_id, started_at_ms, ended_at_ms, words_json)
                               VALUES ('t1', 'sess-acme-1', 0, 15000, '[{"id":"w1","text":"Confirmed €2.4M","start_ms":12000,"end_ms":14000,"channel":1}]')"#
                                .into(),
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

            let first_path = mirror_session_to_root(&runtime, &sid, mirror_dir.path())
                .await
                .unwrap()
                .expect("mirrored path");
            assert_eq!(
                first_path,
                mirror_dir.path().join("Deals/Acme/Acme Q1 Kickoff.md")
            );
            let content = std::fs::read_to_string(&first_path).unwrap();
            assert!(content.contains("title: \"Acme Q1 Kickoff\""));
            assert!(content.contains("folder: \"Deals/Acme\""));
            assert!(content.contains("Confirmed €2.4M [00:12 · Marie](#t=00:12)"));
            assert!(content.contains("<details>"));
            assert!(content.contains("### Original Raw Notes\n\n- Ask about budget"));
            assert!(content.contains("### Transcript\n\n- **[00:12]"));

            // Rename and move folder -> old file is cleaned up, new file written cleanly.
            runtime
                .submit(|services| async move {
                    services
                        .executor
                        .execute(
                            "UPDATE sessions SET title = 'Acme Term Sheet', folder_path = 'Archive/2026' WHERE id = 'sess-acme-1'"
                                .into(),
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

            let moved_path = mirror_session_to_root(&runtime, &sid, mirror_dir.path())
                .await
                .unwrap()
                .expect("moved path");
            assert_eq!(
                moved_path,
                mirror_dir.path().join("Archive/2026/Acme Term Sheet.md")
            );
            assert!(moved_path.exists());
            assert!(
                !first_path.exists(),
                "old mirrored file must be cleaned up on rename/move"
            );

            runtime.shutdown().await.unwrap();
        });
    }
}
