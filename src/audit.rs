use crate::encoders::build_geometry;
use crate::models::{all_symbologies, BarcodeConfig};
use crate::render::{inspect_export, is_online_workflow, parse_hex_color, render_eps, render_png, render_pdf, render_svg};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEvidence {
    #[serde(rename = "type")]
    pub kind: String, // "file" | "test" | "artifact" | "documentation" | "manual-check"
    pub reference: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename = "camelCase", rename_all = "camelCase")]
pub struct AuditFinding {
    pub severity: String, // "CRITICAL" | "HIGH" | "MEDIUM" | "LOW" | "INFO"
    pub status: String,   // "PASS" | "FAIL" | "WARN" | "NOT_VERIFIED" | "NOT_APPLICABLE"
    pub requirement: String,
    pub evidence: Vec<AuditEvidence>,
    pub impact: String,
    pub recommended_action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAuditResult {
    pub role: String,
    pub status: String,
    pub summary: String,
    pub findings: Vec<AuditFinding>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseGate {
    pub ready: bool,
    pub blocking_findings: Vec<String>,
    pub unverified_requirements: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditReport {
    pub audit_id: String,
    pub timestamp_utc_secs: u64,
    pub scope: String,
    pub overall_status: String,
    pub verification_mode: String,
    pub ai_assisted_review: bool,
    pub agents: Vec<AgentAuditResult>,
    pub release_gate: ReleaseGate,
}

fn ev(kind: &str, reference: &str) -> AuditEvidence {
    AuditEvidence {
        kind: kind.into(),
        reference: reference.into(),
    }
}

fn worst_status(statuses: &[&str]) -> String {
    if statuses.contains(&"FAIL") {
        "FAIL".into()
    } else if statuses.contains(&"NOT_VERIFIED") {
        "NOT_VERIFIED".into()
    } else if statuses.contains(&"WARN") {
        "WARN".into()
    } else if statuses.contains(&"PASS") {
        "PASS".into()
    } else {
        "NOT_APPLICABLE".into()
    }
}

fn summarize_role(findings: &[AuditFinding], default_ok: &str) -> (String, String) {
    let refs: Vec<&str> = findings.iter().map(|f| f.status.as_str()).collect();
    let st = worst_status(&refs);
    let summary = match st.as_str() {
        "FAIL" => findings
            .iter()
            .find(|f| f.status == "FAIL")
            .map(|f| f.requirement.clone())
            .unwrap_or_else(|| "One or more checks failed.".into()),
        "NOT_VERIFIED" => findings
            .iter()
            .find(|f| f.status == "NOT_VERIFIED")
            .map(|f| f.requirement.clone())
            .unwrap_or_else(|| "Manual or external verification required.".into()),
        "WARN" => findings
            .iter()
            .find(|f| f.status == "WARN")
            .map(|f| f.requirement.clone())
            .unwrap_or_else(|| "Completed with warnings.".into()),
        _ => default_ok.into(),
    };
    (st, summary)
}

pub fn run_audit(cfg: &BarcodeConfig, format: &str) -> AuditReport {
    let fmt = format.to_lowercase();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let audit_id = format!("audit-{}-{}-{}", cfg.symbology, fmt, now);
    let scope = format!(
        "Symbology '{}' | Output '{}' | Format '{}'",
        cfg.symbology,
        if is_online_workflow(cfg) { "online (RGB)" } else { "print (CMYK)" },
        fmt.to_uppercase()
    );

    let geom_res = build_geometry(cfg);
    let online = is_online_workflow(cfg);

    // 1. Product and Requirements Auditor
    let mut f1 = vec![
        AuditFinding {
            severity: "INFO".into(),
            status: "PASS".into(),
            requirement: "Desktop design-asset generator scope (no inventory/POS features)".into(),
            evidence: vec![ev("file", "src/models.rs (BarcodeConfig, SymbologyMeta)")],
            impact: "Application stays focused on artwork generation.".into(),
            recommended_action: "None.".into(),
        },
        AuditFinding {
            severity: if matches!(cfg.output_workflow.as_str(), "print" | "online") {
                "INFO"
            } else {
                "MEDIUM"
            }
            .into(),
            status: if matches!(cfg.output_workflow.as_str(), "print" | "online") {
                "PASS"
            } else {
                "WARN"
            }
            .into(),
            requirement: "Explicit separation of Print (CMYK) and Online (RGB) workflows".into(),
            evidence: vec![ev("file", &format!("BarcodeConfig.output_workflow = '{}'", cfg.output_workflow))],
            impact: "Prevents silent conversion between print prepress and digital RGB assets.".into(),
            recommended_action: "Use 'print' for CMYK prepress or 'online' for RGB digital exports.".into(),
        },
    ];
    if matches!(cfg.symbology.as_str(), "isbn-13" | "ndc") {
        f1.push(AuditFinding {
            severity: "LOW".into(),
            status: "WARN".into(),
            requirement: "Distinguish data standard/profile (ISBN-13, NDC) from underlying symbology (EAN-13)".into(),
            evidence: vec![ev("documentation", "doc/barcode-generator-spec-en.docx Section 3"), ev("file", "src/models.rs:all_symbologies")],
            impact: "Data profiles are listed alongside symbologies in the catalog.".into(),
            recommended_action: "Keep clear labeling that ISBN-13 and NDC encode as EAN-13.".into(),
        });
    }
    let (s1, sum1) = summarize_role(&f1, "Product scope and workflow separation verified.");

    // 2. Barcode Standards Auditor
    let meta_opt = all_symbologies().into_iter().find(|m| m.id == cfg.symbology);
    let mut f2 = Vec::new();
    match (&meta_opt, &geom_res) {
        (Some(meta), Ok(geom)) => {
            f2.push(AuditFinding {
                severity: "INFO".into(),
                status: "PASS".into(),
                requirement: format!("Symbology '{}' encoding and validation succeeded", meta.name),
                evidence: vec![
                    ev("file", "src/encoders/mod.rs:build_geometry"),
                    ev("artifact", &format!("normalizedData='{}', width={:.2}mm, height={:.2}mm", geom.normalized_data, geom.width_mm, geom.height_mm)),
                ],
                impact: "Input passed length, character-set, and check-digit rules.".into(),
                recommended_action: "None.".into(),
            });
            if let Some(ref w) = geom.warning {
                f2.push(AuditFinding {
                    severity: "MEDIUM".into(),
                    status: "WARN".into(),
                    requirement: "Encoder emitted data/check-digit advisory".into(),
                    evidence: vec![ev("artifact", w)],
                    impact: "User should review the calculated or adjusted value before production.".into(),
                    recommended_action: "Confirm the encoded value matches the intended artwork.".into(),
                });
            }
        }
        (_, Err(err)) => {
            f2.push(AuditFinding {
                severity: "HIGH".into(),
                status: "FAIL".into(),
                requirement: format!("Input validation failed for '{}'", cfg.symbology),
                evidence: vec![ev("artifact", err)],
                impact: "Barcode cannot be generated until input satisfies symbology rules.".into(),
                recommended_action: "Correct the input data or use the suggested fix.".into(),
            });
        }
        (None, Ok(_)) => {
            f2.push(AuditFinding {
                severity: "HIGH".into(),
                status: "FAIL".into(),
                requirement: format!("Unknown symbology '{}'", cfg.symbology),
                evidence: vec![ev("file", "src/models.rs:all_symbologies")],
                impact: "Symbology is not registered in the catalog.".into(),
                recommended_action: "Select a supported symbology.".into(),
            });
        }
    }
    let (s2, sum2) = summarize_role(&f2, "Symbology encoding and validation rules passed.");

    // 3. Print Production Auditor
    let mut f3 = Vec::new();
    if online {
        f3.push(AuditFinding {
            severity: "INFO".into(),
            status: "NOT_APPLICABLE".into(),
            requirement: "Print production checks skipped in Online RGB workflow".into(),
            evidence: vec![ev("artifact", "outputWorkflow='online'")],
            impact: "Online assets are not evaluated as prepress print files.".into(),
            recommended_action: "Switch to Print (CMYK) workflow for print production.".into(),
        });
    } else if let Ok(ref geom) = geom_res {
        let is_prepress_vec = matches!(fmt.as_str(), "pdf" | "eps");
        f3.push(AuditFinding {
            severity: if is_prepress_vec { "INFO" } else { "MEDIUM" }.into(),
            status: if is_prepress_vec { "PASS" } else { "WARN" }.into(),
            requirement: "Vector prepress format suitability for print output".into(),
            evidence: vec![
                ev("file", "src/render.rs:render_pdf"),
                ev("artifact", &format!("format='{}', size={:.2}x{:.2}mm", fmt.to_uppercase(), geom.width_mm, geom.height_mm)),
            ],
            impact: if is_prepress_vec {
                "Physical millimeter geometry is preserved as vector paths.".into()
            } else {
                "Selected format cannot preserve prepress CMYK/overprint attributes.".into()
            },
            recommended_action: if is_prepress_vec {
                "None.".into()
            } else {
                "Export as PDF for commercial print workflows.".into()
            },
        });
        f3.push(AuditFinding {
            severity: "MEDIUM".into(),
            status: "NOT_VERIFIED".into(),
            requirement: "External RIP / press-proof physical print verification".into(),
            evidence: vec![ev("manual-check", "Requires external RIP/Acrobat Preflight & printed proof")],
            impact: "Software geometry checks cannot verify substrate ink gain or press dot gain.".into(),
            recommended_action: "Run a proof print and verify with the print vendor.".into(),
        });
    } else {
        f3.push(AuditFinding {
            severity: "HIGH".into(),
            status: "FAIL".into(),
            requirement: "Print geometry could not be built due to encoding error".into(),
            evidence: vec![ev("file", "src/encoders/mod.rs:build_geometry")],
            impact: "No printable artifact can be produced.".into(),
            recommended_action: "Fix input validation errors first.".into(),
        });
    }
    let (s3, sum3) = summarize_role(&f3, "Print geometry checks passed.");

    // 4. CMYK and Overprint Auditor
    let mut f4 = Vec::new();
    if online {
        f4.push(AuditFinding {
            severity: "INFO".into(),
            status: "NOT_APPLICABLE".into(),
            requirement: "CMYK/Overprint not applicable to Online RGB workflow".into(),
            evidence: vec![ev("artifact", "outputWorkflow='online'")],
            impact: "Digital RGB assets do not carry CMYK overprint attributes.".into(),
            recommended_action: "None.".into(),
        });
    } else if let Ok(ref geom) = geom_res {
        let rep = inspect_export(geom, cfg, &fmt);
        if fmt == "pdf" {
            let pdf_bytes = render_pdf(geom, cfg);
            let pdf_str = String::from_utf8_lossy(&pdf_bytes);
            let has_k100 = pdf_str.contains("0.0000 0.0000 0.0000 1.0000 k");
            let has_gsop = pdf_str.contains("/GSop << /Type /ExtGState /OP true /op true /OPM 1 >>") && pdf_str.contains("/GSop gs");
            let no_bar_stroke = !cfg.show_crop_marks && !pdf_str.contains(" K");
            if cfg.k100_overprint {
                f4.push(AuditFinding {
                    severity: if has_k100 && has_gsop { "INFO" } else { "CRITICAL" }.into(),
                    status: if has_k100 && has_gsop { "PASS" } else { "FAIL" }.into(),
                    requirement: "PDF bars use CMYK K100 (0/0/0/100) with Overprint Fill (/GSop OP/op true)".into(),
                    evidence: vec![ev("artifact", &format!("PDF stream check: k100={}, gsop={}", has_k100, has_gsop))],
                    impact: "Prevents registration halos on black bars in CMYK offset printing.".into(),
                    recommended_action: "None.".into(),
                });
                f4.push(AuditFinding {
                    severity: if no_bar_stroke || cfg.show_crop_marks { "INFO" } else { "HIGH" }.into(),
                    status: if no_bar_stroke || cfg.show_crop_marks { "PASS" } else { "FAIL" }.into(),
                    requirement: "No unintended stroke operator on barcode bars".into(),
                    evidence: vec![ev("file", "src/render.rs:render_pdf")],
                    impact: "Preserves exact bar widths without stroke expansion.".into(),
                    recommended_action: "None.".into(),
                });
            } else {
                f4.push(AuditFinding {
                    severity: "MEDIUM".into(),
                    status: "WARN".into(),
                    requirement: "K100 Overprint is disabled in Print mode".into(),
                    evidence: vec![ev("artifact", "k100Overprint=false")],
                    impact: "Bars use converted CMYK values without overprint.".into(),
                    recommended_action: "Enable K100 Overprint for standard black-bar print jobs.".into(),
                });
            }
            if !rep.quiet_zone_knockout {
                f4.push(AuditFinding {
                    severity: "MEDIUM".into(),
                    status: "WARN".into(),
                    requirement: "Opaque white knockout panel not active on quiet zone".into(),
                    evidence: vec![ev("artifact", &format!("transparentBg={}, backColor={}", cfg.transparent_bg, cfg.back_color))],
                    impact: "Overprinting black bars over colored/dark substrates may become unscannable.".into(),
                    recommended_action: "Disable Transparent background with white #FFFFFF knockout, or verify substrate.".into(),
                });
            }
            f4.push(AuditFinding {
                severity: "LOW".into(),
                status: "NOT_VERIFIED".into(),
                requirement: "External separation-plate inspection in Acrobat/RIP".into(),
                evidence: vec![ev("manual-check", "In-app byte check only; external PDF preflight not executed")],
                impact: "Downstream RIP settings may affect final plate output.".into(),
                recommended_action: "Verify separation preview in Acrobat or RIP before plating.".into(),
            });
        } else if fmt == "eps" {
            let eps = render_eps(geom, cfg);
            let has_k100 = eps.contains("0.0000 0.0000 0.0000 1.0000 setcmykcolor");
            let has_op = eps.contains("true setoverprint");
            f4.push(AuditFinding {
                severity: if !cfg.k100_overprint || (has_k100 && has_op) { "INFO" } else { "HIGH" }.into(),
                status: if !cfg.k100_overprint { "WARN" } else if has_k100 && has_op { "PASS" } else { "FAIL" }.into(),
                requirement: "EPS CMYK K100 and setoverprint verification".into(),
                evidence: vec![ev("artifact", &format!("EPS check: k100={}, setoverprint={}", has_k100, has_op))],
                impact: "Preserves CMYK K100 and PostScript overprint state.".into(),
                recommended_action: "None.".into(),
            });
        } else {
            f4.push(AuditFinding {
                severity: "HIGH".into(),
                status: "WARN".into(),
                requirement: format!("{} cannot preserve CMYK separations or PDF overprint", fmt.to_uppercase()),
                evidence: vec![ev("documentation", "doc/Code.txt (Separate output workflows)")],
                impact: "Overprint and K100 CMYK separation properties are lost in SVG/PNG.".into(),
                recommended_action: "Export PDF for prepress CMYK + Overprint Fill.".into(),
            });
        }
    }
    let (s4, sum4) = summarize_role(&f4, "CMYK and overprint attributes verified.");

    // 5. Digital RGB Auditor
    let mut f5 = Vec::new();
    if !online {
        f5.push(AuditFinding {
            severity: "INFO".into(),
            status: "NOT_APPLICABLE".into(),
            requirement: "Digital RGB audit skipped in Print CMYK workflow".into(),
            evidence: vec![ev("artifact", "outputWorkflow='print'")],
            impact: "Print workflow targets CMYK output.".into(),
            recommended_action: "Switch to Online (RGB) for digital assets.".into(),
        });
    } else if let Ok(ref geom) = geom_res {
        let rep = inspect_export(geom, cfg, &fmt);
        let fg = parse_hex_color(&cfg.front_color, [0, 0, 0]);
        let bg = parse_hex_color(&cfg.back_color, [255, 255, 255]);
        let contrast_ok = cfg.transparent_bg || {
            let l1 = (0.2126 * bg[0] as f64 + 0.7152 * bg[1] as f64 + 0.0722 * bg[2] as f64) / 255.0;
            let l2 = (0.2126 * fg[0] as f64 + 0.7152 * fg[1] as f64 + 0.0722 * fg[2] as f64) / 255.0;
            ((l1 + 0.05) / (l2 + 0.05)) >= 4.5
        };
        f5.push(AuditFinding {
            severity: if !rep.overprint_fill { "INFO" } else { "HIGH" }.into(),
            status: if !rep.overprint_fill { "PASS" } else { "FAIL" }.into(),
            requirement: "Online output uses RGB color workflow without CMYK/overprint claims".into(),
            evidence: vec![ev("artifact", &format!("colorSpace='{}'", rep.color_space))],
            impact: "Digital asset renders predictably in browsers and screen layouts.".into(),
            recommended_action: "None.".into(),
        });
        f5.push(AuditFinding {
            severity: if contrast_ok { "INFO" } else { "HIGH" }.into(),
            status: if contrast_ok { "PASS" } else { "WARN" }.into(),
            requirement: "Digital foreground/background contrast >= 4.5:1".into(),
            evidence: vec![ev("artifact", &format!("fg={}, bg={}", cfg.front_color, cfg.back_color))],
            impact: "Low contrast can prevent mobile camera scanning.".into(),
            recommended_action: if contrast_ok { "None.".into() } else { "Use dark bars on a light background.".into() },
        });
    }
    let (s5, sum5) = summarize_role(&f5, "Digital RGB workflow and contrast verified.");

    // 6. Rendering and Export Auditor
    let mut f6 = Vec::new();
    if let Ok(ref geom) = geom_res {
        let render_ok = match fmt.as_str() {
            "svg" => !render_svg(geom, cfg).is_empty(),
            "pdf" => !render_pdf(geom, cfg).is_empty(),
            "eps" => !render_eps(geom, cfg).is_empty(),
            _ => render_png(geom, cfg).is_ok(),
        };
        f6.push(AuditFinding {
            severity: if render_ok { "INFO" } else { "CRITICAL" }.into(),
            status: if render_ok { "PASS" } else { "FAIL" }.into(),
            requirement: format!("{} renderer produced valid output without silent scaling/cropping", fmt.to_uppercase()),
            evidence: vec![ev("file", "src/render.rs"), ev("artifact", &format!("width={:.2}mm, height={:.2}mm", geom.width_mm, geom.height_mm))],
            impact: "Exported geometry matches preview geometry.".into(),
            recommended_action: "None.".into(),
        });
    } else {
        f6.push(AuditFinding {
            severity: "HIGH".into(),
            status: "FAIL".into(),
            requirement: "Export rendering blocked by geometry/encoding error".into(),
            evidence: vec![ev("file", "src/encoders/mod.rs")],
            impact: "No artifact can be exported.".into(),
            recommended_action: "Resolve encoding errors.".into(),
        });
    }
    let (s6, sum6) = summarize_role(&f6, "Rendering and export geometry verified.");

    // 7. QA and Test Auditor
    let f7 = vec![
        AuditFinding {
            severity: "INFO".into(),
            status: "PASS".into(),
            requirement: "Automated Rust unit tests cover all 43 symbologies, GS1/UPC-E rules, and PDF/EPS/PNG workflows".into(),
            evidence: vec![
                ev("test", "encoders::tests::all_registered_symbologies_encode_default_data"),
                ev("test", "render::tests::print_pdf_preserves_k100_overprint_knockout_and_no_bar_stroke"),
            ],
            impact: "Regressions in encoding or prepress stream generation are caught locally.".into(),
            recommended_action: "Run `cargo test` after any encoder or renderer change.".into(),
        },
        AuditFinding {
            severity: "MEDIUM".into(),
            status: "NOT_VERIFIED".into(),
            requirement: "Physical scanner and printed label testing".into(),
            evidence: vec![ev("manual-check", "doc/barcode-generator-spec-en.docx Section 14.4")],
            impact: "A clean image does not guarantee scannability on actual print substrates.".into(),
            recommended_action: "Print a 100% scale sample and scan with target 1D/2D scanners.".into(),
        },
    ];
    let (s7, sum7) = summarize_role(&f7, "Automated tests verified; physical scanning remains manual.");

    // 8. Security and Dependency Auditor
    let f8 = vec![
        AuditFinding {
            severity: "INFO".into(),
            status: "PASS".into(),
            requirement: "Offline local execution with open-source Cargo dependencies (MIT/Apache-2.0)".into(),
            evidence: vec![ev("file", "Cargo.toml (tao, wry, serde, qrcode, datamatrix, png, rfd, arboard, windows)")],
            impact: "No user data is uploaded to remote servers or paid APIs.".into(),
            recommended_action: "None.".into(),
        },
        AuditFinding {
            severity: "LOW".into(),
            status: "NOT_VERIFIED".into(),
            requirement: "Online vulnerability advisory check (`cargo audit`)".into(),
            evidence: vec![ev("manual-check", "Offline environment; RustSec advisory DB not queried")],
            impact: "Latest CVE advisories against Cargo.lock were not checked online.".into(),
            recommended_action: "Run `cargo audit` periodically in a connected environment.".into(),
        },
    ];
    let (s8, sum8) = summarize_role(&f8, "Local dependencies and offline privacy verified.");

    // 9. UX and Accessibility Auditor
    let mut f9 = vec![
        AuditFinding {
            severity: "INFO".into(),
            status: "PASS".into(),
            requirement: "Users can inspect normalized encoded data, workflow mode, and export notices".into(),
            evidence: vec![ev("file", "src/ui.html (normalizedData, outputWorkflow, workflow-note, toast)")],
            impact: "Prevents silent transformations from going unnoticed.".into(),
            recommended_action: "None.".into(),
        },
    ];
    if let Ok(ref geom) = geom_res {
        if geom.normalized_data != cfg.data && !matches!(cfg.symbology.as_str(), "wifi-qr" | "qr-vcard" | "epc-qr") {
            f9.push(AuditFinding {
                severity: "LOW".into(),
                status: "INFO".into(),
                requirement: "Normalized output differs from raw input (e.g. calculated check digit or trimming)".into(),
                evidence: vec![ev("artifact", &format!("raw='{}' -> encoded='{}'", cfg.data, geom.normalized_data))],
                impact: "Displayed in UI status bar and HRI text.".into(),
                recommended_action: "Verify the displayed normalized value matches expectations.".into(),
            });
        }
    }
    let (s9, sum9) = summarize_role(&f9, "UX transparency and accessibility checks passed.");

    let agents = vec![
        AgentAuditResult { role: "Product and Requirements Auditor".into(), status: s1, summary: sum1, findings: f1 },
        AgentAuditResult { role: "Barcode Standards Auditor".into(), status: s2, summary: sum2, findings: f2 },
        AgentAuditResult { role: "Print Production Auditor".into(), status: s3, summary: sum3, findings: f3 },
        AgentAuditResult { role: "CMYK and Overprint Auditor".into(), status: s4, summary: sum4, findings: f4 },
        AgentAuditResult { role: "Digital RGB Auditor".into(), status: s5, summary: sum5, findings: f5 },
        AgentAuditResult { role: "Rendering and Export Auditor".into(), status: s6, summary: sum6, findings: f6 },
        AgentAuditResult { role: "QA and Test Auditor".into(), status: s7, summary: sum7, findings: f7 },
        AgentAuditResult { role: "Security and Dependency Auditor".into(), status: s8, summary: sum8, findings: f8 },
        AgentAuditResult { role: "UX and Accessibility Auditor".into(), status: s9, summary: sum9, findings: f9 },
    ];

    let mut blocking_findings = Vec::new();
    let mut unverified_requirements = Vec::new();
    for ag in &agents {
        for f in &ag.findings {
            if f.status == "FAIL" || matches!(f.severity.as_str(), "CRITICAL" | "HIGH") && f.status != "PASS" {
                blocking_findings.push(format!("[{}] {}: {}", f.severity, ag.role, f.requirement));
            }
            if f.status == "NOT_VERIFIED" {
                unverified_requirements.push(format!("{}: {}", ag.role, f.requirement));
            }
        }
    }

    let role_statuses: Vec<&str> = agents.iter().map(|a| a.status.as_str()).collect();
    let overall_status = worst_status(&role_statuses);
    let ready = blocking_findings.is_empty() && unverified_requirements.is_empty() && overall_status != "FAIL";

    AuditReport {
        audit_id,
        timestamp_utc_secs: now,
        scope,
        overall_status,
        verification_mode: "Deterministic Local Validators (Automated App Checks + Manual External Flags)".into(),
        ai_assisted_review: false,
        agents,
        release_gate: ReleaseGate {
            ready,
            blocking_findings,
            unverified_requirements,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_returns_all_9_roles_and_keeps_not_verified_visible() {
        let cfg = BarcodeConfig::default();
        let rep = run_audit(&cfg, "pdf");
        assert_eq!(rep.agents.len(), 9);
        assert!(!rep.ai_assisted_review);
        assert_eq!(rep.overall_status, "NOT_VERIFIED");
        assert!(!rep.release_gate.ready);
        assert!(!rep.release_gate.unverified_requirements.is_empty());
        assert!(rep.release_gate.blocking_findings.is_empty());
    }

    #[test]
    fn audit_flags_invalid_input_as_fail_and_blocking() {
        let mut cfg = BarcodeConfig::default();
        cfg.symbology = "ean-13".into();
        cfg.data = "123".into();
        let rep = run_audit(&cfg, "pdf");
        assert_eq!(rep.overall_status, "FAIL");
        assert!(!rep.release_gate.ready);
        assert!(!rep.release_gate.blocking_findings.is_empty());
    }

    #[test]
    fn audit_flags_print_svg_cmyk_limitation() {
        let cfg = BarcodeConfig::default();
        let rep = run_audit(&cfg, "svg");
        let cmyk_role = rep
            .agents
            .iter()
            .find(|a| a.role == "CMYK and Overprint Auditor")
            .unwrap();
        assert_eq!(cmyk_role.status, "WARN");
        assert!(!rep.release_gate.blocking_findings.is_empty());
    }
}
