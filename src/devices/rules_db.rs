use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::eplan::config::normalize_article_key;
use crate::model::library::default_library_path;

/// Universal wildcard manufacturer name matching any manufacturer when no specific rule exists.
pub const WILDCARD_MANUFACTURER: &str = "Alle";

/// Key manufacturers supported in the Label Translator rule editor.
pub const KEY_MANUFACTURERS: &[&str] = &[
    WILDCARD_MANUFACTURER,
    "Siemens",
    "ABB",
    "Hager",
    "Eaton",
    "Schneider Electric",
    "Schrack",
    "Phoenix Contact",
    "Rittal",
    "Sonstige",
];

/// Standard device groups used by the offline classification engine and UI dropdowns.
pub const DEVICE_GROUPS: &[&str] = &[
    "LS / FI-Schalter",
    "Schütz / Hilfsschütz",
    "Motorschutzschalter",
    "Relais / Koppelrelais",
    "Befehls- & Meldegeräte",
    "Netzteil / Stromversorgung",
    "Lasttrennschalter / NH-Trenner",
    "Sicherung / LS",
    "Schütz / Relais",
    "Schaltgerät",
    "Befehlsgerät",
    "Meldegerät",
    "Wandler / Trafo",
    "Sonstiges",
];

/// Maps a `(manufacturer, device_group)` pair to a company label/marker type (`Schildtyp`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelMappingRule {
    pub manufacturer: String,
    pub device_group: String,
    pub label_type: String,
}

/// Exact learned article/type mapping saved permanently when the user clicks "Merken".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearnedDeviceMapping {
    /// Normalized alphanumeric lookup key (lowercase).
    pub article_or_type_key: String,
    /// Human-readable article or type designation shown in the Translator UI.
    pub display_article: String,
    #[serde(default)]
    pub manufacturer: String,
    #[serde(default)]
    pub device_group: String,
    pub label_type: String,
}

/// Result of resolving a label type through the Translator priority chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedLabelMatch {
    /// Exact learned article/type match (Priority 1).
    Learned {
        label_type: String,
        device_group: Option<String>,
    },
    /// Specific manufacturer + device group rule (overrides wildcard).
    SpecificRule(String),
    /// Universal `"Alle"` wildcard + device group rule.
    WildcardRule(String),
    /// No matching rule found (highlighted as unknown in UI).
    Unmapped,
}

impl ResolvedLabelMatch {
    pub fn label_type(&self) -> Option<&str> {
        match self {
            Self::Learned { label_type, .. }
            | Self::SpecificRule(label_type)
            | Self::WildcardRule(label_type) => Some(label_type.as_str()),
            Self::Unmapped => None,
        }
    }
}

/// Persistent local "Schild-Übersetzer" database stored as `device_label_rules.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceLabelRulesDb {
    pub format_version: u32,
    pub label_types: Vec<String>,
    pub rules: Vec<LabelMappingRule>,
    pub learned: Vec<LearnedDeviceMapping>,
}

impl Default for DeviceLabelRulesDb {
    fn default() -> Self {
        Self::with_defaults()
    }
}

/// Resolves the persistent cross-platform path for `device_label_rules.json`.
pub fn default_device_label_rules_path() -> PathBuf {
    default_library_path().with_file_name("device_label_rules.json")
}

