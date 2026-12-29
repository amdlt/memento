use std::collections::HashSet;
use std::sync::Arc;

use desktop_runtime::{CancellationToken, RuntimeHandle, SessionId};
use gpui::{
    AnyView, Context, EventEmitter, FontWeight, MouseButton, Render, ScrollHandle, SharedString,
    Window, div, prelude::*, px, svg,
};
use serde_json::Value;

use super::mutations::failure;
use crate::ui::a11y::Accessible;
use crate::ui::theme::{radius, system_font, theme};

#[derive(Clone, Debug)]
pub enum ActionItemsEvent {
    OpenNote(SessionId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteActionGroup {
    pub session_id: SessionId,
    pub title: String,
    pub folder_path: String,
    pub items: Vec<String>,
}

pub struct ActionItemsView {
    runtime: RuntimeHandle,
    groups: Vec<NoteActionGroup>,
    loading: bool,
    scroll: ScrollHandle,
    title_bar: Option<AnyView>,
    cancel: CancellationToken,
}

impl EventEmitter<ActionItemsEvent> for ActionItemsView {}

impl ActionItemsView {
    pub fn new(runtime: RuntimeHandle, _cx: &mut Context<Self>) -> Self {
        Self {
            runtime,
            groups: Vec::new(),
            loading: false,
            scroll: ScrollHandle::new(),
            title_bar: None,
            cancel: CancellationToken::new(),
        }
    }

    pub fn set_title_bar(&mut self, title_bar: AnyView) {
        self.title_bar = Some(title_bar);
    }

    pub fn activate(&mut self, cx: &mut Context<Self>) {
        self.cancel.cancel();
        self.cancel = CancellationToken::new();
        self.loading = true;
        cx.notify();

        let cancel = self.cancel.clone();
        let reply = self.runtime.read(cancel.clone(), |services| async move {
            let rows = services
                .executor
                .execute(
                    "SELECT s.id AS session_id,
                            s.title AS title,
                            COALESCE(s.folder_path, '') AS folder_path,
                            d.kind AS kind,
                            d.body AS body,
                            d.body_format AS body_format
                     FROM sessions s
                     JOIN session_documents d ON d.session_id = s.id AND d.deleted_at IS NULL
                     WHERE s.deleted_at IS NULL
                       AND s.locked = 0
                       AND d.kind IN ('summary', 'template_output', 'note')
                     ORDER BY julianday(s.updated_at) DESC,
                              CASE WHEN d.kind IN ('summary', 'template_output') THEN 0 ELSE 1 END,
                              d.sort_order,
                              d.created_at"
                        .into(),
                    vec![],
                )
                .await
                .map_err(failure)?;

            let mut groups: Vec<NoteActionGroup> = Vec::new();
            let mut idx_by_session: std::collections::HashMap<String, usize> =
                std::collections::HashMap::new();
            let mut seen_by_session: std::collections::HashMap<String, HashSet<String>> =
                std::collections::HashMap::new();

            for row in rows {
                let sid = row["session_id"].as_str().unwrap_or_default().trim();
                if sid.is_empty() {
                    continue;
                }
                let body = row["body"].as_str().unwrap_or_default();
                let fmt = row["body_format"].as_str().unwrap_or_default();
                let tasks = extract_open_tasks_from_document(body, fmt);
                if tasks.is_empty() {
                    continue;
                }
                let seen = seen_by_session.entry(sid.to_owned()).or_default();
                let mut fresh = Vec::new();
                for task in tasks {
                    let norm = task.to_lowercase();
                    if seen.insert(norm) {
                        fresh.push(task);
                    }
                }
                if fresh.is_empty() {
                    continue;
                }
                if let Some(&group_idx) = idx_by_session.get(sid) {
                    groups[group_idx].items.extend(fresh);
                } else {
                    let title = row["title"].as_str().unwrap_or_default().trim().to_owned();
                    let folder_path = row["folder_path"]
                        .as_str()
                        .unwrap_or_default()
                        .trim()
                        .to_owned();
                    idx_by_session.insert(sid.to_owned(), groups.len());
                    groups.push(NoteActionGroup {
                        session_id: SessionId(Arc::from(sid)),
                        title,
                        folder_path,
                        items: fresh,
                    });
                }
            }
            Ok(groups)
        });

        cx.spawn(async move |this, cx| {
            let result = match reply {
                Ok(reply) => reply.receive().await,
                Err(err) => Err(err),
            };
            let _ = this.update(cx, |this, cx| {
                if cancel.is_cancelled() {
                    return;
                }
                this.loading = false;
                if let Ok(groups) = result {
                    this.groups = groups;
                }
                cx.notify();
            });
        })
        .detach();
    }
}

pub fn extract_open_tasks_from_document(body: &str, body_format: &str) -> Vec<String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if body_format == "prosemirror_json" || trimmed.starts_with('{') {
        if let Ok(doc) = serde_json::from_str::<Value>(trimmed) {
            let mut items = Vec::new();
            collect_prosemirror_tasks(&doc, &mut items);
            if !items.is_empty() {
                return items;
            }
            // Also check paragraphs/bullet items that start with "- [ ]" or "☐"
            collect_markdown_style_blocks(&doc, &mut items);
            return items;
        }
    }
    let mut items = Vec::new();
    for line in trimmed.lines() {
        let clean = line.trim();
        for prefix in ["- [ ] ", "* [ ] ", "+ [ ] ", "☐ "] {
            if let Some(rest) = clean.strip_prefix(prefix) {
                let task = rest.trim();
                if !task.is_empty() {
                    items.push(task.to_owned());
                }
                break;
            }
        }
    }
    items
}

fn collect_inline_text(node: &Value, out: &mut String) {
    if let Some(text) = node.get("text").and_then(Value::as_str) {
        out.push_str(text);
    }
    if let Some(children) = node.get("content").and_then(Value::as_array) {
        for child in children {
            collect_inline_text(child, out);
        }
    }
}

fn collect_prosemirror_tasks(node: &Value, items: &mut Vec<String>) {
    if node.get("type").and_then(Value::as_str) == Some("taskItem") {
        let attrs = node.get("attrs");
        let done = attrs.is_some_and(|a| {
            a.get("checked").and_then(Value::as_bool) == Some(true)
                || matches!(
                    a.get("status").and_then(Value::as_str),
                    Some("done" | "completed")
                )
        });
        if !done {
            let mut text = String::new();
            if let Some(children) = node.get("content").and_then(Value::as_array) {
                for child in children {
                    if child.get("type").and_then(Value::as_str) == Some("taskList") {
                        continue;
                    }
                    if !text.is_empty() && !text.ends_with(' ') {
                        text.push(' ');
                    }
                    collect_inline_text(child, &mut text);
                }
            }
            let cleaned = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if !cleaned.is_empty() {
                items.push(cleaned);
            }
        }
    }
    if let Some(children) = node.get("content").and_then(Value::as_array) {
        for child in children {
            collect_prosemirror_tasks(child, items);
        }
    }
}

fn collect_markdown_style_blocks(node: &Value, items: &mut Vec<String>) {
    let kind = node.get("type").and_then(Value::as_str).unwrap_or_default();
    if matches!(kind, "paragraph" | "listItem") {
        let mut text = String::new();
        collect_inline_text(node, &mut text);
        let cleaned = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for prefix in ["[ ] ", "- [ ] ", "☐ "] {
            if let Some(rest) = cleaned.strip_prefix(prefix) {
                let task = rest.trim();
                if !task.is_empty() {
                    items.push(task.to_owned());
                }
                return;
            }
        }
    }
    if let Some(children) = node.get("content").and_then(Value::as_array) {
        for child in children {
            collect_markdown_style_blocks(child, items);
        }
    }
}

impl Render for ActionItemsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme(window);
        let total: usize = self.groups.iter().map(|g| g.items.len()).sum();
        let subtitle = if self.loading {
            "Scanning notes…".to_owned()
        } else if total == 0 {
            "All caught up — no open action items across your notes.".to_owned()
        } else if total == 1 {
            "1 open action item across your notes".to_owned()
        } else {
            format!("{total} open action items across {} notes", self.groups.len())
        };

