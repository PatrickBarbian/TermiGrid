pub mod classifier;
pub mod rules_db;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::devices::classifier::{
    canonicalize_manufacturer, classify_device, classify_group_by_keywords, extract_iec_bmk_letter,
    ClassificationSource,
};
use crate::devices::rules_db::{DeviceLabelRulesDb, ResolvedLabelMatch};
use crate::import::pdf_parser::RawBomRow;
use crate::import::rules::CompiledImportRules;

/// A single deduplicated non-terminal device extracted from a BOM for device labeling (`Geräte-BMK`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceEntry {
    /// Full normalized BMK (e.g., `=NSV+A01-6S1`), editable by the user.
    pub bmk: String,
    /// Canonicalized manufacturer name (e.g., `Siemens`, `ABB`, `Eaton`).
    pub manufacturer: String,
    /// Primary component article number.
    pub article_number: String,
    /// Primary component type number (e.g., `S201-B16`, `3RT2015-1BB41`).
    pub type_number: String,
    /// Primary component description text.
    pub description: String,
    /// Classified device group (`Gerätegruppe`).
    pub device_group: String,
    /// Resolved label/marker type (`Schildtyp`); empty string means unmapped / unknown.
    pub label_type: String,
    /// Whether this device should be included in the Excel labeling export.
    #[serde(default = "default_true")]
    pub include_in_export: bool,
    /// Number of accessory BOM rows merged into this device entry.
    #[serde(default)]
    pub accessory_count: usize,
    /// True if the BMK denotes a cable/wire (`-W...`).
    #[serde(default)]
    pub is_cable: bool,
    /// How the current classification/label mapping was derived.
    #[serde(default)]
    pub source: ClassificationSource,
}

fn default_true() -> bool {
    true
}

impl DeviceEntry {
    /// Returns the short BMK without `=Anlage` / `+Ort` prefixes (e.g. `=NSV+A01-6S1` -> `-6S1`).
    pub fn short_bmk(&self) -> String {
        let norm = CompiledImportRules::normalize_bmk(&self.bmk);
        short_bmk(&norm)
    }

    /// Returns the cleaned display BMK according to `use_short_bmk`.
    pub fn export_bmk(&self, use_short_bmk: bool) -> String {
        let norm = CompiledImportRules::normalize_bmk(&self.bmk);
        if use_short_bmk {
            short_bmk(&norm)
        } else {
            norm
        }
    }

    /// Returns true if no `Schildtyp` is currently assigned.
    pub fn is_unmapped(&self) -> bool {
        self.label_type.trim().is_empty()
    }

    /// Returns the primary display text (`Type — Description`) for the "Hauptgerät" column.
    pub fn primary_display(&self) -> String {
        let typ = self.type_number.trim();
        let desc = self.description.trim();
        let art = self.article_number.trim();
        match (typ.is_empty(), desc.is_empty()) {
            (false, false) => format!("{typ} — {desc}"),
            (false, true) => typ.to_string(),
            (true, false) => {
                if !art.is_empty() {
                    format!("{art} — {desc}")
                } else {
                    desc.to_string()
                }
            }
            (true, true) => art.to_string(),
        }
    }

    /// Returns the type number for export, falling back to article number if type is blank.
    pub fn export_type_number(&self) -> &str {
        let t = self.type_number.trim();
        if !t.is_empty() {
            t
        } else {
            self.article_number.trim()
        }
    }

    /// Re-resolves `label_type` from `db` based on current `manufacturer`, `device_group`, and article/type.
    pub fn refresh_label_from_db(&mut self, db: &DeviceLabelRulesDb) {
        let resolved = db.resolve(
            &self.manufacturer,
            &self.device_group,
            &self.article_number,
            &self.type_number,
        );
        match resolved {
            ResolvedLabelMatch::Learned {
                label_type,
                device_group,
            } => {
                self.label_type = label_type;
                if let Some(g) = device_group {
                    self.device_group = g;
                }
                self.source = ClassificationSource::Learned;
            }
            ResolvedLabelMatch::SpecificRule(lt) | ResolvedLabelMatch::WildcardRule(lt) => {
                self.label_type = lt;
            }
            ResolvedLabelMatch::Unmapped => {
                self.label_type.clear();
            }
        }
    }
}

