use std::collections::BTreeSet;

use egui::{Color32, Context, CornerRadius, Frame, Margin, Pos2, Rect, Stroke, Vec2};

use crate::catalog::accessories::find_end_bracket;
use crate::catalog::TerminalCatalog;
use crate::i18n::{tr, Language, Strings};
use crate::import::{parse_page_range_input, LoadedPdfDocument};
use crate::import::planner::{PdfBomImportPlan, StripImportPlan};
use crate::ui::icons::{
    compact_mfg_badge, ghost_icon_button, icon_button, primary_icon_button, show_responsive_modal,
    UiIcon,
};
use crate::ui::theme::{pill_badge, recessed_card, secondary_text_color, tokens};

/// Per-strip interactive selection inside the PDF BOM import dialog.
#[derive(Debug, Clone)]
pub struct StripImportChoice {
    pub selected: bool,
    pub selected_variant: usize,
    pub include_end_clamps: bool,
    /// Per-unknown-article mapping to a catalog `spec_id` (`None` = skip/unmapped).
    pub unknown_mappings: Vec<Option<String>>,
    /// Per-unknown-article search filter text in the mapping dropdown.
    pub unknown_searches: Vec<String>,
}

/// Confirmed result returned when the user clicks `"Ausgewählte Leisten übernehmen"`.
#[derive(Debug, Clone)]
pub struct SelectedStripImport {
    pub plan: StripImportPlan,
    pub variant_index: usize,
    pub include_end_clamps: bool,
    pub unknown_mappings: Vec<Option<String>>,
}

/// Interactive state for the PDF BOM import modal.
#[derive(Debug, Clone, Default)]
pub struct PdfImportDialogState {
    pub open: bool,
    pub source_label: String,
    pub error_message: Option<String>,
    pub plan: Option<PdfBomImportPlan>,
    pub choices: Vec<StripImportChoice>,
}

impl PdfImportDialogState {
    pub fn open_with_plan(&mut self, source_label: String, plan: PdfBomImportPlan) {
        self.choices = plan
            .strips
            .iter()
            .map(|s| {
                let unk_len = s.unknown_articles.len();
                StripImportChoice {
                    selected: s.total_terminal_count > 0 && !s.variants.is_empty(),
                    selected_variant: 0,
                    include_end_clamps: s.end_parts.has_pdf_end_clamps
                        || s.end_parts.auto_complement_brackets,
                    unknown_mappings: vec![None; unk_len],
                    unknown_searches: vec![String::new(); unk_len],
                }
            })
            .collect();
        self.source_label = source_label;
        self.error_message = None;
        self.plan = Some(plan);
        self.open = true;
    }

    pub fn open_with_error(&mut self, source_label: String, err: String) {
        self.source_label = source_label;
        self.error_message = Some(err);
        self.plan = None;
        self.choices.clear();
        self.open = true;
    }
}

fn strip_has_importable_blocks(strip: &StripImportPlan, choice: &StripImportChoice) -> bool {
    (strip.total_terminal_count > 0 && !strip.variants.is_empty())
        || choice.unknown_mappings.iter().any(|m| m.is_some())
}

fn draw_pill_badge(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).color(fg).strong().size(11.0));
        });
}

fn draw_strip_sequence_preview(
    ui: &mut egui::Ui,
    spec_ids: &[String],
    catalog: &TerminalCatalog,
) {
    if spec_ids.is_empty() {
        return;
    }
    let avail_w = (ui.available_width() - 8.0).clamp(120.0, 620.0);
    let h = 14.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, h), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(2), ui.visuals().faint_bg_color);

    let count = spec_ids.len() as f32;
    let step = (avail_w / count).max(1.5);
    let mut x = rect.min.x;

    for id in spec_ids {
        let block_w = step.min(rect.max.x - x).max(1.0);
        if block_w <= 0.2 || x >= rect.max.x {
            break;
        }
        let color = if let Some(spec) = catalog.find_by_id(id) {
            if spec.is_nt_disconnect_terminal() {
                Color32::from_rgb(14, 116, 144)
            } else if !spec.tiers.is_empty() && spec.tiers.iter().all(|t| t.behavior.is_pe()) {
                Color32::from_rgb(34, 197, 94)
            } else if !spec.tiers.is_empty() && spec.tiers.iter().all(|t| t.behavior.is_neutral()) {
                Color32::from_rgb(37, 99, 235)
            } else {
                Color32::from_rgb(120, 125, 134)
            }
        } else {
            Color32::GRAY
        };

        let r = Rect::from_min_max(Pos2::new(x, rect.min.y + 1.0), Pos2::new(x + block_w, rect.max.y - 1.0));
        painter.rect_filled(r, CornerRadius::ZERO, color);
        if step >= 4.0 {
            painter.line_segment(
                [Pos2::new(r.max.x, rect.min.y + 1.0), Pos2::new(r.max.x, rect.max.y - 1.0)],
                Stroke::new(0.6, ui.visuals().window_fill),
            );
        }
        x += step;
    }
}

