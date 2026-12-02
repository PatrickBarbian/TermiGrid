use crate::devices::rules_db::{DeviceLabelRulesDb, ResolvedLabelMatch};
use crate::import::rules::CompiledImportRules;

/// Explains which priority tier produced a device's classification/label mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum ClassificationSource {
    /// Priority 1: Exact article/type match in `device_label_rules.json` (`learned`).
    Learned,
    /// Priority 2: Manufacturer + keyword/pattern match on Type/Description.
    KeywordRule,
    /// Priority 3: IEC 81346 BMK letter fallback (`-F`, `-K`, `-Q`, `-S`, `-H`, `-T`).
    IecFallback,
    /// Manually adjusted by the user in the Geräte-BMK table.
    Manual,
    /// Could not be classified into a known group.
    #[default]
    Unknown,
}

/// Canonicalizes common EPLAN supplier codes, article prefixes, and vendor names
/// into the standard control-cabinet manufacturer names used in the Label Translator.
pub fn canonicalize_manufacturer(
    supplier: &str,
    article_number: &str,
    type_number: &str,
    description: &str,
) -> String {
    let (prefix_opt, _) = CompiledImportRules::split_article_prefix(article_number);
    let prefix_str = prefix_opt.as_deref().unwrap_or("");

    let candidates = [supplier.trim(), prefix_str];
    for raw in candidates {
        if let Some(canon) = match_known_manufacturer_token(raw) {
            return canon.to_string();
        }
    }

    // Heuristic manufacturer recognition from well-known product families when supplier is blank
    let combined = format!("{type_number} {article_number} {description}").to_uppercase();
    if combined.contains("SIEMENS")
        || combined.contains("SITOP")
        || has_token_prefix(&combined, &["3RT", "3RH", "3RV", "3SU1", "3NP", "3LD", "3VA", "5SY", "5SL", "5SU", "5SV"])
    {
        return "Siemens".to_string();
    }
    if combined.contains("ABB")
        || has_token_prefix(&combined, &["S201", "S202", "S203", "S204", "DS201", "DS202", "MS132", "MS116", "NF40", "NF22", "AF09", "AF12", "AF16", "AF26", "OT40", "OT63", "OT100", "E1.2", "S2C-", "CA4-"])
    {
        return "ABB".to_string();
    }
    if combined.contains("HAGER")
        || has_token_prefix(&combined, &["MBS", "MBN", "MCN", "CDA", "ADS", "ERC"])
    {
        return "Hager".to_string();
    }
    if combined.contains("EATON")
        || combined.contains("MOELLER")
        || has_token_prefix(&combined, &["FAZ", "DILM", "DILA", "PKZM", "M22-", "PXK", "NZM"])
    {
        return "Eaton".to_string();
    }
    if combined.contains("SCHNEIDER")
        || combined.contains("TELEMECANIQUE")
        || has_token_prefix(&combined, &["IC60", "LC1D", "LP1K", "GV2", "GV3", "XB5", "XB4", "ACTI9"])
    {
        return "Schneider Electric".to_string();
    }
    if combined.contains("SCHRACK") {
        return "Schrack".to_string();
    }
    if combined.contains("PHOENIX")
        || has_token_prefix(&combined, &["PLC-R", "RIF-", "UNO-PS", "UNO2-PS", "QUINT", "TRIO-PS"])
    {
        return "Phoenix Contact".to_string();
    }
    if combined.contains("RITTAL") {
        return "Rittal".to_string();
    }
    if combined.contains("WAGO") {
        return "WAGO".to_string();
    }
    if combined.contains("WEIDM") {
        return "Weidmüller".to_string();
    }
    if combined.contains("FINDER") {
        return "Finder".to_string();
    }

    if !supplier.trim().is_empty() {
        supplier.trim().to_string()
    } else if !prefix_str.is_empty() {
        prefix_str.to_string()
    } else {
        "Sonstige".to_string()
    }
}