/// Strips `=Anlage` and `+Ort` structural prefixes from an IEC 81346 BMK,
/// returning the product designation starting at `-` (e.g. `=NSV+A01-6S1` -> `-6S1`).
pub fn short_bmk(full_bmk: &str) -> String {
    let trimmed = full_bmk.trim();
    if (trimmed.starts_with('=') || trimmed.starts_with('+'))
        && let Some(dash_idx) = trimmed.find('-')
    {
        return trimmed[dash_idx..].to_string();
    }
    trimmed.to_string()
}

/// Returns true if the BMK represents a cable/wire (IEC 81346 letter `W`, e.g., `-W1`, `=NSV+A01-W10`, `-2W3`).
pub fn is_cable_bmk(bmk: &str) -> bool {
    extract_iec_bmk_letter(bmk) == Some('W')
}

/// Builds a quick Google search URL for checking unknown components in one click.
pub fn build_web_search_url(manufacturer: &str, article_number: &str, type_number: &str) -> String {
    let (_, clean_art) = CompiledImportRules::split_article_prefix(article_number);
    let primary_code = if !clean_art.trim().is_empty() {
        clean_art.trim()
    } else if !type_number.trim().is_empty() {
        type_number.trim()
    } else {
        article_number.trim()
    };

    let mfg = manufacturer.trim();
    let query = if !mfg.is_empty()
        && !mfg.eq_ignore_ascii_case("Sonstige")
        && !mfg.eq_ignore_ascii_case("Unbekannt")
    {
        format!("{mfg} {primary_code}")
    } else {
        primary_code.to_string()
    };

    format!(
        "https://www.google.com/search?q={}",
        percent_encode_query(&query)
    )
}

fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}

/// Accessory keywords and series prefixes that strongly indicate a secondary/accessory BOM row
/// rather than the primary device body.
const ACCESSORY_KEYWORDS: &[&str] = &[
    "hilfsschalter",
    "hilfskontakt",
    "kontaktelement",
    "befestigungsadapter",
    "schildträger",
    "schildtraeger",
    "einlegeschild",
    "bezeichnungsschild",
    "beschriftungsschild",
    "led-element",
    "led element",
    "leuchtelement",
    "zubehör",
    "zubehoer",
    "varistor",
    "entstörglied",
    "entstoerglied",
    "überspannungsschutzbaustein",
    "sicherungseinsatz",
    "schmelzeinsatz",
    "hilfsblock",
    "arbeitsstromauslöser",
    "unterspannungsauslöser",
    "klemmenabdeckung",
    "abdeckkappe",
    "phasenschiene",
    "sammelschiene",
    "haltebügel",
    "haltebuegel",
    "steckfassung",
    "relaissockel",
    "sockel",
    // Well-known accessory series codes
    "s2c-",
    "ca4-",
    "3rh29",
    "3rt29",
    "3rv29",
    "m22-k",
    "m22-led",
    "m22-a",
    "zb4bz",
    "zb5az",
    "zbv",
];

fn is_accessory_row(row: &RawBomRow) -> bool {
    let hay = format!("{} {} {}", row.description, row.type_number, row.article_number).to_lowercase();
    ACCESSORY_KEYWORDS.iter().any(|kw| hay.contains(kw))
}

/// Scores a raw BOM row to pick the single "Primary Component" inside a multi-row BMK group.
/// Higher score = stronger primary component candidate.
fn primary_component_score(row: &RawBomRow, db: &DeviceLabelRulesDb) -> i32 {
    let mut score = 0i32;

    if is_accessory_row(row) {
        score -= 100;
    }

    // Priority 1 learned article/type is a strong signal for primary device
    if db.find_learned(&row.article_number, &row.type_number).is_some() {
        score += 60;
    }

    // Priority 2 keyword/series match (MCB, Contactor, Push Button body, PSU, etc.)
    if classify_group_by_keywords(&row.type_number, &row.description, &row.article_number).is_some()
    {
        score += 40;
    }

    if !row.type_number.trim().is_empty() {
        score += 10;
    }
    if !row.article_number.trim().is_empty() {
        score += 8;
    }
    if !row.description.trim().is_empty() {
        score += 5;
    }
    if !row.supplier.trim().is_empty() {
        score += 4;
    }

    score
}