/// Renders the intelligent EPLAN PDF BOM import modal.
/// Returns `Some(Vec<SelectedStripImport>)` when the user confirms importing the selected strips.
pub fn show_pdf_import_modal(
    ctx: &Context,
    state: &mut PdfImportDialogState,
    catalog: &TerminalCatalog,
    strings: &Strings,
) -> Option<Vec<SelectedStripImport>> {
    if !state.open {
        return None;
    }

    let mut confirmed: Option<Vec<SelectedStripImport>> = None;
    let mut open = state.open;
    let lang = strings.lang;
    let title = if state.source_label.is_empty() {
        tr::pdf_import_title(lang).to_string()
    } else {
        tr::pdf_import_file_title(lang, &state.source_label)
    };

    show_responsive_modal(
        ctx,
        "pdf_bom_import_modal",
        UiIcon::ImportPdf,
        &title,
        780.0,
        &mut open,
        state,
        |ui, state| {
            if let Some(err) = &state.error_message {
                Frame::group(ui.style())
                    .fill(Color32::from_rgba_unmultiplied(220, 38, 38, 28))
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(err)
                                    .color(Color32::from_rgb(239, 68, 68))
                                    .strong(),
                            )
                            .wrap(),
                        );
                    });
                return;
            }

            let Some(plan) = state.plan.as_ref() else {
                ui.label(tr::pdf_no_data(lang));
                return;
            };

            let recognized_total: usize =
                plan.strips.iter().map(|s| s.total_terminal_count).sum();
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(tr::pdf_summary(
                        lang,
                        plan.strips.len(),
                        recognized_total,
                        plan.skipped_foreign.len(),
                        plan.ignored_non_x_rows.len(),
                    ))
                    .color(secondary_text_color(ui)),
                );
            });
            ui.add_space(4.0);

            if !plan.strips.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    if icon_button(ui, UiIcon::SelectAll, tr::pdf_all_selectable(lang)).clicked() {
                        for (s, c) in plan.strips.iter().zip(state.choices.iter_mut()) {
                            c.selected = strip_has_importable_blocks(s, c);
                        }
                    }
                    if icon_button(ui, UiIcon::SelectNone, tr::select_none(strings.lang)).clicked() {
                        for c in &mut state.choices {
                            c.selected = false;
                        }
                    }
                });
                ui.add_space(4.0);
            }

            if plan.strips.is_empty() {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(tr::pdf_none_found(lang))
                            .color(secondary_text_color(ui)),
                    )
                    .wrap(),
                );
            }

            for (idx, (strip, choice)) in plan
                .strips
                .iter()
                .zip(state.choices.iter_mut())
                .enumerate()
            {
                // Ensure mapping vectors stay sized to unknown_articles
                if choice.unknown_mappings.len() != strip.unknown_articles.len() {
                    choice.unknown_mappings.resize(strip.unknown_articles.len(), None);
                }
                if choice.unknown_searches.len() != strip.unknown_articles.len() {
                    choice
                        .unknown_searches
                        .resize(strip.unknown_articles.len(), String::new());
                }

                let mapped_unknown_count: usize = strip
                    .unknown_articles
                    .iter()
                    .zip(choice.unknown_mappings.iter())
                    .filter_map(|(u, m)| m.as_ref().map(|_| u.quantity))
                    .sum();
                let effective_total = strip.total_terminal_count + mapped_unknown_count;
                let can_import = strip_has_importable_blocks(strip, choice);
                let card_stroke = if choice.selected && can_import {
                    Stroke::new(1.2, Color32::from_rgb(2, 132, 199))
                } else {
                    ui.visuals().widgets.noninteractive.bg_stroke
                };

                Frame::group(ui.style())
                    .stroke(card_stroke)
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        // Header row: Checkbox + BMK + Mfg badge(s) + Counts + Status Badges
                        ui.horizontal_wrapped(|ui| {
                            if can_import {
                                ui.checkbox(&mut choice.selected, "");
                            } else {
                                let mut dummy = false;
                                ui.add_enabled(false, egui::Checkbox::new(&mut dummy, ""));
                            }
                            ui.label(egui::RichText::new(&strip.bmk).strong().size(15.5));
                            if strip.manufacturers.is_empty() {
                                compact_mfg_badge(ui, &strip.dominant_manufacturer);
                            } else {
                                for mfg in &strip.manufacturers {
                                    compact_mfg_badge(ui, mfg);
                                }
                            }

                            let page_str = if strip.pages.len() <= 1 {
                                format!("P. {}", strip.pages.first().copied().unwrap_or(1))
                            } else {
                                format!(
                                    "P. {}-{}",
                                    strip.pages.first().copied().unwrap_or(1),
                                    strip.pages.last().copied().unwrap_or(1)
                                )
                            };
                            ui.label(
                                egui::RichText::new(format!(
                                    "({effective_total} {} | {page_str})",
                                    strings.blocks_unit
                                ))
                                .color(secondary_text_color(ui)),
                            );

                            if strip.has_nt_or_install {
                                draw_pill_badge(
                                    ui,
                                    tr::pdf_nt_badge(lang),
                                    Color32::from_rgb(14, 116, 144),
                                    Color32::WHITE,
                                );
                            }
                            if strip.end_parts.has_pdf_end_clamps
                                || strip.end_parts.has_pdf_end_plates
                            {
                                draw_pill_badge(
                                    ui,
                                    "PDF End Parts",
                                    Color32::from_rgb(15, 118, 110),
                                    Color32::WHITE,
                                );
                            } else if strip.end_parts.auto_complement_brackets
                                && choice.include_end_clamps
                            {
                                draw_pill_badge(
                                    ui,
                                    tr::pdf_end_parts_badge(lang),
                                    Color32::from_rgb(22, 163, 74),
                                    Color32::WHITE,
                                );
                            }
                            if !strip.ignored_jumpers.is_empty() {
                                draw_pill_badge(
                                    ui,
                                    tr::pdf_jumpers_ignored(lang),
                                    Color32::from_rgb(100, 116, 139),
                                    Color32::WHITE,
                                );
                            }
                            let unmapped_count = choice
                                .unknown_mappings
                                .iter()
                                .filter(|m| m.is_none())
                                .count();
                            if unmapped_count > 0 {
                                draw_pill_badge(
                                    ui,
                                    "Heuristik / Nicht in DB",
                                    Color32::from_rgb(217, 119, 6),
                                    Color32::WHITE,
                                );
                            } else if !strip.unknown_articles.is_empty() {
                                draw_pill_badge(
                                    ui,
                                    "Zugeordnet",
                                    Color32::from_rgb(22, 163, 74),
                                    Color32::WHITE,
                                );
                            }
                        });

                        // Recognized terminals summary
                        if !strip.terminals.is_empty() {
                            let summary = strip
                                .terminals
                                .iter()
                                .map(|t| format!("{}× {}", t.quantity, t.article_number))
                                .collect::<Vec<_>>()
                                .join("  |  ");
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(summary)
                                        .small()
                                        .color(secondary_text_color(ui)),
                                )
                                .wrap(),
                            );
                        }

                        // Unknown / heuristic terminal warnings + interactive catalog mapping
                        for (u_idx, unk) in strip.unknown_articles.iter().enumerate() {
                            let mapped_id = choice.unknown_mappings[u_idx].clone();
                            let mapped_spec =
                                mapped_id.as_deref().and_then(|id| catalog.find_by_id(id));
                            let tag_prefix = if unk.heuristic_matched {
                                "⚠ Heuristik (Nicht in DB)"
                            } else {
                                "⚠ Nicht in DB"
                            };
                            let warn_color = if mapped_spec.is_some() {
                                Color32::from_rgb(22, 163, 74)
                            } else {
                                Color32::from_rgb(217, 119, 6)
                            };
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!(
                                        "{tag_prefix}: {}× {} {} ({})",
                                        unk.quantity,
                                        unk.article_number,
                                        unk.type_number,
                                        unk.description
                                    ))
                                    .small()
                                    .color(warn_color),
                                )
                                .wrap(),
                            );

                            ui.push_id(("unk_map", idx, u_idx), |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    let current_label = if let Some(spec) = mapped_spec {
                                        format!("Zugeordnet: {} ({})", spec.name, spec.manufacturer)
                                    } else {
                                        "Zuordnen / bestätigen…".to_string()
                                    };
                                    egui::ComboBox::from_id_salt(("unk_combo", idx, u_idx))
                                        .selected_text(current_label)
                                        .width(280.0)
                                        .show_ui(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label("Suche:");
                                                ui.text_edit_singleline(
                                                    &mut choice.unknown_searches[u_idx],
                                                );
                                            });
                                            ui.separator();
                                            if ui
                                                .selectable_label(
                                                    choice.unknown_mappings[u_idx].is_none(),
                                                    "— Nicht übernehmen (überspringen) —",
                                                )
                                                .clicked()
                                            {
                                                choice.unknown_mappings[u_idx] = None;
                                            }
                                            let q = choice.unknown_searches[u_idx].trim();
                                            let mfg_opt = (unk.manufacturer != "Unbekannt")
                                                .then_some(unk.manufacturer.as_str());
                                            for spec in catalog.filter_specs(mfg_opt, q).into_iter().take(40) {
                                                let selected = choice.unknown_mappings[u_idx]
                                                    .as_deref()
                                                    == Some(spec.id.as_str());
                                                let item_lbl = format!(
                                                    "{} | {} ({})",
                                                    spec.manufacturer,
                                                    spec.name,
                                                    spec.effective_article_number().unwrap_or("-")
                                                );
                                                if ui.selectable_label(selected, item_lbl).clicked() {
                                                    choice.unknown_mappings[u_idx] =
                                                        Some(spec.id.clone());
                                                    choice.selected = true;
                                                }
                                            }
                                        });

                                    if mapped_spec.is_none()
                                        && let Some(sug_id) = &unk.suggested_spec_id
                                        && let Some(sug_spec) = catalog.find_by_id(sug_id)
                                        && ui
                                            .small_button(format!(
                                                "✓ Als {} übernehmen",
                                                sug_spec.name.split(" (").next().unwrap_or(&sug_spec.name)
                                            ))
                                            .clicked()
                                    {
                                        choice.unknown_mappings[u_idx] = Some(sug_spec.id.clone());
                                        choice.selected = true;
                                    }
                                });
                            });
                        }

                        // Ignored jumpers detail
                        if !strip.ignored_jumpers.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!(
                                        "Brücker aus PDF ignoriert: {}",
                                        strip.ignored_jumpers.join(", ")
                                    ))
                                    .small()
                                    .color(secondary_text_color(ui)),
                                )
                                .wrap(),
                            );
                        }

                        // End clamps toggle / PDF summary
                        if can_import {
                            let eb = find_end_bracket(&strip.end_parts.end_bracket_id);
                            if strip.end_parts.has_pdf_end_clamps {
                                let plates_note = if strip.end_parts.has_pdf_end_plates {
                                    format!(
                                        " + {} Abschlussplatte(n) aus PDF",
                                        strip.end_parts.pdf_end_plate_count
                                    )
                                } else {
                                    String::new()
                                };
                                ui.checkbox(
                                    &mut choice.include_end_clamps,
                                    format!(
                                        "Endhalter aus PDF übernehmen ({}× {}{} – keine Duplikate)",
                                        strip.end_parts.pdf_end_clamp_count,
                                        eb.name,
                                        plates_note
                                    ),
                                );
                            } else {
                                ui.checkbox(
                                    &mut choice.include_end_clamps,
                                    format!(
                                        "Endhalter automatisch ergänzen (2× {} {}, links & rechts)",
                                        eb.manufacturer, eb.name
                                    ),
                                );
                            }
                        }

                        // Multiple ordering variants radio picker (shown ONLY when > 1 unique variant!)
                        if strip.variants.len() > 1 {
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new("Anordnungsvariante (Stückzahlen identisch):")
                                    .small()
                                    .strong(),
                            );
                            for (v_idx, var) in strip.variants.iter().enumerate() {
                                ui.push_id((idx, v_idx), |ui| {
                                    ui.radio_value(
                                        &mut choice.selected_variant,
                                        v_idx,
                                        &var.label,
                                    );
                                });
                            }
                            if let Some(active_var) = strip.variants.get(choice.selected_variant) {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&active_var.description)
                                            .small()
                                            .color(secondary_text_color(ui)),
                                    )
                                    .wrap(),
                                );
                                draw_strip_sequence_preview(
                                    ui,
                                    &active_var.block_spec_ids,
                                    catalog,
                                );
                            }
                        } else if let Some(only_var) = strip.variants.first() {
                            draw_strip_sequence_preview(ui, &only_var.block_spec_ids, catalog);
                        }
                    });
                ui.add_space(6.0);
            }

            // Collapsible Skipped Foreign & Ignored Rows section
            if !plan.skipped_foreign.is_empty() || !plan.ignored_non_x_rows.is_empty() {
                egui::CollapsingHeader::new(format!(
                    "Übersprungen & ignoriertes Zubehör ({} Fremdhersteller, {} Nicht-Klemmen)",
                    plan.skipped_foreign.len(),
                    plan.ignored_non_x_rows.len()
                ))
                .default_open(false)
                .show(ui, |ui| {
                    for f in &plan.skipped_foreign {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(format!(
                                    "• {} | {}× {} [Hersteller: {}] – {}",
                                    f.bmk, f.quantity, f.article_number, f.manufacturer, f.description
                                ))
                                .small()
                                .color(secondary_text_color(ui)),
                            )
                            .wrap(),
                        );
                    }
                    if !plan.ignored_non_x_rows.is_empty() {
                        let sample: Vec<String> = plan
                            .ignored_non_x_rows
                            .iter()
                            .take(15)
                            .map(|r| format!("{} ({})", r.bmk, r.article_number))
                            .collect();
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(format!(
                                    "Gefiltert (Nicht-Klemmen): {}{}",
                                    sample.join(", "),
                                    if plan.ignored_non_x_rows.len() > 15 {
                                        " …"
                                    } else {
                                        ""
                                    }
                                ))
                                .small()
                                .color(secondary_text_color(ui)),
                            )
                            .wrap(),
                        );
                    }
                });
            }
        },
        |ui, state, close_requested| {
            let selected_count = state
                .plan
                .as_ref()
                .map(|p| {
                    p.strips
                        .iter()
                        .zip(state.choices.iter())
                        .filter(|(s, c)| c.selected && strip_has_importable_blocks(s, c))
                        .count()
                })
                .unwrap_or(0);

            let confirm_label = if selected_count > 0 {
                format!("Ausgewählte Leisten übernehmen ({selected_count})")
            } else {
                "Ausgewählte Leisten übernehmen".to_string()
            };

            let clicked = ui
                .add_enabled(selected_count > 0, |ui: &mut egui::Ui| {
                    primary_icon_button(ui, UiIcon::Check, &confirm_label)
                })
                .clicked();

            if clicked && let Some(plan) = state.plan.as_ref() {
                let picked: Vec<SelectedStripImport> = plan
                    .strips
                    .iter()
                    .zip(state.choices.iter())
                    .filter(|(s, c)| c.selected && strip_has_importable_blocks(s, c))
                    .map(|(s, c)| SelectedStripImport {
                        plan: s.clone(),
                        variant_index: c.selected_variant,
                        include_end_clamps: c.include_end_clamps,
                        unknown_mappings: c.unknown_mappings.clone(),
                    })
                    .collect();
                confirmed = Some(picked);
                *close_requested = true;
            }

            if icon_button(ui, UiIcon::Close, strings.btn_cancel).clicked() {
                *close_requested = true;
            }
        },
    );

    state.open = open;
    confirmed
}