fn match_known_manufacturer_token(raw: &str) -> Option<&'static str> {
    let u = raw.trim().to_uppercase();
    if u.is_empty() {
        return None;
    }
    if u == "SIE" || u == "SIEM" || u.contains("SIEMENS") {
        return Some("Siemens");
    }
    if u == "ABB" || u.starts_with("ABB ") || u.contains("ABB STOTZ") {
        return Some("ABB");
    }
    if u == "HAG" || u.contains("HAGER") {
        return Some("Hager");
    }
    if u == "ETN" || u == "EAT" || u == "MOE" || u.contains("EATON") || u.contains("MOELLER") {
        return Some("Eaton");
    }
    if u == "SCH"
        || u == "SE"
        || u == "SEC"
        || u == "TEL"
        || u.contains("SCHNEIDER")
        || u.contains("TELEMECANIQUE")
    {
        return Some("Schneider Electric");
    }
    if u == "SHR" || u == "SRK" || u.contains("SCHRACK") {
        return Some("Schrack");
    }
    if u == "PXC" || u == "PHX" || u == "PHO" || u.contains("PHOENIX") {
        return Some("Phoenix Contact");
    }
    if u == "RIT" || u.contains("RITTAL") {
        return Some("Rittal");
    }
    if u == "WAG" || u == "WAGO" || u.contains("WAGO") {
        return Some("WAGO");
    }
    if u == "WDM" || u == "WEI" || u == "WMI" || u.contains("WEIDM") {
        return Some("Weidmüller");
    }
    if u == "FIN" || u.contains("FINDER") {
        return Some("Finder");
    }
    None
}

fn has_token_prefix(haystack_upper: &str, prefixes: &[&str]) -> bool {
    haystack_upper
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '[' | ']' | '/'))
        .filter(|tok| !tok.is_empty())
        .any(|tok| {
            // Strip optional vendor prefix like "SIE." or "ABB."
            let clean = tok
                .split_once('.')
                .map(|(_, r)| r)
                .unwrap_or(tok);
            prefixes.iter().any(|p| clean.starts_with(p))
        })
}

/// Extracts the IEC 81346 device class letter right after the `-` product aspect prefix
/// (ignoring optional leading numeric location/sheet digits such as `-6S1` -> `'S'`, `-12T1` -> `'T'`).
pub fn extract_iec_bmk_letter(bmk: &str) -> Option<char> {
    let trimmed = bmk.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Take the portion starting after the first '-' (if present), otherwise the whole string.
    let product_part = if let Some(idx) = trimmed.find('-') {
        &trimmed[idx + 1..]
    } else {
        trimmed
    };

    // Skip optional leading digits/dots (e.g. "6S1" -> "S1", "12T1" -> "T1")
    let after_digits = product_part.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    after_digits
        .chars()
        .next()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
}

/// Classifies a device into `(device_group, label_type, source)` using the 3-tier offline engine:
/// - Priority 1: Exact Learned Match in `DeviceLabelRulesDb`
/// - Priority 2: Manufacturer + Keyword/Pattern Rules on `type_number` + `description`
/// - Priority 3: IEC 81346 BMK Letter Fallback
pub fn classify_device(
    bmk: &str,
    manufacturer: &str,
    article_number: &str,
    type_number: &str,
    description: &str,
    db: &DeviceLabelRulesDb,
) -> (String, String, ClassificationSource) {
    // Priority 2 group detection (also used as fallback group when a learned entry has no group)
    let keyword_group = classify_group_by_keywords(type_number, description, article_number);
    let iec_group = classify_group_by_iec_bmk(bmk);

    // Priority 1: Exact Learned Match
    if let Some(learned) = db.find_learned(article_number, type_number) {
        let group = if !learned.device_group.trim().is_empty() {
            learned.device_group.clone()
        } else if let Some(kg) = keyword_group {
            kg.to_string()
        } else if let Some(ig) = iec_group {
            ig.to_string()
        } else {
            "Sonstiges".to_string()
        };
        return (group, learned.label_type.clone(), ClassificationSource::Learned);
    }

    // Priority 2: Keyword / Pattern Rules
    let (device_group, source) = if let Some(kg) = keyword_group {
        (kg.to_string(), ClassificationSource::KeywordRule)
    } else if let Some(ig) = iec_group {
        // Priority 3: IEC 81346 BMK Letter Fallback
        (ig.to_string(), ClassificationSource::IecFallback)
    } else {
        ("Sonstiges".to_string(), ClassificationSource::Unknown)
    };

    // Resolve Label Type through Translator DB (Specific Manufacturer > Alle wildcard > Unmapped)
    let resolved = db.resolve(manufacturer, &device_group, article_number, type_number);
    let label_type = match resolved {
        ResolvedLabelMatch::Learned { label_type, .. }
        | ResolvedLabelMatch::SpecificRule(label_type)
        | ResolvedLabelMatch::WildcardRule(label_type) => label_type,
        ResolvedLabelMatch::Unmapped => String::new(),
    };

    (device_group, label_type, source)
}

