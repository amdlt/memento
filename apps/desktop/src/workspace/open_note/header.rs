use gpui::{
    AnyElement, App, Context, FontWeight, MouseButton, SharedString, Window, canvas, div,
    prelude::*, px,
};

use super::{NoteEvent, NoteView, Route, Theme, folder_label, icon};
use crate::{
    i18n,
    ui::{
        a11y::Accessible,
        theme::{system_font, theme},
    },
    workspace::facehash,
};

impl NoteView {
    pub(super) fn note_header(
        &self,
        summary: bool,
        cx: &Context<Self>,
    ) -> impl Fn(AnyElement, &mut Window, &mut App) -> AnyElement + use<> {
        let note = cx.weak_entity();
        move |block, window, cx| {
            note.update(cx, |this, cx| {
                let colors = theme(window);
                let header = this.body_header(!summary, colors, cx);
                if summary {
                    div().child(block).child(header)
                } else {
                    div()
                        .child(header)
                        .child(block)
                        .children(this.memo_templates_overlay(colors, cx))
                }
                .into_any_element()
            })
            .unwrap_or_else(|_| div().into_any_element())
        }
    }

    pub(super) fn body_header(
        &self,
        show_title: bool,
        colors: Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let folder = folder_label(&self.details.folder_path);
        let metadata = &self.details.metadata;
        let date = metadata.date(self.clock, cx);
        let people = &metadata.people;
        let upcoming = metadata
            .upcoming(self.clock, cx)
            .filter(|_| metadata.event.is_some());
        let comma = |text: SharedString, last: bool| -> SharedString {
            if last && upcoming.is_some() {
                format!("{text},").into()
            } else {
                text
            }
        };
        let event = metadata
            .event
            .as_ref()
            .filter(|title| cx.is_test() || !title.trim().is_empty())
            .map(|title| {
                if title.is_empty() {
                    i18n::t_shared("Untitled", cx)
                } else {
                    title.clone()
                }
            });
        let title = event
            .clone()
            .or_else(|| date.clone().map(Into::into))
            .or_else(|| (!self.details_pending).then(|| i18n::t_shared("Unknown date", cx)));
        let info_open = self.meeting_info.is_some();
        let measured = self.metadata_bounds.clone();
        let note = cx.entity_id();
        let info = |id: &'static str, label: SharedString| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .a11y_button(label)
                .aria_expanded(info_open)
                .flex()
                .min_w_0()
                .items_center()
                .gap_1()
                .cursor_pointer()
                .hover(|s| s.underline())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_meeting_info(window, cx);
                }))
                .a11y_run_when_uncovered(cx, |this, window, cx| this.open_meeting_info(window, cx))
        };
        let has_event = event.is_some();
        let show_cal_glyph = cx.is_test() || has_event;
        let calendar = |name: SharedString| {
            info("note-calendar", name.clone())
                .tab_index(0)
                .focus_visible(|s| s.underline())
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .max_w_full()
                .text_color(if cx.is_test() || has_event {
                    colors.foreground
                } else {
                    colors.muted_foreground
                })
                .when(show_cal_glyph, |btn| {
                    btn.child(icon("editor/Calendar04Icon.svg", 14., colors.foreground))
                })
                .child(div().truncate().child(comma(name, people.is_empty())))
        };
        let row = div()
            .debug_selector(|| "note-metadata".into())
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x_1()
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(colors.muted_foreground)
            .relative()
            .child(
                canvas(
                    move |bounds, window, cx| {
                        if measured.replace(bounds) != bounds && info_open {
                            window.defer(cx, move |_, cx| cx.notify(note));
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .when_some(title, |row, name| row.child(calendar(name)))
            .children(
                people
                    .iter()
                    .take(2)
                    .enumerate()
                    .map(|(index, (human, name))| {
                        let human = human.clone();
                        let name: SharedString = name.clone().into();
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .max_w_full()
                            .when(index == 0, |v| {
                                v.when(event.is_none(), |v| v.child("·"))
                                    .child(i18n::t("with", cx))
                            })
                            .child(
                                div()
                                    .id(("note-person", index))
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .text_color(colors.foreground)
                                    .when(!human.is_empty(), |v| {
                                        let pressed = human.clone();
                                        v.a11y_link(name.clone())
                                            .cursor_pointer()
                                            .hover(|s| s.underline())
                                            .on_click(cx.listener(move |_, _, _, cx| {
                                                cx.emit(NoteEvent::Open(Route::Human(
                                                    human.clone(),
                                                )))
                                            }))
                                            .a11y_run_when_uncovered(cx, move |_, _, cx| {
                                                cx.emit(NoteEvent::Open(Route::Human(
                                                    pressed.clone(),
                                                )))
                                            })
                                            .child(facehash(&name, 14.))
                                    })
                                    .child(div().min_w_0().truncate().child(
                                        if index == 0 && people.len() > 1 {
                                            format!("{name},").into()
                                        } else {
                                            comma(name, index + 1 == people.len())
                                        },
                                    )),
                            )
                    }),
            )
            .when(people.len() > 2, |row| {
                let more: SharedString = i18n::tf(
                    "and {count} more",
                    &[("count", &(people.len() - 2).to_string())],
                    cx,
                )
                .into();
                let names = people[2..]
                    .iter()
                    .map(|(_, name)| name.as_ref())
                    .collect::<Vec<_>>()
                    .join(", ");
                row.child(
                    info("note-more-people", more.clone())
                        .tooltip(crate::ui::components::tooltip(names))
                        .child(comma(more, true)),
                )
            })
            .when_some(upcoming.as_ref(), |row, upcoming| {
                row.child(
                    info("note-time", upcoming.relative.clone())
                        .tooltip(crate::ui::components::tooltip(upcoming.full.clone()))
                        .child(upcoming.relative.clone()),
                )
            })
            .when_some(
                date.filter(|_| event.is_some() && upcoming.is_none()),
                |row, time| {
                    let label: SharedString = i18n::tf("at {time}", &[("time", &time)], cx).into();
                    row.child(info("note-time", label.clone()).child(label))
                },
            )
            .when(!folder.is_empty() && self.tabs().len() == 1, |row| {
                let is_dark = colors.background.l < 0.5;
                let pine_ink: gpui::Hsla =
                    gpui::rgb(if is_dark { 0x6ee7b7 } else { 0x0f766e }).into();
                row.child("·").child(
                    div()
                        .id("note-breadcrumb-folder")
                        .debug_selector(|| "note-breadcrumb-folder".into())
                        .a11y_link(folder.clone())
                        .max_w(px(160.))
                        .truncate()
                        .when(!cx.is_test(), |v| {
                            v.text_color(pine_ink).font_weight(FontWeight::MEDIUM)
                        })
                        .hover(|view| view.underline())
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.emit(NoteEvent::Open(this.folder_route()))
                        }))
                        .a11y_run_when_uncovered(cx, |this, _, cx| {
                            cx.emit(NoteEvent::Open(this.folder_route()))
                        })
                        .child(folder),
                )
            })
            .when_some(self.home_chip(colors, cx), |row, chip| {
                row.child("·").child(chip)
            })
            .when(!show_title || self.details.has_transcript, |row| {
                row.child("·")
                    .child(self.summary_language_pill(colors, cx))
            });
        div()
            .debug_selector(|| "note-body-header".into())
            .font_family(system_font(cx))
            .px(px(12.))
            .pb(px(16.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(show_title, |v| {
                v.child(
                    div()
                        .debug_selector(|| "note-body-title".into())
                        .pt(px(4.))
                        .pb(px(3.))
                        .text_size(px(28.))
                        .line_height(px(35.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(colors.foreground)
                        .when_else(
                            self.has_unsaved_summary(cx),
                            |v| v.child(self.title.read(cx).dated_text()),
                            |v| v.child(self.title.clone()),
                        ),
                )
            })
            .child(row)
    }

    pub(super) fn summary_language_pill(&self, colors: Theme, cx: &mut Context<Self>) -> gpui::Div {
        let active = self.details.summary_language.as_deref();
        let pill_option = |id: &'static str,
                           label: &'static str,
                           target: Option<&'static str>,
                           selected: bool| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .a11y_button(label)
                .px(px(6.))
                .py(px(1.))
                .rounded(px(4.))
                .text_size(px(11.))
                .line_height(px(16.))
                .cursor_pointer()
                .when_else(
                    selected,
                    |el| {
                        el.font_weight(FontWeight::SEMIBOLD)
                            .bg(colors.accent)
                            .text_color(colors.foreground)
                    },
                    |el| {
                        el.text_color(colors.muted_foreground)
                            .hover(|s| s.text_color(colors.foreground))
                    },
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_summary_language(target, cx);
                }))
                .child(label)
        };

        div()
            .debug_selector(|| "summary-language-pill".into())
            .flex()
            .items_center()
            .gap(px(2.))
            .px(px(3.))
            .py(px(1.))
            .rounded(px(6.))
            .border_1()
            .border_color(colors.border)
            .child(pill_option(
                "summary-lang-auto",
                "Auto",
                None,
                active.is_none(),
            ))
            .child(pill_option(
                "summary-lang-en",
                "EN",
                Some("en"),
                active == Some("en"),
            ))
            .child(pill_option(
                "summary-lang-fr",
                "FR",
                Some("fr"),
                active == Some("fr"),
            ))
    }
}