/// Destination workflow once the user confirms which PDF pages to import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PdfImportTarget {
    /// Full PDF BOM import (populates Geräte-BMK + opens terminal strip picker if strips found).
    #[default]
    FullBom,
    /// Geräte-BMK tab PDF import (populates Geräte-BMK list directly).
    DevicesOnly,
}

/// Confirmed manual page selection returned by `show_pdf_page_picker_modal`.
pub struct ConfirmedPdfPageSelection {
    pub source_label: String,
    pub target: PdfImportTarget,
    pub doc: LoadedPdfDocument,
    pub selected_pages: BTreeSet<u32>,
}

/// Interactive state for the manual PDF page selection modal (no automatic page detection).
#[derive(Debug, Default)]
pub struct PdfPagePickerState {
    pub open: bool,
    pub source_label: String,
    pub target: PdfImportTarget,
    pub doc: Option<LoadedPdfDocument>,
    pub selected_pages: BTreeSet<u32>,
    pub range_input: String,
    pub range_error: Option<String>,
    pub last_clicked_page: Option<u32>,
    pub preview_page: Option<u32>,
    pub preview_lines: Vec<String>,
}

impl PdfPagePickerState {
    pub fn open_with_doc(
        &mut self,
        source_label: String,
        doc: LoadedPdfDocument,
        target: PdfImportTarget,
    ) {
        self.open = true;
        self.source_label = source_label;
        self.target = target;
        self.doc = Some(doc);
        // Intentionally start empty so the user picks pages manually (no automatic BOM page detection).
        self.selected_pages.clear();
        self.range_input.clear();
        self.range_error = None;
        self.last_clicked_page = None;
        self.preview_page = None;
        self.preview_lines.clear();
    }