        let header_bar = self.title_bar.as_ref().map(|leading| {
            super::sidebar::title_bar(leading, crate::platform::windows::title_area(), cx)
        });

        div()
            .id("action-items-view")
            .size_full()
            .flex()
            .flex_col()
            .font_family(system_font(cx))
            .bg(colors.card)
            .text_color(colors.foreground)
            .children(header_bar)
            .child(
                div()
                    .id("action-items-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px_6()
                    .py_5()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(680.))
                            .flex()
                            .flex_col()
                            .gap_6()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_size(px(24.))
                                            .line_height(px(30.))
                                            .font_weight(FontWeight::BOLD)
                                            .child("Open Action Items"),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(colors.muted_foreground)
                                            .child(subtitle),
                                    ),
                            )
                            .children(self.groups.iter().enumerate().map(|(g_idx, group)| {
                                let sid = group.session_id.clone();
                                let note_title = if group.title.is_empty() {
                                    "Untitled note".to_owned()
                                } else {
                                    group.title.clone()
                                };
                                let folder = (!group.folder_path.is_empty())
                                    .then(|| SharedString::from(group.folder_path.clone()));
                                div()
                                    .id(("action-group", g_idx))
                                    .p_4()
                                    .rounded(radius::LG)
                                    .border_1()
                                    .border_color(colors.border)
                                    .bg(colors.background.opacity(0.5))
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id(("action-group-header", g_idx))
                                            .a11y_button(note_title.clone())
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .cursor_pointer()
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation()
                                            })
                                            .on_click({
                                                let sid = sid.clone();
                                                cx.listener(move |_, _, _, cx| {
                                                    cx.emit(ActionItemsEvent::OpenNote(
                                                        sid.clone(),
                                                    ));
                                                })
                                            })
                                            .child(
                                                svg()
                                                    .path("workspace/FileTextIcon.svg")
                                                    .size(px(15.))
                                                    .flex_shrink_0()
                                                    .text_color(colors.muted_foreground),
                                            )
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .truncate()
                                                    .hover(|s| s.underline())
                                                    .child(note_title),
                                            )
                                            .when_some(folder, |row, folder| {
                                                row.child(
                                                    div()
                                                        .ml_auto()
                                                        .px_2()
                                                        .py(px(1.))
                                                        .rounded(radius::FULL)
                                                        .bg(colors.muted)
                                                        .text_xs()
                                                        .text_color(colors.muted_foreground)
                                                        .child(folder),
                                                )
                                            }),
                                    )
                                    .children(group.items.iter().enumerate().map(
                                        |(i_idx, item_text)| {
                                            let sid = sid.clone();
                                            let label = SharedString::from(item_text.clone());
                                            div()
                                                .id((
                                                    "action-item",
                                                    g_idx * 1000 + i_idx,
                                                ))
                                                .a11y_button(label.clone())
                                                .px_2()
                                                .py(px(6.))
                                                .rounded(radius::SM)
                                                .flex()
                                                .items_start()
                                                .gap_2()
                                                .cursor_pointer()
                                                .hover(|s| s.bg(colors.accent.opacity(0.6)))
                                                .on_click(cx.listener(move |_, _, _, cx| {
                                                    cx.emit(ActionItemsEvent::OpenNote(
                                                        sid.clone(),
                                                    ));
                                                }))
                                                .child(
                                                    div()
                                                        .mt(px(3.))
                                                        .size(px(14.))
                                                        .flex_shrink_0()
                                                        .rounded(px(3.))
                                                        .border_1()
                                                        .border_color(colors.muted_foreground)
                                                        .bg(colors.card),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_sm()
                                                        .line_height(px(20.))
                                                        .child(label),
                                                )
                                        },
                                    ))
                            })),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn extracts_open_tasks_from_prosemirror_and_markdown_skipping_completed() {
        let pm = json!({
            "type": "doc",
            "content": [
                {
                    "type": "taskList",
                    "content": [
                        {
                            "type": "taskItem",
                            "attrs": {"status": "todo", "checked": false},
                            "content": [{
                                "type": "paragraph",
                                "content": [
                                    {"type": "text", "text": "Marie — Send revised term sheet "},
                                    {"type": "text", "text": "[14:18 · Marie]"}
                                ]
                            }]
                        },
                        {
                            "type": "taskItem",
                            "attrs": {"status": "done", "checked": true},
                            "content": [{
                                "type": "paragraph",
                                "content": [{"type": "text", "text": "Completed NDA"}]
                            }]
                        }
                    ]
                }
            ]
        })
        .to_string();

        assert_eq!(
            extract_open_tasks_from_document(&pm, "prosemirror_json"),
            vec!["Marie — Send revised term sheet [14:18 · Marie]"]
        );

        let md = "# Action Items\n- [ ] Follow up with BNP [09:42 · You]\n- [x] Archive draft\n* [ ] Validate Q4 budget";
        assert_eq!(
            extract_open_tasks_from_document(md, "markdown"),
            vec![
                "Follow up with BNP [09:42 · You]",
                "Validate Q4 budget"
            ]
        );
    }
}
