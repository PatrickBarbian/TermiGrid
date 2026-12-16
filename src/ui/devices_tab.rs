use std::collections::BTreeSet;

use egui::{Color32, Context, CornerRadius, Frame, Margin, Stroke, Ui};

use crate::devices::classifier::ClassificationSource;
use crate::devices::rules_db::{
    DeviceLabelRulesDb, DEVICE_GROUPS, KEY_MANUFACTURERS, WILDCARD_MANUFACTURER,
};
use crate::devices::{build_web_search_url, DeviceEntry};
use crate::i18n::{tr, Language};
use crate::ui::icons::{
    danger_icon_button, ghost_icon_button, icon_button, icon_only_button, primary_icon_button,
    segmented_control, show_responsive_modal, UiIcon,
};
use crate::ui::theme::{pill_badge, recessed_card, section_card, tokens, ThemeTokens};
use crate::ui::updater::open_external_url;

/// Active sub-view inside the "Schild-Übersetzer verwalten" modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TranslatorModalTab {
    #[default]
    Rules,
    Learned,
}

/// Interactive state for the "Geräte-BMK" tab and its Label Translator modal.
#[derive(Debug, Clone)]
pub struct DevicesTabState {
    pub search: String,
    pub mfg_filter: Option<String>,
    /// `None` = Alle, `Some("")` = Nur Unbekannte, `Some(name)` = specific label type.
    pub label_filter: Option<String>,
    pub only_unknown: bool,
    /// Excludes `-W...` cable/wire rows from display & export by default.
    pub hide_cables: bool,
    /// When true, Excel export uses `Kurz-BMK` (`-6S1`) instead of `Voll-BMK` (`=NSV+A01-6S1`).
    pub use_short_bmk: bool,

    // Translator modal state ("Schild-Übersetzer verwalten")
    pub translator_modal_open: bool,
    pub translator_tab: TranslatorModalTab,
    pub draft_manufacturer: String,
    pub draft_device_group: String,
    pub draft_label_type: String,
}

impl Default for DevicesTabState {
    fn default() -> Self {
        Self {
            search: String::new(),
            mfg_filter: None,
            label_filter: None,
            only_unknown: false,
            hide_cables: true,
            use_short_bmk: false,
            translator_modal_open: false,
            translator_tab: TranslatorModalTab::Rules,
            draft_manufacturer: WILDCARD_MANUFACTURER.to_string(),
            draft_device_group: DEVICE_GROUPS[0].to_string(),
            draft_label_type: String::new(),
        }
    }
}

/// High-level actions emitted by the Geräte-BMK tab for `TermiGridApp` to handle.
#[derive(Debug, Clone)]
pub enum DevicesTabAction {
    ImportPdfBom,
    ImportEplanCsv,
    ExportXlsx { use_short_bmk: bool },
    LearnDevice(usize),
    ReapplyRules,
    SaveRulesDb,
    ResetRulesDb,
}

/// Returns a deterministic calm color pair `(text_color, bg_fill, border)` for a known `label_type`.
fn label_type_badge_colors(label_type: &str, t: ThemeTokens) -> (Color32, Color32, Color32) {
    if label_type.trim().is_empty() {
        return (t.warning, t.warning_soft, t.warning);
    }

    // Calm high-contrast palette for distinct label types (works cleanly in Dark and Light mode)
    let palette: &[(Color32, Color32)] = if t.dark {
        &[
            (Color32::from_rgb(125, 211, 252), Color32::from_rgba_unmultiplied(14, 165, 233, 34)), // Sky
            (Color32::from_rgb(134, 239, 172), Color32::from_rgba_unmultiplied(34, 197, 94, 30)),  // Emerald
            (Color32::from_rgb(196, 181, 253), Color32::from_rgba_unmultiplied(139, 92, 246, 34)), // Violet
            (Color32::from_rgb(253, 186, 116), Color32::from_rgba_unmultiplied(249, 115, 22, 30)), // Orange
            (Color32::from_rgb(103, 232, 249), Color32::from_rgba_unmultiplied(6, 182, 212, 32)),  // Cyan
            (Color32::from_rgb(249, 168, 212), Color32::from_rgba_unmultiplied(236, 72, 153, 30)), // Pink
        ]
    } else {
        &[
            (Color32::from_rgb(3, 105, 161), Color32::from_rgba_unmultiplied(2, 132, 199, 24)),
            (Color32::from_rgb(21, 128, 61), Color32::from_rgba_unmultiplied(22, 163, 74, 22)),
            (Color32::from_rgb(109, 40, 217), Color32::from_rgba_unmultiplied(124, 58, 237, 22)),
            (Color32::from_rgb(194, 65, 12), Color32::from_rgba_unmultiplied(234, 88, 12, 22)),
            (Color32::from_rgb(14, 116, 144), Color32::from_rgba_unmultiplied(8, 145, 178, 22)),
            (Color32::from_rgb(190, 24, 93), Color32::from_rgba_unmultiplied(219, 39, 119, 20)),
        ]
    };

    let hash = label_type
        .bytes()
        .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
    let (fg, bg) = palette[hash % palette.len()];
    let border = Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), if t.dark { 95 } else { 85 });
    (fg, bg, border)
}

