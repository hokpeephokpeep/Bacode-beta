use serde::Serialize;
use std::collections::HashMap;
use std::process::Command;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LookupResult {
    pub ok: bool,
    pub found: bool,
    pub title: String,
    pub brand: String,
    pub origin: String,
    pub category: String,
    pub source: String,
    pub summary: String,
}

impl LookupResult {
    fn empty() -> Self {
        Self {
            ok: true,
            found: false,
            title: String::new(),
            brand: String::new(),
            origin: String::new(),
            category: String::new(),
            source: String::new(),
            summary: String::new(),
        }
    }
}

static LOOKUP_CACHE: OnceLock<Mutex<HashMap<String, LookupResult>>> = OnceLock::new();

fn lookup_cache() -> &'static Mutex<HashMap<String, LookupResult>> {
    LOOKUP_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn gs1_origin_prefix(digits: &str) -> Option<&'static str> {
    if digits.len() < 3 {
        return None;
    }
    let p3: u32 = digits[..3].parse().ok()?;
    Some(match p3 {
        0..=19 | 30..=39 | 60..=139 => "GS1 US / Canada",
        20..=29 | 40..=49 | 200..=299 => "In-Store / Restricted Circulation",
        300..=379 => "GS1 France",
        380 => "GS1 Bulgaria",
        383 => "GS1 Slovenia",
        385 => "GS1 Croatia",
        400..=440 => "GS1 Germany",
        450..=459 | 490..=499 => "GS1 Japan",
        460..=469 => "GS1 Russia",
        471 => "GS1 Taiwan",
        489 => "GS1 Hong Kong",
        500..=509 => "GS1 United Kingdom",
        520..=521 => "GS1 Greece",
        539 => "GS1 Ireland",
        540..=549 => "GS1 Belgium & Luxembourg",
        570..=579 => "GS1 Denmark",
        590 => "GS1 Poland",
        600..=601 => "GS1 South Africa",
        690..=699 => "GS1 China",
        700..=709 => "GS1 Norway",
        730..=739 => "GS1 Sweden",
        750 => "GS1 Mexico",
        760..=769 => "GS1 Switzerland",
        789..=790 => "GS1 Brazil",
        800..=839 => "GS1 Italy",
        840..=849 => "GS1 Spain",
        870..=879 => "GS1 Netherlands",
        880 => "GS1 South Korea",
        885 => "GS1 Thailand",
        888 => "GS1 Singapore",
        890 => "GS1 India",
        893 => "GS1 Vietnam",
        899 => "GS1 Indonesia",
        900..=919 => "GS1 Austria",
        930..=939 => "GS1 Australia",
        940..=949 => "GS1 New Zealand",
        955 => "GS1 Malaysia",
        977 => "ISSN Periodical",
        978..=979 => "ISBN Book",
        _ => "GS1 Global GTIN",
    })
}

fn decode_html_entities(raw: &str) -> String {
    raw.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn fetch_bytes(url: &str, max_bytes: usize) -> Option<Vec<u8>> {
    #[cfg(windows)]
    use std::os::windows::process::CommandExt;
    let mut cmd = Command::new("curl.exe");
    cmd.args([
        "-sSL",
        "--max-time",
        "4",
        "-A",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) BacodeStudio/1.0",
        url,
    ]);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let out = cmd.output().ok()?;
    if !out.status.success() || out.stdout.is_empty() {
        return None;
    }
    if out.stdout.len() > max_bytes {
        Some(out.stdout[..max_bytes].to_vec())
    } else {
        Some(out.stdout)
    }
}

fn fetch_json(url: &str) -> Option<serde_json::Value> {
    let bytes = fetch_bytes(url, 512 * 1024)?;
    serde_json::from_slice(&bytes).ok()
}