/// Groups all non-terminal BOM rows by exact normalized full BMK, deduplicates accessories
/// by selecting the best Primary Component per BMK, and classifies every device offline.
pub fn extract_devices_from_bom_rows(
    non_terminal_rows: &[RawBomRow],
    db: &DeviceLabelRulesDb,
) -> Vec<DeviceEntry> {
    let mut bmk_order: Vec<String> = Vec::new();
    let mut grouped: HashMap<String, Vec<&RawBomRow>> = HashMap::new();

    for row in non_terminal_rows {
        let norm_bmk = CompiledImportRules::normalize_bmk(&row.bmk);
        if norm_bmk.is_empty() {
            continue;
        }
        grouped
            .entry(norm_bmk.clone())
            .or_insert_with(|| {
                bmk_order.push(norm_bmk);
                Vec::new()
            })
            .push(row);
    }

    let mut devices = Vec::with_capacity(bmk_order.len());
    for bmk in bmk_order {
        let Some(rows) = grouped.remove(&bmk) else {
            continue;
        };
        if rows.is_empty() {
            continue;
        }

        // Select the Primary Component (highest score; ties preserve earliest BOM row)
        let mut best_idx = 0usize;
        let mut best_score = primary_component_score(rows[0], db);
        for (idx, r) in rows.iter().enumerate().skip(1) {
            let s = primary_component_score(r, db);
            if s > best_score {
                best_score = s;
                best_idx = idx;
            }
        }

        let primary = rows[best_idx];
        let accessory_count = rows.len().saturating_sub(1);

        // Determine manufacturer from primary row, falling back to sibling rows if primary lacks one
        let mut manufacturer = canonicalize_manufacturer(
            &primary.supplier,
            &primary.article_number,
            &primary.type_number,
            &primary.description,
        );
        if manufacturer == "Sonstige" {
            for r in &rows {
                let candidate = canonicalize_manufacturer(
                    &r.supplier,
                    &r.article_number,
                    &r.type_number,
                    &r.description,
                );
                if candidate != "Sonstige" {
                    manufacturer = candidate;
                    break;
                }
            }
        }

        let (device_group, label_type, source) = classify_device(
            &bmk,
            &manufacturer,
            &primary.article_number,
            &primary.type_number,
            &primary.description,
            db,
        );

        let is_cable = is_cable_bmk(&bmk);

        devices.push(DeviceEntry {
            bmk,
            manufacturer,
            article_number: primary.article_number.trim().to_string(),
            type_number: primary.type_number.trim().to_string(),
            description: primary.description.trim().to_string(),
            device_group,
            label_type,
            include_in_export: !is_cable,
            accessory_count,
            is_cable,
            source,
        });
    }

    devices
}