/// Renders the dedicated top-level "Geräte-BMK" tab.
pub fn show_devices_tab(
    ui: &mut Ui,
    devices: &mut [DeviceEntry],
    rules_db: &DeviceLabelRulesDb,
    state: &mut DevicesTabState,
    lang: Language,
) -> Option<DevicesTabAction> {
    let t = tokens(ui);
    let de = matches!(lang, Language::De);
    let mut action: Option<DevicesTabAction> = None;

    // Collect distinct manufacturers and label types for filter dropdowns
    let mut manufacturers: BTreeSet<String> = BTreeSet::new();
    let mut present_labels: BTreeSet<String> = BTreeSet::new();
    let mut total_visible_pool = 0usize;
    let mut selected_count = 0usize;
    let mut unknown_count = 0usize;
    let mut cable_count = 0usize;

    for dev in devices.iter() {
        if dev.is_cable {
            cable_count += 1;
            if state.hide_cables {
                continue;
            }
        }
        total_visible_pool += 1;
        if dev.include_in_export {
            selected_count += 1;
        }
        if dev.is_unmapped() {
            unknown_count += 1;
        }
        if !dev.manufacturer.trim().is_empty() {
            manufacturers.insert(dev.manufacturer.clone());
        }
        if !dev.label_type.trim().is_empty() {
            present_labels.insert(dev.label_type.clone());
        }
    }

    // ── Header & Primary CTA Bar ─────────────────────────────────────────────
    section_card(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(if de {
                    "Geräte-BMK & Schilder-Zuordnung"
                } else {
                    "Device Tags & Label Mapping"
                })
                .size(16.0)
                .strong()
                .color(t.text_primary),
            );
            ui.add_space(6.0);

            pill_badge(
                ui,
                &if de {
                    format!("{total_visible_pool} Geräte")
                } else {
                    format!("{total_visible_pool} devices")
                },
                t.text_secondary,
                t.bg_recessed,
            );
            pill_badge(
                ui,
                &if de {
                    format!("{selected_count} für Export")
                } else {
                    format!("{selected_count} selected")
                },
                t.accent_text,
                t.accent_soft,
            );
            if unknown_count > 0 {
                pill_badge(
                    ui,
                    &if de {
                        format!("{unknown_count} unbekannt")
                    } else {
                        format!("{unknown_count} unmapped")
                    },
                    t.warning,
                    t.warning_soft,
                );
            }
            if cable_count > 0 && state.hide_cables {
                pill_badge(
                    ui,
                    &if de {
                        format!("{cable_count} Kabel (-W) ausgeblendet")
                    } else {
                        format!("{cable_count} cables (-W) hidden")
                    },
                    t.text_muted,
                    t.bg_recessed,
                );
            }
        });

        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            // Secondary calm controls
            if icon_button(
                ui,
                UiIcon::ImportPdf,
                if de { "PDF / Plan laden" } else { "Import PDF / Plan" },
            )
            .on_hover_text(if de {
                "Artikelstückliste oder komplette Plan-PDF laden und relevante Seiten manuell auswählen."
            } else {
                "Load a parts-list PDF or complete schematic PDF and manually pick the relevant pages."
            })
            .clicked()
            {
                action = Some(DevicesTabAction::ImportPdfBom);
            }
            if icon_button(
                ui,
                UiIcon::FolderOpen,
                if de { "EPLAN-CSV laden" } else { "Import EPLAN CSV" },
            )
            .clicked()
            {
                action = Some(DevicesTabAction::ImportEplanCsv);
            }
            if icon_button(
                ui,
                UiIcon::Settings,
                if de {
                    "Schild-Übersetzer verwalten"
                } else {
                    "Manage Label Translator"
                },
            )
            .clicked()
            {
                state.translator_modal_open = true;
            }
            if !devices.is_empty()
                && ghost_icon_button(
                    ui,
                    UiIcon::RefreshCheck,
                    if de { "Regeln neu anwenden" } else { "Re-apply rules" },
                )
                .clicked()
            {
                action = Some(DevicesTabAction::ReapplyRules);
            }

            ui.separator();

            // Voll-BMK vs Kurz-BMK toggle for Excel export
            ui.checkbox(
                &mut state.use_short_bmk,
                if de {
                    "Kurz-BMK (ohne =Anlage+Ort)"
                } else {
                    "Short BMK (without =Plant+Loc)"
                },
            )
            .on_hover_text(if de {
                "Exportiert z.B. „-6S1“ statt „=NSV+A01-6S1“ in der BMK-Spalte."
            } else {
                "Exports e.g. \"-6S1\" instead of \"=NSV+A01-6S1\" in the BMK column."
            });

            // Single Primary CTA (One-Standout-Rule)
            ui.add_enabled_ui(selected_count > 0, |ui| {
                if primary_icon_button(
                    ui,
                    UiIcon::ExportXlsx,
                    if de {
                        "Excel-Beschriftung exportieren (Geräte-BMK)"
                    } else {
                        "Export Excel Labels (Device Tags)"
                    },
                )
                .clicked()
                {
                    action = Some(DevicesTabAction::ExportXlsx {
                        use_short_bmk: state.use_short_bmk,
                    });
                }
            });
        });
    });

    ui.add_space(8.0);

    // ── Empty State ──────────────────────────────────────────────────────────
    if devices.is_empty() {
        recessed_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add_space(28.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new(if de {
                        "Noch keine Geräte-BMK aus einer Stückliste geladen"
                    } else {
                        "No device tags loaded from a BOM yet"
                    })
                    .size(15.5)
                    .strong()
                    .color(t.text_primary),
                );
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(if de {
                            "Importiere eine EPLAN-PDF-Stückliste oder EPLAN-CSV. TermiGrid extrahiert automatisch alle Nicht-Klemmen-Geräte, dedupliziert Zubehör (Hilfsschalter, LED-Elemente, Adapter) auf ein eindeutiges BMK und ordnet passende Schildtypen für den Etikettendrucker zu."
                        } else {
                            "Import an EPLAN PDF parts list or EPLAN CSV. TermiGrid automatically extracts all non-terminal devices, deduplicates accessories (auxiliary contacts, LEDs, adapters) to one unique tag, and maps them to print-ready label types."
                        })
                        .size(12.5)
                        .color(t.text_secondary),
                    )
                    .wrap(),
                );
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if primary_icon_button(
                        ui,
                        UiIcon::ImportPdf,
                        if de { "PDF-Stückliste importieren" } else { "Import PDF BOM" },
                    )
                    .clicked()
                    {
                        action = Some(DevicesTabAction::ImportPdfBom);
                    }
                    if icon_button(
                        ui,
                        UiIcon::FolderOpen,
                        if de { "EPLAN-CSV importieren" } else { "Import EPLAN CSV" },
                    )
                    .clicked()
                    {
                        action = Some(DevicesTabAction::ImportEplanCsv);
                    }
                });
            });
            ui.add_space(28.0);
        });
        return action;
    }

    // ── Filter & Search Bar ──────────────────────────────────────────────────
    recessed_card(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.search)
                    .hint_text(if de {
                        "Suche BMK, Typ, Artikel, Beschreibung…"
                    } else {
                        "Search tag, type, article, description…"
                    })
                    .desired_width(220.0),
            );
            if !state.search.is_empty()
                && icon_only_button(ui, UiIcon::Clear, false, tr::clear_search(lang)).clicked()
            {
                state.search.clear();
            }

            // Manufacturer filter dropdown
            let mfg_selected = state.mfg_filter.as_deref().unwrap_or(WILDCARD_MANUFACTURER);
            egui::ComboBox::from_id_salt("devices_mfg_filter")
                .width(145.0)
                .selected_text(format!(
                    "{}: {mfg_selected}",
                    if de { "Hersteller" } else { "Vendor" }
                ))
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut state.mfg_filter,
                        None,
                        if de { "Alle Hersteller" } else { "All Vendors" },
                    );
                    for m in &manufacturers {
                        ui.selectable_value(&mut state.mfg_filter, Some(m.clone()), m);
                    }
                });

            // Label type filter dropdown
            let lbl_selected = match state.label_filter.as_deref() {
                None => if de { "Alle" } else { "All" },
                Some("") => if de { "Unbekannt" } else { "Unmapped" },
                Some(v) => v,
            };
            egui::ComboBox::from_id_salt("devices_label_filter")
                .width(185.0)
                .selected_text(format!(
                    "{}: {lbl_selected}",
                    if de { "Schildtyp" } else { "Label" }
                ))
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut state.label_filter,
                        None,
                        if de { "Alle Schildtypen" } else { "All Label Types" },
                    );
                    ui.selectable_value(
                        &mut state.label_filter,
                        Some(String::new()),
                        if de { "Unbekannt / Unzugeordnet" } else { "Unmapped" },
                    );
                    for lt in &present_labels {
                        ui.selectable_value(&mut state.label_filter, Some(lt.clone()), lt);
                    }
                });

            ui.checkbox(
                &mut state.only_unknown,
                if de { "Nur Unbekannte" } else { "Only Unmapped" },
            );

            let prev_hide_cables = state.hide_cables;
            ui.checkbox(
                &mut state.hide_cables,
                if de {
                    "Kabel (-W…) ausblenden"
                } else {
                    "Hide cables (-W…)"
                },
            );
            if prev_hide_cables != state.hide_cables {
                // Keep cable include_in_export synchronized when user toggles cable visibility
                for dev in devices.iter_mut().filter(|d| d.is_cable) {
                    dev.include_in_export = !state.hide_cables;
                }
            }
        });
    });

    ui.add_space(6.0);

    // Filter row indices
    let q = state.search.trim().to_lowercase();
    let visible_indices: Vec<usize> = devices
        .iter()
        .enumerate()
        .filter(|(_, d)| {
            if state.hide_cables && d.is_cable {
                return false;
            }
            if state.only_unknown && !d.is_unmapped() {
                return false;
            }
            if let Some(ref m) = state.mfg_filter
                && !d.manufacturer.eq_ignore_ascii_case(m)
            {
                return false;
            }
            if let Some(ref lf) = state.label_filter {
                if lf.is_empty() {
                    if !d.is_unmapped() {
                        return false;
                    }
                } else if !d.label_type.eq_ignore_ascii_case(lf) {
                    return false;
                }
            }
            if !q.is_empty() {
                let hay = format!(
                    "{} {} {} {} {} {} {}",
                    d.bmk,
                    d.manufacturer,
                    d.type_number,
                    d.article_number,
                    d.description,
                    d.device_group,
                    d.label_type
                )
                .to_lowercase();
                if !hay.contains(&q) {
                    return false;
                }
            }
            true
        })
        .map(|(i, _)| i)
        .collect();

    // Quick select/deselect visible bar
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(if de {
                format!("{} von {} Einträgen sichtbar", visible_indices.len(), total_visible_pool)
            } else {
                format!("Showing {} of {} entries", visible_indices.len(), total_visible_pool)
            })
            .size(11.5)
            .color(t.text_muted),
        );
        ui.add_space(8.0);
        if ghost_icon_button(ui, UiIcon::SelectAll, if de { "Alle sichtbaren" } else { "Select visible" }).clicked() {
            for &idx in &visible_indices {
                devices[idx].include_in_export = true;
            }
        }
        if ghost_icon_button(ui, UiIcon::SelectNone, if de { "Keine sichtbaren" } else { "Deselect visible" }).clicked() {
            for &idx in &visible_indices {
                devices[idx].include_in_export = false;
            }
        }
    });

    ui.add_space(4.0);

    // Collect all selectable label types (DB presets + any custom values already present)
    let mut all_label_types: Vec<String> = rules_db.label_types.clone();
    for lt in &present_labels {
        if !all_label_types.iter().any(|e| e.eq_ignore_ascii_case(lt)) {
            all_label_types.push(lt.clone());
        }
    }

    // ── Devices Overview Table ───────────────────────────────────────────────
    Frame::NONE
        .fill(t.bg_panel)
        .stroke(Stroke::new(1.0, t.border_hairline))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            egui::ScrollArea::both()
                .id_salt("devices_bmk_table_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("devices_bmk_grid")
                        .num_columns(7)
                        .spacing([10.0, 6.0])
                        .striped(true)
                        .min_col_width(32.0)
                        .show(ui, |ui| {
                            // Header row
                            let hdr = |ui: &mut Ui, text: &str| {
                                ui.label(
                                    egui::RichText::new(text)
                                        .size(11.5)
                                        .strong()
                                        .color(t.text_secondary),
                                );
                            };
                            hdr(ui, if de { "Export" } else { "Exp." });
                            hdr(ui, "BMK");
                            hdr(ui, if de { "Hersteller" } else { "Manufacturer" });
                            hdr(ui, if de { "Hauptgerät" } else { "Primary Device" });
                            hdr(ui, if de { "Gerätegruppe" } else { "Device Group" });
                            hdr(ui, if de { "Schildtyp" } else { "Label Type" });
                            hdr(ui, tr::actions_col(lang));
                            ui.end_row();

                            for &idx in &visible_indices {
                                let dev = &mut devices[idx];

                                // 1. Checkbox (Include in export)
                                ui.checkbox(&mut dev.include_in_export, "");

                                // 2. BMK (editable)
                                let bmk_resp = ui.add(
                                    egui::TextEdit::singleline(&mut dev.bmk)
                                        .font(egui::TextStyle::Monospace)
                                        .desired_width(142.0),
                                );
                                if state.use_short_bmk {
                                    bmk_resp.on_hover_text(format!(
                                        "{}: {}",
                                        if de { "Kurz-BMK im Export" } else { "Short BMK in export" },
                                        dev.short_bmk()
                                    ));
                                }

                                // 3. Manufacturer
                                ui.label(
                                    egui::RichText::new(&dev.manufacturer)
                                        .size(12.0)
                                        .color(t.text_primary),
                                );

                                // 4. Hauptgerät (Type / Description + Accessory badge)
                                ui.horizontal(|ui| {
                                    let main_txt = dev.primary_display();
                                    let truncated = if main_txt.chars().count() > 46 {
                                        let s: String = main_txt.chars().take(45).collect();
                                        format!("{s}…")
                                    } else {
                                        main_txt.clone()
                                    };
                                    let lbl = ui.label(
                                        egui::RichText::new(truncated)
                                            .size(12.0)
                                            .color(t.text_primary),
                                    );
                                    if !dev.article_number.is_empty() || main_txt.chars().count() > 46 {
                                        lbl.on_hover_text(format!(
                                            "{main_txt}\n{}: {}",
                                            if de { "Artikelnummer" } else { "Article No." },
                                            dev.article_number
                                        ));
                                    }
                                    if dev.accessory_count > 0 {
                                        pill_badge(
                                            ui,
                                            &format!(
                                                "+{} {}",
                                                dev.accessory_count,
                                                if de { "Zubehör" } else { "acc." }
                                            ),
                                            t.text_muted,
                                            t.bg_recessed,
                                        );
                                    }
                                });

                                // 5. Gerätegruppe (Dropdown — changing auto-updates Schildtyp via DB!)
                                let prev_group = dev.device_group.clone();
                                egui::ComboBox::from_id_salt(("dev_group", idx))
                                    .width(172.0)
                                    .selected_text(&dev.device_group)
                                    .show_ui(ui, |ui| {
                                        for &grp in DEVICE_GROUPS {
                                            ui.selectable_value(
                                                &mut dev.device_group,
                                                grp.to_string(),
                                                grp,
                                            );
                                        }
                                    });
                                if dev.device_group != prev_group {
                                    dev.source = ClassificationSource::Manual;
                                    dev.refresh_label_from_db(rules_db);
                                }

                                // 6. Schildtyp (color-coded dropdown; unmapped highlighted yellow/orange)
                                let (badge_fg, badge_bg, badge_border) =
                                    label_type_badge_colors(&dev.label_type, t);
                                Frame::NONE
                                    .fill(badge_bg)
                                    .stroke(Stroke::new(1.0, badge_border))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::symmetric(4, 1))
                                    .show(ui, |ui| {
                                        let display_lbl = if dev.is_unmapped() {
                                            if de {
                                                "⚠ Unbekannt — wählen…"
                                            } else {
                                                "⚠ Unmapped — select…"
                                            }
                                        } else {
                                            dev.label_type.as_str()
                                        };
                                        let prev_lbl = dev.label_type.clone();
                                        egui::ComboBox::from_id_salt(("dev_label_type", idx))
                                            .width(196.0)
                                            .selected_text(
                                                egui::RichText::new(display_lbl)
                                                    .size(12.0)
                                                    .color(badge_fg)
                                                    .strong(),
                                            )
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(
                                                    &mut dev.label_type,
                                                    String::new(),
                                                    if de {
                                                        "(Unbekannt / Kein Schild)"
                                                    } else {
                                                        "(Unmapped)"
                                                    },
                                                );
                                                for lt in &all_label_types {
                                                    ui.selectable_value(
                                                        &mut dev.label_type,
                                                        lt.clone(),
                                                        lt,
                                                    );
                                                }
                                            });
                                        if dev.label_type != prev_lbl {
                                            dev.source = ClassificationSource::Manual;
                                        }
                                    });

                                // 7. Quick Actions: "Merken" + "Web" (🔍)
                                ui.horizontal(|ui| {
                                    let can_learn = !dev.is_unmapped()
                                        && (!dev.article_number.trim().is_empty()
                                            || !dev.type_number.trim().is_empty());
                                    let learn_btn = ui
                                        .add_enabled_ui(can_learn, |ui| {
                                            icon_button(
                                                ui,
                                                UiIcon::Bookmark,
                                                if de { "Merken" } else { "Learn" },
                                            )
                                        })
                                        .inner
                                        .on_hover_text(if de {
                                            "Speichert diesen Schildtyp dauerhaft für genau diese Artikel-/Typnummer in device_label_rules.json."
                                        } else {
                                            "Permanently saves this label type for this exact article/type number in device_label_rules.json."
                                        });
                                    if learn_btn.clicked() {
                                        action = Some(DevicesTabAction::LearnDevice(idx));
                                    }

                                    let web_btn = icon_button(
                                        ui,
                                        UiIcon::Search,
                                        "Web",
                                    )
                                    .on_hover_text(if de {
                                        "Hersteller + Artikelnummer in Google suchen"
                                    } else {
                                        "Search manufacturer + article number on Google"
                                    });
                                    if web_btn.clicked() {
                                        let url = build_web_search_url(
                                            &dev.manufacturer,
                                            &dev.article_number,
                                            &dev.type_number,
                                        );
                                        open_external_url(ui.ctx(), &url);
                                    }
                                });

                                ui.end_row();
                            }
                        });
                });
        });

    action
}