impl DeviceLabelRulesDb {
    /// Creates a pre-populated Translator database with practical Schaltschrankbau defaults.
    pub fn with_defaults() -> Self {
        let label_types = vec![
            "Standard-LS-Schild (17,5 mm)".to_string(),
            "Siemens-Standardschild (3RT/3RH)".to_string(),
            "Siemens-Standardschild (3RV)".to_string(),
            "Geräteschild 20×8 mm (Standard)".to_string(),
            "Koppelrelais-Schild 15×5 mm".to_string(),
            "Befehlsgerät-Schild 27×12,5 mm".to_string(),
            "Geräteschild 27×18 mm (Groß)".to_string(),
            "Klebeschild 27×8 mm".to_string(),
        ];

        let rules = vec![
            // Specific manufacturer overrides (take precedence over "Alle" wildcard)
            LabelMappingRule {
                manufacturer: "Siemens".to_string(),
                device_group: "Schütz / Hilfsschütz".to_string(),
                label_type: "Siemens-Standardschild (3RT/3RH)".to_string(),
            },
            LabelMappingRule {
                manufacturer: "Siemens".to_string(),
                device_group: "Motorschutzschalter".to_string(),
                label_type: "Siemens-Standardschild (3RV)".to_string(),
            },
            // Universal ("Alle") defaults across Hager/Siemens/ABB/Eaton/Schrack/Schneider
            LabelMappingRule {
                manufacturer: WILDCARD_MANUFACTURER.to_string(),
                device_group: "LS / FI-Schalter".to_string(),
                label_type: "Standard-LS-Schild (17,5 mm)".to_string(),
            },
            LabelMappingRule {
                manufacturer: WILDCARD_MANUFACTURER.to_string(),
                device_group: "Sicherung / LS".to_string(),
                label_type: "Standard-LS-Schild (17,5 mm)".to_string(),
            },
            LabelMappingRule {
                manufacturer: WILDCARD_MANUFACTURER.to_string(),
                device_group: "Schütz / Hilfsschütz".to_string(),
                label_type: "Geräteschild 20×8 mm (Standard)".to_string(),
            },
            LabelMappingRule {
                manufacturer: WILDCARD_MANUFACTURER.to_string(),
                device_group: "Schütz / Relais".to_string(),
                label_type: "Geräteschild 20×8 mm (Standard)".to_string(),
            },
            LabelMappingRule {
                manufacturer: WILDCARD_MANUFACTURER.to_string(),
                device_group: "Motorschutzschalter".to_string(),
                label_type: "Geräteschild 20×8 mm (Standard)".to_string(),
            },
            LabelMappingRule {
                manufacturer: WILDCARD_MANUFACTURER.to_string(),
                device_group: "Relais / Koppelrelais".to_string(),
                label_type: "Koppelrelais-Schild 15×5 mm".to_string(),
            },
            LabelMappingRule {
                manufacturer: WILDCARD_MANUFACTURER.to_string(),
                device_group: "Befehls- & Meldegeräte".to_string(),
                label_type: "Befehlsgerät-Schild 27×12,5 mm".to_string(),
            },
            LabelMappingRule {
                manufacturer: WILDCARD_MANUFACTURER.to_string(),
                device_group: "Befehlsgerät".to_string(),
                label_type: "Befehlsgerät-Schild 27×12,5 mm".to_string(),
            },
            LabelMappingRule {
                manufacturer: WILDCARD_MANUFACTURER.to_string(),
                device_group: "Meldegerät".to_string(),
                label_type: "Befehlsgerät-Schild 27×12,5 mm".to_string(),
            },
            LabelMappingRule {
                manufacturer: WILDCARD_MANUFACTURER.to_string(),
                device_group: "Netzteil / Stromversorgung".to_string(),
                label_type: "Geräteschild 27×18 mm (Groß)".to_string(),
            },
            LabelMappingRule {
                manufacturer: WILDCARD_MANUFACTURER.to_string(),
                device_group: "Lasttrennschalter / NH-Trenner".to_string(),
                label_type: "Geräteschild 27×18 mm (Groß)".to_string(),
            },
            LabelMappingRule {
                manufacturer: WILDCARD_MANUFACTURER.to_string(),
                device_group: "Wandler / Trafo".to_string(),
                label_type: "Geräteschild 27×18 mm (Groß)".to_string(),
            },
        ];

        Self {
            format_version: 1,
            label_types,
            rules,
            learned: Vec::new(),
        }
    }

    /// Loads `device_label_rules.json` from the OS app data directory, creating defaults if missing.
    pub fn load_default() -> Self {
        let path = default_device_label_rules_path();
        match Self::load_from_path(&path) {
            Ok(db) => db,
            Err(_) => {
                let defaults = Self::with_defaults();
                let _ = defaults.save_to_path(&path);
                defaults
            }
        }
    }

    /// Saves `device_label_rules.json` to the OS app data directory.
    pub fn save_default(&self) -> Result<PathBuf, String> {
        let path = default_device_label_rules_path();
        self.save_to_path(&path)?;
        Ok(path)
    }