/// Priority 2: Case-insensitive keyword & product-series matching on `type_number` + `description`.
pub fn classify_group_by_keywords(
    type_number: &str,
    description: &str,
    article_number: &str,
) -> Option<&'static str> {
    let hay = format!("{type_number} {description} {article_number}").to_lowercase();
    if hay.trim().is_empty() {
        return None;
    }

    // Order matters: check more specific categories (Motorschutzschalter, LS/FI) before generic terms.
    const MOTOR_PROTECTION: &[&str] = &[
        "motorschutz",
        "ms132",
        "ms116",
        "ms165",
        "3rv",
        "gv2",
        "gv3",
        "pkzm",
    ];
    if contains_any(&hay, MOTOR_PROTECTION) {
        return Some("Motorschutzschalter");
    }

    const MCB_RCBO: &[&str] = &[
        "leitungsschutzschalter",
        "sicherungsautomat",
        "fi/ls",
        "fi-ls",
        "fehlerstrom",
        "fi-schalter",
        "ls-schalter",
        "s201",
        "s202",
        "s203",
        "s204",
        "ds201",
        "ds202",
        "ds203",
        "5sy",
        "5sl",
        "5su",
        "5sv",
        "mbs",
        "mbn",
        "faz",
        "pxk",
        "ic60",
    ];
    if contains_any(&hay, MCB_RCBO) {
        return Some("LS / FI-Schalter");
    }

    const CONTACTOR: &[&str] = &[
        "hilfsschütz",
        "hilfsschuetz",
        "leistungsschütz",
        "leistungsschuetz",
        "schütz",
        "schuetz",
        "3rt",
        "3rh",
        "nf40",
        "nf22",
        "nf31",
        "af09",
        "af12",
        "af16",
        "af26",
        "af30",
        "af38",
        "lc1d",
        "lp1k",
        "dilm",
        "dila",
    ];
    if contains_any(&hay, CONTACTOR) {
        return Some("Schütz / Hilfsschütz");
    }

    const RELAY: &[&str] = &[
        "koppelrelais",
        "zeitrelais",
        "relais",
        "plc-r",
        "rif-",
        "finder",
        "3rq",
        "cr-m",
    ];
    if contains_any(&hay, RELAY) {
        return Some("Relais / Koppelrelais");
    }

    const COMMAND_SIGNAL: &[&str] = &[
        "drucktaste",
        "drucktaster",
        "leuchtmelder",
        "wahlschalter",
        "not-aus",
        "not-halt",
        "pilzdrucktaster",
        "m22-",
        "3su1",
        "xb5",
        "xb4",
    ];
    if contains_any(&hay, COMMAND_SIGNAL) {
        return Some("Befehls- & Meldegeräte");
    }

    const POWER_SUPPLY: &[&str] = &[
        "stromversorgung",
        "netzteil",
        "schaltnetzteil",
        "uno-ps",
        "uno2-ps",
        "quint",
        "trio-ps",
        "sitop",
    ];
    if contains_any(&hay, POWER_SUPPLY) {
        return Some("Netzteil / Stromversorgung");
    }

    const LOAD_BREAK_SWITCH: &[&str] = &[
        "lasttrennschalter",
        "sicherungslast-trenner",
        "sicherungslasttrenner",
        "nh-trenner",
        "hauptschalter",
        "3np",
        "3ld",
        "ot40",
        "ot63",
        "ot100",
        "ot125",
        "e1.2",
    ];
    if contains_any(&hay, LOAD_BREAK_SWITCH) {
        return Some("Lasttrennschalter / NH-Trenner");
    }

    None
}

/// Priority 3: IEC 81346 BMK letter fallback.
pub fn classify_group_by_iec_bmk(bmk: &str) -> Option<&'static str> {
    match extract_iec_bmk_letter(bmk)? {
        'F' => Some("Sicherung / LS"),
        'K' => Some("Schütz / Relais"),
        'Q' => Some("Schaltgerät"),
        'S' => Some("Befehlsgerät"),
        'H' => Some("Meldegerät"),
        'T' => Some("Wandler / Trafo"),
        _ => None,
    }
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}