struct TranslatorModalData<'a> {
    rules_db: &'a mut DeviceLabelRulesDb,
    state: &'a mut DevicesTabState,
    lang: Language,
    action: Option<DevicesTabAction>,
}

/// Renders the "Schild-Übersetzer verwalten" modal dialog for editing `(Hersteller + Gerätegruppe → Schildtyp)`
/// rules and viewing/removing permanently learned article mappings.
pub fn show_label_translator_modal(
    ctx: &Context,
    rules_db: &mut DeviceLabelRulesDb,
    state: &mut DevicesTabState,
    lang: Language,
) -> Option<DevicesTabAction> {
    if !state.translator_modal_open {
        return None;
    }

    let de = matches!(lang, Language::De);
    let mut open = state.translator_modal_open;
    let mut data = TranslatorModalData {
        rules_db,
        state,
        lang,
        action: None,
    };

    show_responsive_modal(
        ctx,
        "device_label_translator_modal",
        UiIcon::Settings,
        if de {
            "Schild-Übersetzer verwalten"
        } else {
            "Manage Label Translator"
        },
        760.0,
        &mut open,
        &mut data,
        |ui, data| {
            let t = tokens(ui);
            let de = matches!(data.lang, Language::De);

            ui.label(
                egui::RichText::new(if de {
                    "Spezifische Hersteller-Regeln (z. B. Siemens + Schütz) haben immer Vorrang vor Universal-Regeln („Alle“). Gelernte Artikelnummern („Merken“) haben höchste Priorität."
                } else {
                    "Specific manufacturer rules (e.g. Siemens + Contactor) always override universal (\"Alle\") rules. Learned exact article numbers have highest priority."
                })
                .size(12.0)
                .color(t.text_secondary),
            );
            ui.add_space(8.0);

            let sub_tabs = [
                (
                    TranslatorModalTab::Rules,
                    UiIcon::Settings,
                    if de { "Übersetzungsregeln" } else { "Mapping Rules" },
                    "",
                ),
                (
                    TranslatorModalTab::Learned,
                    UiIcon::Bookmark,
                    if de { "Gelernte Artikel" } else { "Learned Articles" },
                    "",
                ),
            ];
            segmented_control(ui, &mut data.state.translator_tab, &sub_tabs);
            ui.add_space(10.0);

            match data.state.translator_tab {
                TranslatorModalTab::Rules => {
                    // Add / Update Rule Card
                    section_card(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            egui::RichText::new(if de {
                                "Neue Regel hinzufügen / überschreiben"
                            } else {
                                "Add or update rule"
                            })
                            .size(13.0)
                            .strong()
                            .color(t.text_primary),
                        );
                        ui.add_space(6.0);

                        ui.horizontal_wrapped(|ui| {
                            egui::ComboBox::from_id_salt("translator_draft_mfg")
                                .width(150.0)
                                .selected_text(&data.state.draft_manufacturer)
                                .show_ui(ui, |ui| {
                                    for &m in KEY_MANUFACTURERS {
                                        ui.selectable_value(
                                            &mut data.state.draft_manufacturer,
                                            m.to_string(),
                                            m,
                                        );
                                    }
                                });

                            egui::ComboBox::from_id_salt("translator_draft_group")
                                .width(195.0)
                                .selected_text(&data.state.draft_device_group)
                                .show_ui(ui, |ui| {
                                    for &g in DEVICE_GROUPS {
                                        ui.selectable_value(
                                            &mut data.state.draft_device_group,
                                            g.to_string(),
                                            g,
                                        );
                                    }
                                });

                            ui.add(
                                egui::TextEdit::singleline(&mut data.state.draft_label_type)
                                    .hint_text(if de {
                                        "Schildtyp (z. B. Standard-LS-Schild)"
                                    } else {
                                        "Label type name…"
                                    })
                                    .desired_width(210.0),
                            );

                            // Preset quick-pick for existing label types
                            egui::ComboBox::from_id_salt("translator_draft_preset")
                                .width(28.0)
                                .selected_text("▾")
                                .show_ui(ui, |ui| {
                                    for lt in &data.rules_db.label_types {
                                        if ui.selectable_label(false, lt).clicked() {
                                            data.state.draft_label_type = lt.clone();
                                        }
                                    }
                                });

                            let can_add = !data.state.draft_label_type.trim().is_empty();
                            ui.add_enabled_ui(can_add, |ui| {
                                if primary_icon_button(
                                    ui,
                                    UiIcon::Add,
                                    if de { "Speichern" } else { "Save" },
                                )
                                .clicked()
                                {
                                    data.rules_db.upsert_rule(
                                        &data.state.draft_manufacturer,
                                        &data.state.draft_device_group,
                                        &data.state.draft_label_type,
                                    );
                                    data.state.draft_label_type.clear();
                                    data.action = Some(DevicesTabAction::SaveRulesDb);
                                }
                            });
                        });
                    });

                    ui.add_space(8.0);

                    // Existing rules table
                    let mut remove_idx: Option<usize> = None;
                    let mut modified_inline = false;

                    egui::Grid::new("translator_rules_grid")
                        .num_columns(4)
                        .spacing([10.0, 6.0])
                        .striped(true)
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new(if de { "Hersteller" } else { "Manufacturer" }).strong().size(11.5).color(t.text_secondary));
                            ui.label(egui::RichText::new(if de { "Gerätegruppe" } else { "Device Group" }).strong().size(11.5).color(t.text_secondary));
                            ui.label(egui::RichText::new(if de { "Schildtyp" } else { "Label Type" }).strong().size(11.5).color(t.text_secondary));
                            ui.label(egui::RichText::new("").size(11.5));
                            ui.end_row();

                            for (idx, rule) in data.rules_db.rules.iter_mut().enumerate() {
                                let is_wildcard =
                                    rule.manufacturer.eq_ignore_ascii_case(WILDCARD_MANUFACTURER);
                                if is_wildcard {
                                    pill_badge(ui, &rule.manufacturer, t.text_secondary, t.bg_recessed);
                                } else {
                                    pill_badge(ui, &rule.manufacturer, t.accent_text, t.accent_soft);
                                }

                                ui.label(
                                    egui::RichText::new(&rule.device_group)
                                        .size(12.0)
                                        .color(t.text_primary),
                                );

                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut rule.label_type)
                                            .desired_width(250.0),
                                    )
                                    .changed()
                                {
                                    modified_inline = true;
                                }

                                if icon_only_button(ui, UiIcon::Delete, false, tr::delete(data.lang))
                                    .clicked()
                                {
                                    remove_idx = Some(idx);
                                }
                                ui.end_row();
                            }
                        });

                    if let Some(idx) = remove_idx {
                        data.rules_db.remove_rule(idx);
                        data.action = Some(DevicesTabAction::SaveRulesDb);
                    } else if modified_inline {
                        data.rules_db.sync_label_types();
                        data.action = Some(DevicesTabAction::SaveRulesDb);
                    }
                }
                TranslatorModalTab::Learned => {
                    if data.rules_db.learned.is_empty() {
                        recessed_card(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                egui::RichText::new(if de {
                                    "Noch keine Artikel per „Merken“ gespeichert. Klicke in der Geräte-BMK-Tabelle bei einem Artikel auf „Merken“, um ihn dauerhaft zu hinterlegen."
                                } else {
                                    "No articles learned yet. Click \"Learn\" on any row in the Device Tags table to permanently remember its label type."
                                })
                                .size(12.5)
                                .color(t.text_secondary),
                            );
                        });
                    } else {
                        let mut remove_idx: Option<usize> = None;
                        egui::Grid::new("translator_learned_grid")
                            .num_columns(5)
                            .spacing([10.0, 6.0])
                            .striped(true)
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new(if de { "Artikel / Typ" } else { "Article / Type" }).strong().size(11.5).color(t.text_secondary));
                                ui.label(egui::RichText::new(if de { "Hersteller" } else { "Vendor" }).strong().size(11.5).color(t.text_secondary));
                                ui.label(egui::RichText::new(if de { "Gerätegruppe" } else { "Group" }).strong().size(11.5).color(t.text_secondary));
                                ui.label(egui::RichText::new(if de { "Schildtyp" } else { "Label Type" }).strong().size(11.5).color(t.text_secondary));
                                ui.label("");
                                ui.end_row();

                                for (idx, item) in data.rules_db.learned.iter().enumerate() {
                                    ui.label(egui::RichText::new(&item.display_article).monospace().size(12.0));
                                    ui.label(egui::RichText::new(&item.manufacturer).size(12.0));
                                    ui.label(egui::RichText::new(&item.device_group).size(12.0));
                                    ui.label(egui::RichText::new(&item.label_type).strong().size(12.0).color(t.accent_text));
                                    if icon_only_button(ui, UiIcon::Delete, false, tr::delete(data.lang))
                                        .clicked()
                                    {
                                        remove_idx = Some(idx);
                                    }
                                    ui.end_row();
                                }
                            });
                        if let Some(idx) = remove_idx {
                            data.rules_db.remove_learned(idx);
                            data.action = Some(DevicesTabAction::SaveRulesDb);
                        }
                    }
                }
            }
        },
        |ui, data, close_requested| {
            let de = matches!(data.lang, Language::De);
            if danger_icon_button(
                ui,
                UiIcon::RefreshCheck,
                if de {
                    "Standardregeln wiederherstellen"
                } else {
                    "Reset defaults"
                },
            )
            .clicked()
            {
                data.action = Some(DevicesTabAction::ResetRulesDb);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary_icon_button(ui, UiIcon::Check, tr::close(data.lang)).clicked() {
                    *close_requested = true;
                }
            });
        },
    );

    let emitted = data.action;
    state.translator_modal_open = open;
    emitted
}
