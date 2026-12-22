use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SymbologyMeta {
    pub id: String,
    pub name: String,
    pub category: String,
    pub default_data: String,
    pub default_addon: String,
    pub is_2d: bool,
    pub is_postal: bool,
    pub supports_addon: bool,
    pub supports_code_set: bool,
    pub supports_ec_level: bool,
    pub supports_bearer: bool,
    pub hint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WifiFields {
    pub ssid: String,
    pub password: String,
    pub encryption: String, // "WPA", "WEP", "nopass"
    pub hidden: bool,
}

impl Default for WifiFields {
    fn default() -> Self {
        Self {
            ssid: "Office_WiFi_5G".into(),
            password: "SecurePassword2026".into(),
            encryption: "WPA".into(),
            hidden: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VCardFields {
    pub full_name: String,
    pub org: String,
    pub title: String,
    pub phone: String,
    pub email: String,
    pub website: String,
    pub address: String,
}

impl Default for VCardFields {
    fn default() -> Self {
        Self {
            full_name: "Somchai Jaidee".into(),
            org: "Department of Anesthesiology".into(),
            title: "Specialist".into(),
            phone: "+66-81-234-5678".into(),
            email: "contact@example.org".into(),
            website: "https://example.org".into(),
            address: "Nakhon Ratchasima 30000".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EpcFields {
    pub beneficiary: String,
    pub iban: String,
    pub bic: String,
    pub amount_eur: String,
    pub reference: String,
}

impl Default for EpcFields {
    fn default() -> Self {
        Self {
            beneficiary: "ACME Europe GmbH".into(),
            iban: "DE89370400440532013000".into(),
            bic: "COBADEFFXXX".into(),
            amount_eur: "49.90".into(),
            reference: "INV-2026-0042".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BarcodeConfig {
    pub symbology: String,
    pub data: String,
    #[serde(default)]
    pub addon: String,

    // Structured helpers for QR variants
    #[serde(default)]
    pub wifi: WifiFields,
    #[serde(default)]
    pub vcard: VCardFields,
    #[serde(default)]
    pub epc: EpcFields,

    // Human readable text
    pub show_text: bool,
    pub font_family: String,       // "OCR-B", "JetBrains Mono", "Inter", "Arial"
    pub auto_font_size: bool,
    pub font_size_pt: f64,
    pub text_under_barcode: bool,
    pub text_distance_mm: f64,

    // Encoding
    pub code_set: String,          // "Auto", "A", "B", "C"
    pub ec_level: String,          // "L", "M", "Q", "H"
    pub include_checksum: bool,

    // Size and proportions
    pub auto_bar_height: bool,
    pub bar_height_mm: f64,
    pub scale_percent: f64,

    // Other
    pub light_margin_indicator: bool,
    pub bearer_bars: bool,

    // Output
    pub bar_width_adjustment_mm: f64,
    pub resolution_dpi: f64,
    pub front_color: String,       // Hex "#000000"
    pub back_color: String,        // Hex "#FFFFFF"
    pub transparent_bg: bool,
    #[serde(default = "default_workflow")]
    pub output_workflow: String,   // "print" (CMYK/prepress) or "online" (RGB digital)
    #[serde(default = "default_true")]
    pub k100_overprint: bool,

    // Custom Texts (Tab 3)
    #[serde(default)]
    pub top_label: String,
    #[serde(default)]
    pub bottom_label: String,
    #[serde(default = "default_label_size")]
    pub custom_label_size_pt: f64,
    #[serde(default = "default_label_size")]
    pub top_label_size_pt: f64,
    #[serde(default = "default_label_size")]
    pub bottom_label_size_pt: f64,
    #[serde(default = "default_inherit")]
    pub label_font_family: String,
    #[serde(default = "default_inherit")]
    pub top_label_font_family: String,
    #[serde(default = "default_inherit")]
    pub bottom_label_font_family: String,
    #[serde(default)]
    pub label_bold: bool,
    #[serde(default)]
    pub top_label_bold: bool,
    #[serde(default)]
    pub bottom_label_bold: bool,
    #[serde(default = "default_center")]
    pub label_align: String,
    #[serde(default = "default_center")]
    pub top_label_align: String,
    #[serde(default = "default_center")]
    pub bottom_label_align: String,
    #[serde(default = "default_label_dist")]
    pub label_distance_mm: f64,
    #[serde(default = "default_label_dist")]
    pub top_label_distance_mm: f64,
    #[serde(default = "default_label_dist")]
    pub bottom_label_distance_mm: f64,
    #[serde(default = "default_true")]
    pub create_outlines: bool,

    // Quiet Zones & Marks (Tab 4)
    #[serde(default = "default_true")]
    pub auto_quiet_zone: bool,
    #[serde(default = "default_qz")]
    pub quiet_left_mm: f64,
    #[serde(default = "default_qz")]
    pub quiet_right_mm: f64,
    #[serde(default = "default_qz_v")]
    pub quiet_top_mm: f64,
    #[serde(default = "default_qz_v")]
    pub quiet_bottom_mm: f64,
    #[serde(default)]
    pub show_crop_marks: bool,

    // Notes
    #[serde(default = "default_none")]
    pub qr_logo: String,
    #[serde(default)]
    pub customer: String,
    #[serde(default)]
    pub comments: String,
}

fn default_true() -> bool {
    true
}
fn default_workflow() -> String {
    "print".into()
}
fn default_none() -> String {
    "none".into()
}
fn default_label_size() -> f64 {
    6.5
}
fn default_inherit() -> String {
    "inherit".into()
}
fn default_center() -> String {
    "center".into()
}
fn default_label_dist() -> f64 {
    1.0
}
fn default_qz() -> f64 {
    3.0
}
fn default_qz_v() -> f64 {
    1.5
}

impl Default for BarcodeConfig {
    fn default() -> Self {
        Self {
            symbology: "code-128".into(),
            data: "0696-S509989".into(),
            addon: String::new(),
            wifi: WifiFields::default(),
            vcard: VCardFields::default(),
            epc: EpcFields::default(),
            show_text: true,
            font_family: "OCR-B".into(),
            auto_font_size: true,
            font_size_pt: 7.0,
            text_under_barcode: true,
            text_distance_mm: 1.0,
            code_set: "Auto".into(),
            ec_level: "H".into(),
            include_checksum: true,
            auto_bar_height: true,
            bar_height_mm: 10.0,
            scale_percent: 100.0,
            light_margin_indicator: false,
            bearer_bars: true,
            bar_width_adjustment_mm: 0.0,
            resolution_dpi: 600.0,
            front_color: "#000000".into(),
            back_color: "#FFFFFF".into(),
            transparent_bg: false,
            output_workflow: "print".into(),
            k100_overprint: true,
            top_label: String::new(),
            bottom_label: String::new(),
            custom_label_size_pt: 6.5,
            top_label_size_pt: 6.5,
            bottom_label_size_pt: 6.5,
            label_font_family: "inherit".into(),
            top_label_font_family: "inherit".into(),
            bottom_label_font_family: "inherit".into(),
            label_bold: false,
            top_label_bold: false,
            bottom_label_bold: false,
            label_align: "center".into(),
            top_label_align: "center".into(),
            bottom_label_align: "center".into(),
            label_distance_mm: 1.0,
            top_label_distance_mm: 1.0,
            bottom_label_distance_mm: 1.0,
            create_outlines: true,
            auto_quiet_zone: true,
            quiet_left_mm: 3.0,
            quiet_right_mm: 3.0,
            quiet_top_mm: 1.5,
            quiet_bottom_mm: 1.5,
            show_crop_marks: false,
            qr_logo: "none".into(),
            customer: String::new(),
            comments: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RectMm {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextMm {
    pub text: String,
    pub x: f64,
    pub y: f64, // baseline y in mm
    pub font_size_mm: f64,
    pub align: String, // "center", "left", "right"
    pub letter_spacing_mm: f64,
    pub font_family: String,
    #[serde(default)]
    pub bold: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BarcodeGeometry {
    pub width_mm: f64,
    pub height_mm: f64,
    pub bars: Vec<RectMm>,
    pub frames: Vec<(RectMm, f64)>, // (rect, stroke_width_mm) for ITF-14 bearer bars
    pub texts: Vec<TextMm>,
    pub crop_marks: Vec<(f64, f64, f64, f64)>, // (x1, y1, x2, y2)
    pub normalized_data: String,
    pub warning: Option<String>,
    pub logo_box: Option<RectMm>,
    pub density_info: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderResponse {
    pub ok: bool,
    pub svg: String,
    pub width_mm: f64,
    pub height_mm: f64,
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub normalized_data: String,
    pub warning: Option<String>,
    pub error: Option<String>,
    pub can_fix: bool,
    pub fixed_data: Option<String>,
    pub density_info: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepressReport {
    pub workflow: String,
    pub format: String,
    pub color_space: String,
    pub overprint_fill: bool,
    pub overprint_preserved: bool,
    pub no_rich_black_bars: bool,
    pub no_bar_strokes: bool,
    pub quiet_zone_knockout: bool,
    pub vector_geometry_preserved: bool,
    pub prepress_verified: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedPreset {
    pub id: String,
    pub title: String,
    pub config: BarcodeConfig,
}

pub fn all_symbologies() -> Vec<SymbologyMeta> {
    let mk = |id: &str,
              name: &str,
              cat: &str,
              def: &str,
              addon: &str,
              is_2d: bool,
              is_postal: bool,
              sup_addon: bool,
              sup_cs: bool,
              sup_ec: bool,
              sup_bearer: bool,
              hint: &str| SymbologyMeta {
        id: id.into(),
        name: name.into(),
        category: cat.into(),
        default_data: def.into(),
        default_addon: addon.into(),
        is_2d,
        is_postal,
        supports_addon: sup_addon,
        supports_code_set: sup_cs,
        supports_ec_level: sup_ec,
        supports_bearer: sup_bearer,
        hint: hint.into(),
    };

    vec![
        mk("australian-post", "Australian Post", "Postal", "1112345678", "", false, true, false, false, false, false, "FCC (11/59/62/45) + 8-digit DPID (+ optional customer info)"),
        mk("aztec", "Aztec code", "2D Codes", "ABC123", "", true, false, false, false, true, false, "Compact & full-range 2D bullseye matrix (ISO/IEC 24778)"),
        mk("bc412", "BC412", "1D Industrial", "1234567", "", false, false, false, false, false, false, "IBM / SEMI T1-95 semiconductor alphanumeric code (0-9, A-Z)"),
        mk("codabar", "Codabar", "1D Industrial", "A1234B", "", false, false, false, false, false, false, "Digits 0-9, -$:/.+ with A/B/C/D start & stop guards"),
        mk("code-11", "Code-11", "1D Industrial", "12345", "", false, false, false, false, false, false, "High-density telecom numeric code (0-9, '-') with Modulo-11 C/K checksum"),
        mk("code-128", "Code-128", "1D Industrial", "ABC123", "", false, false, false, true, false, false, "High-density ASCII barcode with automatic Set A/B/C switching"),
        mk("code-39", "Code-39", "1D Industrial", "ABC123", "", false, false, false, false, false, false, "0-9, A-Z, space, and -.$/+% with * start/stop"),
        mk("code-39-ascii", "Code-39 Full ASCII", "1D Industrial", "Abc 123", "", false, false, false, false, false, false, "Extended Code-39 supporting full 7-bit ASCII (0..127) via shift pairs"),
        mk("code-93", "Code-93", "1D Industrial", "ABC123", "", false, false, false, false, false, false, "Compact high-density alphanumeric with dual C/K check chars"),
        mk("datamatrix", "Data Matrix", "2D Codes", "ABC123", "", true, false, false, false, false, false, "ECC 200 high-density 2D matrix (ISO/IEC 16022)"),
        mk("databar-expanded", "DataBar Expanded", "GS1 DataBar", "(01)01234567890128", "", false, false, false, false, false, false, "GS1 Application Identifier string e.g. (01)01234567890128"),
        mk("databar-expanded-stacked", "DataBar Expanded Stacked", "GS1 DataBar", "(01)01234567890128(10)ABC", "", false, false, false, false, false, false, "Multi-row GS1 DataBar Expanded for multiple AIs"),
        mk("databar-limited", "DataBar Limited", "GS1 DataBar", "01234567890128", "", false, false, false, false, false, false, "14-digit GTIN with indicator 0 or 1"),
        mk("databar-omnidirectional", "DataBar Omnidirectional", "GS1 DataBar", "01234567890128", "", false, false, false, false, false, false, "14-digit GTIN retail point-of-sale omnidirectional"),
        mk("databar-stacked", "DataBar Stacked", "GS1 DataBar", "01234567890128", "", false, false, false, false, false, false, "Compact 2-row GS1 DataBar for small items"),
        mk("databar-stacked-omni", "DataBar Stacked Omnidirectional", "GS1 DataBar", "01234567890128", "", false, false, false, false, false, false, "2-row omnidirectional retail POS GS1 DataBar"),
        mk("databar-truncated", "DataBar Truncated", "GS1 DataBar", "01234567890128", "", false, false, false, false, false, false, "14-digit GTIN reduced-height linear DataBar"),
        mk("ean-13", "EAN-13", "1D Retail", "1234567890128", "", false, false, true, false, false, false, "12 data digits + 1 Modulo-10 check digit (+ optional 2/5-digit add-on)"),
        mk("ean-8", "EAN-8", "1D Retail", "12345670", "", false, false, false, false, false, false, "7 data digits + 1 Modulo-10 check digit for small packages"),
        mk("epc-qr", "EPC QR Code", "2D Codes", "EPC", "", true, false, false, false, false, false, "European Payments Council SEPA Credit Transfer QR"),
        mk("gs1-datamatrix", "GS1 DataMatrix", "2D Codes", "(01)01234567890128(10)LOT1", "", true, false, false, false, false, false, "ECC 200 DataMatrix with GS1 FNC1 Application Identifiers"),
        mk("gs1-128", "GS1-128", "1D Industrial", "(01)01234567890128", "", false, false, false, false, false, false, "Code-128 with FNC1 & GS1 Application Identifiers"),
        mk("interleaved-2of5", "Interleaved 2 of 5", "1D Industrial", "123456", "", false, false, false, false, false, false, "Even-length numeric digits encoded in bar/space pairs"),
        mk("isbn-13", "ISBN-13", "1D Retail", "978-0123456786", "", false, false, true, false, false, false, "Bookland EAN-13 (978/979 prefix) + optional 5-digit price add-on"),
        mk("itf-14", "ITF-14", "1D Industrial", "01234567890128", "", false, false, false, false, false, true, "14-digit outer carton GTIN with protective Bearer Bars"),
        mk("japan-post", "Japan Post", "Postal", "1234567", "", false, true, false, false, false, false, "Japan Post 4-State customer barcode (0-9, A-Z, '-' with Modulo-19 check)"),
        mk("kix", "KIX Code", "Postal", "1234AB", "", false, true, false, false, false, false, "Dutch PostNL 4-state customer index code (0-9, A-Z)"),
        mk("micro-qr", "Micro QR Code", "2D Codes", "12345", "", true, false, false, false, true, false, "ISO/IEC 18004 compact M1-M4 QR code for space-constrained labels"),
        mk("msi", "MSI / Plessey", "1D Industrial", "123456", "", false, false, false, false, false, false, "Numeric inventory/shelf barcode (0-9) with Modulo-10 Luhn checksum"),
        mk("ndc", "National Drug Code", "1D Retail", "0000-0000-00", "", false, false, false, false, false, false, "10-digit US FDA National Drug Code encoded as US-Drug EAN-13 (03 prefix)"),
        mk("pdf-417", "PDF-417", "2D Codes", "ABC123", "", true, false, false, false, true, false, "Stacked multi-row 2D linear barcode (ISO/IEC 15438)"),
        mk("pharmacode", "Pharmacode", "1D Industrial", "1234", "", false, false, false, false, false, false, "Laetus Pharmaceutical Binary Code (integer 3 to 131070)"),
        mk("qr-code", "QR Code", "2D Codes", "https://example.com", "", true, false, false, false, true, false, "ISO/IEC 18004 2D matrix with Reed-Solomon L/M/Q/H error correction"),
        mk("qr-vcard", "QR Code with vCard", "2D Codes", "VCARD", "", true, false, false, false, true, false, "Structured vCard 3.0 digital business card QR Code"),
        mk("rm4scc", "Royal Mail (RM4SCC)", "Postal", "SW1A1AA", "", false, true, false, false, false, false, "UK Royal Mail 4-State Customer Code (0-9, A-Z with checksum)"),
        mk("standard-2of5", "Standard 2 of 5", "1D Industrial", "123456", "", false, false, false, false, false, false, "Industrial 2 of 5 numeric bars-only code (0-9) with optional Mod-10 check"),
        mk("telepen", "Telepen", "1D Industrial", "ABC123", "", false, false, false, false, false, false, "Full 7-bit ASCII (0..127) with even parity & Modulo-127 checksum"),
        mk("upc-a", "UPC-A", "1D Retail", "012345678905", "", false, false, true, false, false, false, "11 data digits + 1 Modulo-10 check digit (+ optional 2/5-digit add-on)"),
        mk("upc-e", "UPC-E", "1D Retail", "00123457", "", false, false, true, false, false, false, "Zero-suppressed compact retail UPC (6, 7, or 8 digits)"),
        mk("usps-onecode", "USPS OneCode", "Postal", "01234567890123456789", "", false, true, false, false, false, false, "USPS Intelligent Mail 65-bar 4-state barcode (20/25/29/31 digits)"),
        mk("usps-planet", "USPS Planet", "Postal", "12345678901", "", false, true, false, false, false, false, "USPS Confirm Service tall/short barcode (11 or 13 digits)"),
        mk("usps-postnet", "USPS Postnet", "Postal", "12345", "", false, true, false, false, false, false, "USPS ZIP / ZIP+4 / DPBC tall/short postal barcode (5, 9, or 11 digits)"),
        mk("wifi-qr", "Wi-Fi QR Code", "2D Codes", "WIFI", "", true, false, false, false, true, false, "Instant phone Wi-Fi join QR code (SSID, Password, WPA/WEP)"),
    ]
}