fn try_open_facts(code: &str, base: &str, source: &str) -> Option<LookupResult> {
    let url = format!(
        "{}/api/v2/product/{}.json?fields=product_name,product_name_th,product_name_en,brands,categories,quantity",
        base, code
    );
    let val = fetch_json(&url)?;
    if val.get("status").and_then(|v| v.as_i64()) != Some(1) {
        return None;
    }
    let prod = val.get("product")?;
    let name = ["product_name_th", "product_name", "product_name_en"]
        .iter()
        .filter_map(|k| prod.get(*k).and_then(|v| v.as_str()))
        .map(|s| s.trim())
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .to_string();
    let brand = prod
        .get("brands")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let qty = prod
        .get("quantity")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let cat = prod
        .get("categories")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .split(',')
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    if name.is_empty() && brand.is_empty() {
        return None;
    }
    let title = if !qty.is_empty() && !name.is_empty() {
        format!("{} ({})", name, qty)
    } else if !name.is_empty() {
        name
    } else {
        brand.clone()
    };
    let origin = gs1_origin_prefix(code).unwrap_or("GS1 Global").to_string();
    let mut parts = vec![title.clone()];
    if !brand.is_empty() {
        parts.push(format!("Brand: {}", brand));
    }
    if !cat.is_empty() {
        parts.push(cat.clone());
    }
    parts.push(origin.clone());
    Some(LookupResult {
        ok: true,
        found: true,
        title,
        brand,
        origin,
        category: cat,
        source: source.into(),
        summary: parts.join(" · "),
    })
}