/// Re-classifies and updates label mappings across a slice of devices after rules change.
/// Preserves manual user overrides when `only_reapply_rules` is true (updating only label types
/// from the Translator DB while keeping manual group selections).
pub fn reapply_rules_to_devices(
    devices: &mut [DeviceEntry],
    db: &DeviceLabelRulesDb,
    reclassify_groups: bool,
) {
    for dev in devices.iter_mut() {
        if reclassify_groups && dev.source != ClassificationSource::Manual {
            let (grp, lbl, src) = classify_device(
                &dev.bmk,
                &dev.manufacturer,
                &dev.article_number,
                &dev.type_number,
                &dev.description,
                db,
            );
            dev.device_group = grp;
            dev.label_type = lbl;
            dev.source = src;
        } else {
            dev.refresh_label_from_db(db);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::rules_db::{DeviceLabelRulesDb, WILDCARD_MANUFACTURER};

    fn bom_row(
        bmk: &str,
        qty: usize,
        desc: &str,
        typ: &str,
        sup: &str,
        art: &str,
    ) -> RawBomRow {
        RawBomRow {
            page: 1,
            bmk: bmk.to_string(),
            quantity: qty,
            description: desc.to_string(),
            type_number: typ.to_string(),
            supplier: sup.to_string(),
            article_number: art.to_string(),
        }
    }

    #[test]
    fn deduplicates_multi_row_devices_with_accessories_and_picks_primary_component() {
        let db = DeviceLabelRulesDb::with_defaults();

        let rows = vec![
            // 1. Push button =NSV+A01-6S1 with 5 rows where accessories appear BEFORE the primary button!
            bom_row("=NSV+A01-6S1", 1, "Befestigungsadapter 3-fach", "M22-A", "ETN", "ETN.216374"),
            bom_row("=NSV+A01-6S1", 2, "Kontaktelement 1S", "M22-K10", "ETN", "ETN.216376"),
            bom_row("=NSV+A01-6S1", 1, "LED-Element weiß 24V", "M22-LED-W", "ETN", "ETN.216557"),
            bom_row("=NSV+A01-6S1", 1, "Drucktaste flach grün", "M22-D-G", "ETN", "ETN.216594"),
            bom_row("=NSV+A01-6S1", 1, "Schildträger + Einlegeschild", "M22S-ST-X", "ETN", "ETN.216392"),
            // 2. MCB with auxiliary contact S2C-S/H6R
            bom_row("=NSV+A01-F1", 1, "Hilfsschalter 1S+1Ö", "S2C-S/H6R", "ABB", "ABB.2CDS200922R0001"),
            bom_row("=NSV+A01-F1", 1, "Leitungsschutzschalter B16", "S201-B16", "ABB", "ABB.2CDS251001R0165"),
            // 3. Contactor with aux block CA4-22N + Varistor
            bom_row("=NSV+A01-K1", 1, "Leistungsschütz 3-polig", "AF09-30-10-13", "ABB", "ABB.1SBL137001R1310"),
            bom_row("=NSV+A01-K1", 1, "Hilfsschalterblock 2S+2Ö", "CA4-22N", "ABB", "ABB.1SBN010140R1022"),
            bom_row("=NSV+A01-K1", 1, "Varistor Entstörglied", "RV5/250", "ABB", "ABB.1SBN050010R1002"),
            // 4. Cable -W1 (marked as cable and excluded from export by default)
            bom_row("=NSV+A01-W1", 1, "Steuerleitung ÖLFLEX", "ÖLFLEX 110", "LAPP", "LAPP.1119305"),
        ];

        let devices = extract_devices_from_bom_rows(&rows, &db);
        assert_eq!(devices.len(), 4, "must output exactly one entry per unique BMK");

        // =NSV+A01-6S1: picked M22-D-G as primary component, 4 accessories merged
        let s1 = &devices[0];
        assert_eq!(s1.bmk, "=NSV+A01-6S1");
        assert_eq!(s1.short_bmk(), "-6S1");
        assert_eq!(s1.type_number, "M22-D-G");
        assert_eq!(s1.manufacturer, "Eaton");
        assert_eq!(s1.accessory_count, 4);
        assert_eq!(s1.device_group, "Befehls- & Meldegeräte");
        assert_eq!(s1.label_type, "Befehlsgerät-Schild 27×12,5 mm");
        assert!(s1.include_in_export);

        // =NSV+A01-F1: picked S201-B16 over S2C-S/H6R even though S2C-S/H6R came first!
        let f1 = &devices[1];
        assert_eq!(f1.bmk, "=NSV+A01-F1");
        assert_eq!(f1.type_number, "S201-B16");
        assert_eq!(f1.manufacturer, "ABB");
        assert_eq!(f1.accessory_count, 1);
        assert_eq!(f1.device_group, "LS / FI-Schalter");
        assert_eq!(f1.label_type, "Standard-LS-Schild (17,5 mm)");

        // =NSV+A01-K1: picked AF09-30-10-13 over CA4-22N and Varistor
        let k1 = &devices[2];
        assert_eq!(k1.bmk, "=NSV+A01-K1");
        assert_eq!(k1.type_number, "AF09-30-10-13");
        assert_eq!(k1.manufacturer, "ABB");
        assert_eq!(k1.accessory_count, 2);
        assert_eq!(k1.device_group, "Schütz / Hilfsschütz");
        assert_eq!(k1.label_type, "Geräteschild 20×8 mm (Standard)");

        // =NSV+A01-W1: detected as cable, excluded from export by default
        let w1 = &devices[3];
        assert_eq!(w1.bmk, "=NSV+A01-W1");
        assert!(w1.is_cable);
        assert!(!w1.include_in_export);
    }

    #[test]
    fn rule_priority_specific_manufacturer_overrides_wildcard_and_learned_overrides_all() {
        let mut db = DeviceLabelRulesDb::with_defaults();

        // Wildcard rule exists for Alle + Schütz / Hilfsschütz -> Geräteschild 20×8 mm (Standard)
        // Specific rule exists for Siemens + Schütz / Hilfsschütz -> Siemens-Standardschild (3RT/3RH)
        let siemens_res = db.resolve("Siemens", "Schütz / Hilfsschütz", "3RT2015-1BB41", "3RT2015-1BB41");
        assert_eq!(
            siemens_res,
            ResolvedLabelMatch::SpecificRule("Siemens-Standardschild (3RT/3RH)".to_string())
        );

        let abb_res = db.resolve("ABB", "Schütz / Hilfsschütz", "1SBL137001R1310", "AF09-30-10");
        assert_eq!(
            abb_res,
            ResolvedLabelMatch::WildcardRule("Geräteschild 20×8 mm (Standard)".to_string())
        );

        // Universal MCB label works identically across Hager, Siemens, ABB, Eaton, Schrack, Schneider
        for mfg in ["Hager", "Siemens", "ABB", "Eaton", "Schrack", "Schneider Electric"] {
            let r = db.resolve(mfg, "LS / FI-Schalter", "", "");
            assert_eq!(
                r,
                ResolvedLabelMatch::WildcardRule("Standard-LS-Schild (17,5 mm)".to_string()),
                "universal MCB rule failed for {mfg}"
            );
        }

        // Adding a specific ABB override beats the Alle wildcard immediately
        db.upsert_rule("ABB", "LS / FI-Schalter", "ABB-Spezialschild");
        assert_eq!(
            db.resolve("ABB", "LS / FI-Schalter", "", ""),
            ResolvedLabelMatch::SpecificRule("ABB-Spezialschild".to_string())
        );
        // Hager still gets the Alle wildcard
        assert_eq!(
            db.resolve("Hager", "LS / FI-Schalter", "", ""),
            ResolvedLabelMatch::WildcardRule("Standard-LS-Schild (17,5 mm)".to_string())
        );

        // Priority 1: Learned exact article match overrides even a specific manufacturer rule!
        let stored = db.learn_device(
            "SIE.3RT2015-1BB41",
            "3RT2015-1BB41",
            "Siemens",
            "Schütz / Hilfsschütz",
            "Sonderschild-Laser-27x12",
        );
        assert_eq!(stored.as_deref(), Some("3RT2015-1BB41"));

        let learned_res = db.resolve(
            "Siemens",
            "Schütz / Hilfsschütz",
            "SIE.3RT2015-1BB41",
            "3RT2015-1BB41",
        );
        assert_eq!(
            learned_res,
            ResolvedLabelMatch::Learned {
                label_type: "Sonderschild-Laser-27x12".to_string(),
                device_group: Some("Schütz / Hilfsschütz".to_string()),
            }
        );

        // Verify JSON persistence round-trip
        let tmp_path = std::env::temp_dir().join(format!(
            "termigrid_device_label_rules_test_{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&tmp_path);
        db.save_to_path(&tmp_path).expect("save rules db");
        let loaded = DeviceLabelRulesDb::load_from_path(&tmp_path).expect("load rules db");
        assert_eq!(loaded, db);
        let _ = std::fs::remove_file(&tmp_path);

        // Ensure wildcard constant matches expected string
        assert_eq!(WILDCARD_MANUFACTURER, "Alle");
    }

    #[test]
    fn iec_81346_bmk_letter_fallback_and_short_bmk_work() {
        let db = DeviceLabelRulesDb::with_defaults();

        // Unknown article/description -> falls back to IEC 81346 BMK letter (-12T1 -> T -> Wandler / Trafo)
        let rows = vec![
            bom_row("=NSV+A01-12T1", 1, "Messgerät X", "XYZ-99", "CustomCo", "99999"),
            bom_row("=NSV+A01-5H2", 1, "Anzeige", "IND-1", "CustomCo", "88888"),
            bom_row("=NSV+A01-9Z1", 1, "Sonderbauteil", "Z-100", "CustomCo", "77777"),
        ];
        let devices = extract_devices_from_bom_rows(&rows, &db);
        assert_eq!(devices.len(), 3);

        assert_eq!(devices[0].short_bmk(), "-12T1");
        assert_eq!(devices[0].device_group, "Wandler / Trafo");
        assert_eq!(devices[0].source, ClassificationSource::IecFallback);
        assert_eq!(devices[0].label_type, "Geräteschild 27×18 mm (Groß)");

        assert_eq!(devices[1].short_bmk(), "-5H2");
        assert_eq!(devices[1].device_group, "Meldegerät");
        assert_eq!(devices[1].source, ClassificationSource::IecFallback);
        assert_eq!(devices[1].label_type, "Befehlsgerät-Schild 27×12,5 mm");

        // -9Z1 has no keyword and no mapped IEC letter -> Sonstiges + Unmapped!
        assert_eq!(devices[2].short_bmk(), "-9Z1");
        assert_eq!(devices[2].device_group, "Sonstiges");
        assert_eq!(devices[2].source, ClassificationSource::Unknown);
        assert!(devices[2].is_unmapped());
    }

    #[test]
    fn mixed_eplan_csv_and_pdf_bom_separates_terminals_from_devices() {
        use crate::catalog::TerminalCatalog;
        use crate::eplan::{parse_eplan_bom_rows_str, parse_eplan_csv_str, EplanConfig};
        use crate::import::plan_from_bom_rows;

        let catalog = TerminalCatalog::load_embedded();
        let cfg = EplanConfig::default();
        let db = DeviceLabelRulesDb::with_defaults();

        let csv = "\u{feff}BMK;Klemmennummer;Etage;Artikelnummer;Typnummer;Menge;Bezeichnung;Hersteller\n\
                   =NSV+A01-X1;1;1;PXC.3209510;PT 2,5;4;Durchgangsklemme;PXC\n\
                   =NSV+A01-Q1;;;SIE.3RT2015-1BB41;3RT2015-1BB41;1;Leistungsschütz 3kW;SIE\n\
                   =NSV+A01-Q1;;;SIE.3RH2911-1HA22;3RH2911-1HA22;1;Hilfsschalterblock 2S+2Ö;SIE\n\
                   =NSV+A01-F2;;;HAG.MBS116;MBS116;1;Leitungsschutzschalter B16;HAG\n\
                   =NSV+A01-G1;;;PXC.2902991;UNO2-PS/1AC/24DC/90W;1;Stromversorgung 24V;PXC\n";

        // 1. Direct EPLAN CSV importer separates terminal strip -X1 from non-terminal devices
        let report = parse_eplan_csv_str(csv, &catalog, &cfg).expect("parse mixed EPLAN CSV");
        assert_eq!(report.strips.len(), 1);
        assert_eq!(report.strips[0].name, "=NSV+A01-X1");
        let devices_from_report = extract_devices_from_bom_rows(&report.non_terminal_rows, &db);
        assert_eq!(devices_from_report.len(), 3);
        assert_eq!(devices_from_report[0].bmk, "=NSV+A01-Q1");
        assert_eq!(devices_from_report[0].manufacturer, "Siemens");
        assert_eq!(devices_from_report[0].accessory_count, 1);
        assert_eq!(devices_from_report[0].label_type, "Siemens-Standardschild (3RT/3RH)");
        assert_eq!(devices_from_report[1].bmk, "=NSV+A01-F2");
        assert_eq!(devices_from_report[1].manufacturer, "Hager");
        assert_eq!(devices_from_report[1].label_type, "Standard-LS-Schild (17,5 mm)");
        assert_eq!(devices_from_report[2].bmk, "=NSV+A01-G1");
        assert_eq!(devices_from_report[2].manufacturer, "Phoenix Contact");
        assert_eq!(devices_from_report[2].device_group, "Netzteil / Stromversorgung");

        // 2. Unified plan_from_bom_rows path (used by PDF BOM & Geräte-BMK CSV loader) gives identical result
        let raw_rows = parse_eplan_bom_rows_str(csv, &cfg).expect("parse raw BOM CSV");
        let plan = plan_from_bom_rows(&raw_rows, &catalog);
        assert_eq!(plan.strips.len(), 1);
        let devices_from_plan = extract_devices_from_bom_rows(&plan.non_terminal_raw_rows, &db);
        assert_eq!(devices_from_plan, devices_from_report);
    }
}