    pub fn close_and_clear(&mut self) {
        self.open = false;
        self.doc = None;
        self.selected_pages.clear();
        self.range_input.clear();
        self.range_error = None;
        self.last_clicked_page = None;
        self.preview_page = None;
        self.preview_lines.clear();
    }
}

/// Formats a sorted set of 1-based page numbers into a compact human-readable range string
/// (e.g. `{12, 13, 14, 18, 20, 21}` -> `"12-14, 18, 20-21"`).
pub fn format_selected_pages_compact(pages: &BTreeSet<u32>) -> String {
    if pages.is_empty() {
        return String::new();
    }
    let mut parts: Vec<String> = Vec::new();
    let mut iter = pages.iter().copied();
    let mut start = iter.next().unwrap();
    let mut end = start;
    for p in iter {
        if p == end + 1 {
            end = p;
        } else {
            if start == end {
                parts.push(start.to_string());
            } else {
                parts.push(format!("{start}-{end}"));
            }
            start = p;
            end = p;
        }
    }
    if start == end {
        parts.push(start.to_string());
    } else {
        parts.push(format!("{start}-{end}"));
    }
    parts.join(", ")
}

/// Renders the manual PDF page selection modal for complete Plan PDFs or multi-page BOM PDFs.
/// Strictly manual selection — never auto-detects or auto-selects "Artikelstückliste" pages.
pub fn show_pdf_page_picker_modal(
    ctx: &Context,
    state: &mut PdfPagePickerState,
    strings: &Strings,
) -> Option<ConfirmedPdfPageSelection> {
    if !state.open {
        return None;
    }

    let de = matches!(strings.lang, Language::De);
    let mut confirmed: Option<ConfirmedPdfPageSelection> = None;
    let mut open = state.open;

    let title = if state.source_label.is_empty() {
        if de {
            "PDF-Seiten auswählen".to_string()
        } else {
            "Select PDF Pages".to_string()
        }
    } else if de {
        format!("PDF-Seiten auswählen — {}", state.source_label)
    } else {
        format!("Select PDF Pages — {}", state.source_label)
    };

    show_responsive_modal(
        ctx,
        "pdf_page_picker_modal",
        UiIcon::ImportPdf,
        &title,
        700.0,
        &mut open,
        state,
        |ui, state| {
            let t = tokens(ui);
            let Some(doc) = state.doc.as_ref() else {
                ui.label(if de {
                    "Kein PDF-Dokument geladen."
                } else {
                    "No PDF document loaded."
                });
                return;
            };

            let total_pages = doc.page_count();
            let valid_pages: Vec<u32> = doc.page_numbers().to_vec();
            let selected_count = state.selected_pages.len();

            // Summary badges
            ui.horizontal_wrapped(|ui| {
                pill_badge(
                    ui,
                    &if de {
                        format!("{total_pages} Seiten im PDF")
                    } else {
                        format!("{total_pages} pages in PDF")
                    },
                    t.text_secondary,
                    t.bg_recessed,
                );
                pill_badge(
                    ui,
                    &if de {
                        format!("{selected_count} ausgewählt")
                    } else {
                        format!("{selected_count} selected")
                    },
                    if selected_count > 0 {
                        t.accent_text
                    } else {
                        t.text_muted
                    },
                    if selected_count > 0 {
                        t.accent_soft
                    } else {
                        t.bg_recessed
                    },
                );
                if selected_count > 0 {
                    let compact = format_selected_pages_compact(&state.selected_pages);
                    let display_compact = if compact.chars().count() > 42 {
                        let s: String = compact.chars().take(41).collect();
                        format!("{s}…")
                    } else {
                        compact
                    };
                    ui.label(
                        egui::RichText::new(display_compact)
                            .monospace()
                            .size(11.5)
                            .color(t.text_secondary),
                    );
                }
            });

            ui.add_space(6.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(if de {
                        "Wähle die relevanten Seiten manuell aus (z. B. Artikelstückliste aus einer kompletten Plan-PDF). Es findet keine automatische Seitenerkennung statt."
                    } else {
                        "Manually select the relevant pages (e.g., parts list pages from a complete schematic PDF). No automatic page detection is performed."
                    })
                    .size(12.0)
                    .color(t.text_secondary),
                )
                .wrap(),
            );

            ui.add_space(8.0);

            // Range input & quick selection controls
            recessed_card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut state.range_input)
                            .hint_text(if de {
                                "Seitenbereich, z. B. 45-52, 58"
                            } else {
                                "Page range, e.g. 45-52, 58"
                            })
                            .desired_width(220.0),
                    );
                    let enter_pressed =
                        resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let apply_clicked = icon_button(
                        ui,
                        UiIcon::Check,
                        if de { "Bereich anwenden" } else { "Apply range" },
                    )
                    .clicked();

                    if resp.changed() {
                        if state.range_input.trim().is_empty() {
                            state.selected_pages.clear();
                            state.range_error = None;
                        } else if let Ok(parsed) =
                            parse_page_range_input(&state.range_input, &valid_pages)
                        {
                            state.selected_pages = parsed;
                            state.range_error = None;
                        }
                    }

                    if enter_pressed || apply_clicked {
                        match parse_page_range_input(&state.range_input, &valid_pages) {
                            Ok(parsed) => {
                                state.selected_pages = parsed;
                                state.range_error = None;
                            }
                            Err(err) => {
                                state.range_error = Some(err);
                            }
                        }
                    }

                    ui.separator();

                    if icon_button(
                        ui,
                        UiIcon::SelectAll,
                        if de { "Alle Seiten" } else { "All pages" },
                    )
                    .clicked()
                    {
                        state.selected_pages = valid_pages.iter().copied().collect();
                        state.range_input = format_selected_pages_compact(&state.selected_pages);
                        state.range_error = None;
                    }
                    if icon_button(
                        ui,
                        UiIcon::SelectNone,
                        if de { "Keine" } else { "None" },
                    )
                    .clicked()
                    {
                        state.selected_pages.clear();
                        state.range_input.clear();
                        state.range_error = None;
                    }
                });

                if let Some(err) = &state.range_error {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(err).size(11.5).color(t.warning));
                }
            });

            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(if de {
                    "Klick = Seite umschalten  ·  Umschalt+Klick = von–bis auswählen  ·  Rechtsklick = Textvorschau der Seite"
                } else {
                    "Click = toggle page  ·  Shift+Click = select range  ·  Right-click = page text preview"
                })
                .size(11.5)
                .color(t.text_muted),
            );
            ui.add_space(4.0);

            // Scrollable clickable grid of all pages
            let shift_held = ui.input(|i| i.modifiers.shift);
            let mut preview_request: Option<u32> = None;

            Frame::NONE
                .fill(t.bg_panel)
                .stroke(Stroke::new(1.0, t.border_hairline))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .id_salt("pdf_page_picker_grid_scroll")
                        .max_height(240.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                            ui.horizontal_wrapped(|ui| {
                                for &page_num in &valid_pages {
                                    let is_selected = state.selected_pages.contains(&page_num);
                                    let fill = if is_selected {
                                        t.accent_soft
                                    } else {
                                        t.bg_surface
                                    };
                                    let stroke = if is_selected {
                                        Stroke::new(1.2, t.accent)
                                    } else {
                                        Stroke::new(1.0, t.border_hairline)
                                    };
                                    let txt_color = if is_selected {
                                        t.accent_text
                                    } else {
                                        t.text_primary
                                    };
                                    let label = egui::RichText::new(page_num.to_string())
                                        .monospace()
                                        .size(12.5)
                                        .color(txt_color);
                                    let label = if is_selected { label.strong() } else { label };

                                    let btn = egui::Button::new(label)
                                        .fill(fill)
                                        .stroke(stroke)
                                        .corner_radius(CornerRadius::same(6))
                                        .min_size(Vec2::new(50.0, 28.0));
                                    let resp = ui.add(btn);

                                    if resp.clicked() {
                                        if shift_held
                                            && let Some(anchor) = state.last_clicked_page
                                        {
                                            let (lo, hi) = if anchor <= page_num {
                                                (anchor, page_num)
                                            } else {
                                                (page_num, anchor)
                                            };
                                            let select_val = !is_selected;
                                            for &p in &valid_pages {
                                                if p >= lo && p <= hi {
                                                    if select_val {
                                                        state.selected_pages.insert(p);
                                                    } else {
                                                        state.selected_pages.remove(&p);
                                                    }
                                                }
                                            }
                                        } else if is_selected {
                                            state.selected_pages.remove(&page_num);
                                        } else {
                                            state.selected_pages.insert(page_num);
                                        }
                                        state.last_clicked_page = Some(page_num);
                                        state.range_input =
                                            format_selected_pages_compact(&state.selected_pages);
                                        state.range_error = None;
                                    }

                                    if resp.secondary_clicked() {
                                        preview_request = Some(page_num);
                                    }
                                }
                            });
                        });
                });

            // Optional on-demand single-page preview button for the last clicked page
            if let Some(last_p) = state.last_clicked_page {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ghost_icon_button(
                        ui,
                        UiIcon::Search,
                        &if de {
                            format!("Textvorschau für Seite {last_p} anzeigen")
                        } else {
                            format!("Preview text of page {last_p}")
                        },
                    )
                    .clicked()
                    {
                        preview_request = Some(last_p);
                    }
                });
            }

            if let Some(p) = preview_request {
                state.preview_page = Some(p);
                state.preview_lines = doc.extract_page_preview_lines(p, 8);
            }

            if let Some(p) = state.preview_page {
                ui.add_space(6.0);
                recessed_card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(if de {
                                format!("Textvorschau — Seite {p}")
                            } else {
                                format!("Text Preview — Page {p}")
                            })
                            .size(12.0)
                            .strong()
                            .color(t.text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ghost_icon_button(ui, UiIcon::Close, "").clicked() {
                                state.preview_page = None;
                                state.preview_lines.clear();
                            }
                        });
                    });
                    ui.add_space(2.0);
                    if state.preview_lines.is_empty() {
                        ui.label(
                            egui::RichText::new(if de {
                                "(Kein extrahierbarer Text auf dieser Seite)"
                            } else {
                                "(No extractable text on this page)"
                            })
                            .size(11.5)
                            .color(t.text_muted),
                        );
                    } else {
                        for line in &state.preview_lines {
                            let clipped = if line.chars().count() > 110 {
                                let s: String = line.chars().take(109).collect();
                                format!("{s}…")
                            } else {
                                line.clone()
                            };
                            ui.label(
                                egui::RichText::new(clipped)
                                    .monospace()
                                    .size(11.0)
                                    .color(t.text_secondary),
                            );
                        }
                    }
                });
            }
        },
        |ui, state, close_requested| {
            let selected_count = state.selected_pages.len();
            let confirm_label = if de {
                if selected_count > 0 {
                    format!("Ausgewählte Seiten importieren ({selected_count})")
                } else {
                    "Ausgewählte Seiten importieren".to_string()
                }
            } else if selected_count > 0 {
                format!("Import selected pages ({selected_count})")
            } else {
                "Import selected pages".to_string()
            };

            let clicked = ui
                .add_enabled(selected_count > 0, |ui: &mut egui::Ui| {
                    primary_icon_button(ui, UiIcon::Check, &confirm_label)
                })
                .clicked();

            if clicked && let Some(doc) = state.doc.take() {
                confirmed = Some(ConfirmedPdfPageSelection {
                    source_label: state.source_label.clone(),
                    target: state.target,
                    doc,
                    selected_pages: state.selected_pages.clone(),
                });
                *close_requested = true;
            }

            if icon_button(ui, UiIcon::Close, strings.btn_cancel).clicked() {
                *close_requested = true;
            }
        },
    );

    if !open {
        state.close_and_clear();
    }
    confirmed
}