fn try_open_library(isbn: &str) -> Option<LookupResult> {
    let url = format!(
        "https://openlibrary.org/api/books?bibkeys=ISBN:{}&format=json&jscmd=data",
        isbn
    );
    let val = fetch_json(&url)?;
    let key = format!("ISBN:{}", isbn);
    let book = val.get(&key)?;
    let title = book
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if title.is_empty() {
        return None;
    }
    let author = book
        .get("authors")
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .and_then(|x| x.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let publisher = book
        .get("publishers")
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .and_then(|x| x.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let brand = if !publisher.is_empty() {
        publisher
    } else {
        author.clone()
    };
    let mut parts = vec![title.clone()];
    if !author.is_empty() {
        parts.push(author);
    }
    parts.push("ISBN Book".into());
    Some(LookupResult {
        ok: true,
        found: true,
        title,
        brand,
        origin: "ISBN Book".into(),
        category: "Book".into(),
        source: "Open Library".into(),
        summary: parts.join(" · "),
    })
}

fn try_google_books(isbn: &str) -> Option<LookupResult> {
    let url = format!(
        "https://www.googleapis.com/books/v1/volumes?q=isbn:{}",
        isbn
    );
    let val = fetch_json(&url)?;
    let info = val
        .get("items")
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.get("volumeInfo"))?;
    let title = info
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if title.is_empty() {
        return None;
    }
    let author = info
        .get("authors")
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let publisher = info
        .get("publisher")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let brand = if !publisher.is_empty() {
        publisher
    } else {
        author.clone()
    };
    let mut parts = vec![title.clone()];
    if !author.is_empty() {
        parts.push(author);
    }
    parts.push("ISBN Book".into());
    Some(LookupResult {
        ok: true,
        found: true,
        title,
        brand,
        origin: "ISBN Book".into(),
        category: "Book".into(),
        source: "Google Books".into(),
        summary: parts.join(" · "),
    })
}

fn extract_tag_text(html: &str, open_pat: &str, close_tag: &str) -> Option<String> {
    let idx = html.find(open_pat)?;
    let after = &html[idx + open_pat.len()..];
    let gt = after.find('>')?;
    let body = &after[gt + 1..];
    let end = body.find(close_tag)?;
    let text = decode_html_entities(&body[..end]);
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn try_go_upc(code: &str) -> Option<LookupResult> {
    let url = format!("https://go-upc.com/search?q={}", code);
    let bytes = fetch_bytes(&url, 256 * 1024)?;
    let html = String::from_utf8_lossy(&bytes);
    if html.contains("Product Not Found") {
        return None;
    }
    let title = extract_tag_text(&html, r#"class="product-name""#, "</h1>")?;
    let category = extract_tag_text(&html, r#"item-category""#, "</span>").unwrap_or_default();
    let brand = html
        .find(r#"<td class="metadata-label">Brand</td>"#)
        .and_then(|idx| extract_tag_text(&html[idx..], "<td", "</td>").and_then(|_| {
            let after_label = &html[idx + r#"<td class="metadata-label">Brand</td>"#.len()..];
            extract_tag_text(after_label, "<td", "</td>")
        }))
        .unwrap_or_default();

    let origin = gs1_origin_prefix(code).unwrap_or("GS1 Global").to_string();
    let mut parts = vec![title.clone()];
    if !brand.is_empty() {
        parts.push(format!("Brand: {}", brand));
    }
    if !category.is_empty() {
        parts.push(category.clone());
    }
    parts.push(origin.clone());
    Some(LookupResult {
        ok: true,
        found: true,
        title,
        brand,
        origin,
        category,
        source: "Go-UPC".into(),
        summary: parts.join(" · "),
    })
}

fn try_upcitemdb(code: &str) -> Option<LookupResult> {
    let url = format!("https://api.upcitemdb.com/prod/trial/lookup?upc={}", code);
    let val = fetch_json(&url)?;
    let item = val
        .get("items")
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())?;
    let title = item
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if title.is_empty() {
        return None;
    }
    let brand = item
        .get("brand")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let category = item
        .get("category")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let origin = gs1_origin_prefix(code).unwrap_or("GS1 Global").to_string();
    let mut parts = vec![title.clone()];
    if !brand.is_empty() {
        parts.push(format!("Brand: {}", brand));
    }
    parts.push(origin.clone());
    Some(LookupResult {
        ok: true,
        found: true,
        title,
        brand,
        origin,
        category,
        source: "UPCitemdb".into(),
        summary: parts.join(" · "),
    })
}

fn try_web_page_title(url: &str) -> Option<LookupResult> {
    let bytes = fetch_bytes(url, 64 * 1024)?;
    let html = String::from_utf8_lossy(&bytes);
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let after_open = lower[start..].find('>')? + start + 1;
    let end = lower[after_open..].find("</title>")? + after_open;
    let title = decode_html_entities(&html[after_open..end]);
    if title.is_empty() {
        return None;
    }
    let host = url
        .split("//")
        .nth(1)
        .unwrap_or(url)
        .split('/')
        .next()
        .unwrap_or("")
        .to_string();
    Some(LookupResult {
        ok: true,
        found: true,
        title: title.clone(),
        brand: host,
        origin: "Web".into(),
        category: "URL".into(),
        source: "Web Page".into(),
        summary: title,
    })
}

fn try_structured_2d(trimmed: &str) -> Option<LookupResult> {
    if let Some(rest) = trimmed.strip_prefix("WIFI:") {
        let mut ssid = String::new();
        let mut sec = String::new();
        for part in rest.split(';') {
            if let Some(v) = part.strip_prefix("S:") {
                ssid = v.trim().to_string();
            } else if let Some(v) = part.strip_prefix("T:") {
                sec = v.trim().to_string();
            }
        }
        if !ssid.is_empty() {
            let summary = if sec.is_empty() {
                format!("Wi-Fi: {}", ssid)
            } else {
                format!("Wi-Fi: {} ({})", ssid, sec)
            };
            return Some(LookupResult {
                ok: true,
                found: true,
                title: ssid.clone(),
                brand: ssid,
                origin: "Wi-Fi".into(),
                category: "Wi-Fi QR".into(),
                source: "Local Parser".into(),
                summary,
            });
        }
    }
    if trimmed.starts_with("BEGIN:VCARD") {
        let mut name = String::new();
        let mut org = String::new();
        for line in trimmed.lines() {
            let l = line.trim();
            if let Some(v) = l.strip_prefix("FN:") {
                name = v.trim().to_string();
            } else if let Some(v) = l.strip_prefix("ORG:") {
                org = v.trim().to_string();
            }
        }
        if !name.is_empty() || !org.is_empty() {
            let summary = match (name.is_empty(), org.is_empty()) {
                (false, false) => format!("{} ({})", name, org),
                (false, true) => name.clone(),
                _ => org.clone(),
            };
            return Some(LookupResult {
                ok: true,
                found: true,
                title: summary.clone(),
                brand: org,
                origin: "vCard".into(),
                category: "Contact".into(),
                source: "Local Parser".into(),
                summary,
            });
        }
    }
    None
}

pub fn lookup_barcode_metadata(symbology: &str, data: &str) -> LookupResult {
    let trimmed = data.trim();
    if trimmed.is_empty() {
        return LookupResult::empty();
    }

    let cache_key = format!("{}|{}", symbology, trimmed);
    if let Ok(guard) = lookup_cache().lock() {
        if let Some(hit) = guard.get(&cache_key) {
            return hit.clone();
        }
    }

    let res = (|| -> LookupResult {
        if let Some(r) = try_structured_2d(trimmed) {
            return r;
        }

        let digits: String = trimmed.chars().filter(|c| c.is_ascii_digit()).collect();
        let is_retail_digits = !digits.is_empty()
            && digits.len() == trimmed.replace(['-', ' '], "").len()
            && matches!(digits.len(), 8 | 12 | 13 | 14);

        if is_retail_digits {
            // Try both original digits and 12<->13 UPC/EAN leading-zero equivalent
            let mut variants = vec![digits.clone()];
            if digits.len() == 12 {
                variants.push(format!("0{}", digits));
            } else if digits.len() == 13 && digits.starts_with('0') {
                variants.push(digits[1..].to_string());
            }

            if symbology == "isbn-13" || (digits.len() == 13 && (digits.starts_with("978") || digits.starts_with("979"))) {
                if let Some(r) = try_open_library(&digits) {
                    return r;
                }
                if let Some(r) = try_google_books(&digits) {
                    return r;
                }
            }

            for code in &variants {
                for (base, source) in [
                    ("https://world.openfoodfacts.org", "Open Food Facts"),
                    ("https://world.openbeautyfacts.org", "Open Beauty Facts"),
                    ("https://world.openproductsfacts.org", "Open Products Facts"),
                    ("https://world.openpetfoodfacts.org", "Open Pet Food Facts"),
                ] {
                    if let Some(r) = try_open_facts(code, base, source) {
                        return r;
                    }
                }
            }

            for code in &variants {
                if let Some(r) = try_go_upc(code) {
                    return r;
                }
            }

            for code in &variants {
                if let Some(r) = try_upcitemdb(code) {
                    return r;
                }
            }

            return LookupResult::empty();
        }

        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            if let Some(r) = try_web_page_title(trimmed) {
                return r;
            }
            return LookupResult::empty();
        }

        LookupResult::empty()
    })();

    if let Ok(mut guard) = lookup_cache().lock() {
        guard.insert(cache_key, res.clone());
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gs1_thailand_prefix_detected() {
        assert_eq!(gs1_origin_prefix("8857200707558"), Some("GS1 Thailand"));
        assert_eq!(gs1_origin_prefix("9780140328721"), Some("ISBN Book"));
    }

    #[test]
    fn empty_lookup_leaves_fields_blank() {
        let res = lookup_barcode_metadata("code-128", "INTERNAL-SKU-001");
        assert!(!res.found);
        assert!(res.brand.is_empty());
        assert!(res.summary.is_empty());
    }

    #[test]
    fn structured_2d_lookup_extracts_wifi_and_vcard() {
        let wifi = lookup_barcode_metadata("wifi-qr", "WIFI:T:WPA;S:Studio5G;P:12345678;;");
        assert!(wifi.found);
        assert_eq!(wifi.brand, "Studio5G");
        assert!(wifi.summary.contains("Studio5G"));

        let vc = lookup_barcode_metadata("qr-vcard", "BEGIN:VCARD\nFN:Somchai\nORG:Bacode\nEND:VCARD");
        assert!(vc.found);
        assert_eq!(vc.brand, "Bacode");
        assert!(vc.summary.contains("Somchai"));
    }
}