    /// Loads a `DeviceLabelRulesDb` from an explicit JSON file path.
    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut db: Self = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        db.sync_label_types();
        Ok(db)
    }

    /// Writes `DeviceLabelRulesDb` as pretty JSON to `path`, creating parent directories as needed.
    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut copy = self.clone();
        copy.sync_label_types();
        let json = serde_json::to_string_pretty(&copy).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }

    /// Ensures every label type referenced by any rule or learned entry is listed in `label_types`.
    pub fn sync_label_types(&mut self) {
        let mut add_if_missing = |lt: &str| {
            let trimmed = lt.trim();
            if !trimmed.is_empty()
                && !self
                    .label_types
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(trimmed))
            {
                self.label_types.push(trimmed.to_string());
            }
        };
        let rule_types: Vec<String> = self.rules.iter().map(|r| r.label_type.clone()).collect();
        let learned_types: Vec<String> = self.learned.iter().map(|l| l.label_type.clone()).collect();
        for lt in rule_types {
            add_if_missing(&lt);
        }
        for lt in learned_types {
            add_if_missing(&lt);
        }
    }

    /// Checks Priority 1 exact learned matches against article number (raw & stripped) and type number.
    pub fn find_learned(&self, article_number: &str, type_number: &str) -> Option<&LearnedDeviceMapping> {
        let mut keys = Vec::with_capacity(3);
        let art_raw = normalize_article_key(article_number);
        if !art_raw.is_empty() {
            keys.push(art_raw);
        }
        let (_, stripped_art) = crate::import::rules::CompiledImportRules::split_article_prefix(article_number);
        let art_stripped = normalize_article_key(&stripped_art);
        if !art_stripped.is_empty() && !keys.contains(&art_stripped) {
            keys.push(art_stripped);
        }
        let type_key = normalize_article_key(type_number);
        if !type_key.is_empty() && !keys.contains(&type_key) {
            keys.push(type_key);
        }

        if keys.is_empty() {
            return None;
        }

        self.learned
            .iter()
            .find(|entry| keys.iter().any(|k| k == &entry.article_or_type_key))
    }

    /// Resolves a label type using strict priority:
    /// 1. Exact Learned Match (article or type number)
    /// 2. Specific Manufacturer + Device Group rule
    /// 3. Wildcard (`"Alle"`) + Device Group rule
    /// 4. `Unmapped`
    pub fn resolve(
        &self,
        manufacturer: &str,
        device_group: &str,
        article_number: &str,
        type_number: &str,
    ) -> ResolvedLabelMatch {
        if let Some(learned) = self.find_learned(article_number, type_number) {
            return ResolvedLabelMatch::Learned {
                label_type: learned.label_type.clone(),
                device_group: (!learned.device_group.trim().is_empty())
                    .then(|| learned.device_group.clone()),
            };
        }

        let mfg = manufacturer.trim();
        let grp = device_group.trim();
        if grp.is_empty() {
            return ResolvedLabelMatch::Unmapped;
        }

        // Priority 2: Specific manufacturer override (always beats "Alle" wildcard)
        if !mfg.is_empty()
            && !mfg.eq_ignore_ascii_case(WILDCARD_MANUFACTURER)
            && let Some(rule) = self.rules.iter().find(|r| {
                !r.manufacturer.eq_ignore_ascii_case(WILDCARD_MANUFACTURER)
                    && r.manufacturer.eq_ignore_ascii_case(mfg)
                    && r.device_group.eq_ignore_ascii_case(grp)
                    && !r.label_type.trim().is_empty()
            })
        {
            return ResolvedLabelMatch::SpecificRule(rule.label_type.clone());
        }

        // Priority 3: Wildcard ("Alle") rule for the device group
        if let Some(rule) = self.rules.iter().find(|r| {
            r.manufacturer.eq_ignore_ascii_case(WILDCARD_MANUFACTURER)
                && r.device_group.eq_ignore_ascii_case(grp)
                && !r.label_type.trim().is_empty()
        }) {
            return ResolvedLabelMatch::WildcardRule(rule.label_type.clone());
        }

        ResolvedLabelMatch::Unmapped
    }

    /// Adds a new rule or updates an existing rule for the exact `(manufacturer, device_group)` pair.
    pub fn upsert_rule(&mut self, manufacturer: &str, device_group: &str, label_type: &str) {
        let mfg = manufacturer.trim();
        let grp = device_group.trim();
        let lbl = label_type.trim();
        if mfg.is_empty() || grp.is_empty() || lbl.is_empty() {
            return;
        }

        if let Some(existing) = self.rules.iter_mut().find(|r| {
            r.manufacturer.eq_ignore_ascii_case(mfg) && r.device_group.eq_ignore_ascii_case(grp)
        }) {
            existing.label_type = lbl.to_string();
        } else {
            self.rules.push(LabelMappingRule {
                manufacturer: mfg.to_string(),
                device_group: grp.to_string(),
                label_type: lbl.to_string(),
            });
        }
        self.sync_label_types();
    }

    /// Removes the rule at `index` if present.
    pub fn remove_rule(&mut self, index: usize) {
        if index < self.rules.len() {
            self.rules.remove(index);
        }
    }

    /// Permanently learns a `label_type` (and `device_group`) for an exact article or type number.
    /// Returns the human-readable key that was stored, or `None` if neither article nor type is present.
    pub fn learn_device(
        &mut self,
        article_number: &str,
        type_number: &str,
        manufacturer: &str,
        device_group: &str,
        label_type: &str,
    ) -> Option<String> {
        let lbl = label_type.trim();
        if lbl.is_empty() {
            return None;
        }

        let (_, stripped_art) =
            crate::import::rules::CompiledImportRules::split_article_prefix(article_number);
        let display_source = if !stripped_art.trim().is_empty() {
            stripped_art.trim()
        } else if !article_number.trim().is_empty() {
            article_number.trim()
        } else if !type_number.trim().is_empty() {
            type_number.trim()
        } else {
            return None;
        };

        let key = normalize_article_key(display_source);
        if key.is_empty() {
            return None;
        }

        if let Some(existing) = self
            .learned
            .iter_mut()
            .find(|e| e.article_or_type_key == key)
        {
            existing.display_article = display_source.to_string();
            existing.manufacturer = manufacturer.trim().to_string();
            existing.device_group = device_group.trim().to_string();
            existing.label_type = lbl.to_string();
        } else {
            self.learned.push(LearnedDeviceMapping {
                article_or_type_key: key,
                display_article: display_source.to_string(),
                manufacturer: manufacturer.trim().to_string(),
                device_group: device_group.trim().to_string(),
                label_type: lbl.to_string(),
            });
        }

        self.sync_label_types();
        Some(display_source.to_string())
    }

    /// Removes a learned article mapping at `index`.
    pub fn remove_learned(&mut self, index: usize) {
        if index < self.learned.len() {
            self.learned.remove(index);
        }
    }
}
