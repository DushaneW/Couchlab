//! Markdown and JSON reports with redaction on by default.

use crate::bench::{BenchResult, Evidence};
use crate::diagnosis::{Diagnosis, findings, observed_fields};
use crate::stats::{Summary, Verdict, compare};
use std::fmt::Write;

#[derive(Debug, Clone, Copy, Default)]
pub struct ReportOptions {
    /// Include serial numbers, IP/MAC addresses and third-party package names.
    pub include_identifiers: bool,
}

const LIMITATIONS: &[&str] = &[
    "Only information exposed to `adb shell` without root is collected; temperatures, CPU frequencies and per-app \
     battery or network statistics are not read.",
    "Cold-launch times come from `am start -W` (the framework's own measurement until the first frame). They \
     depend on what else the TV is doing; compare runs taken under similar conditions.",
    "Connection round-trip times are measured on the computer and include USB or Wi-Fi transport.",
    "Comparisons use a conservative interquartile-range rule, not a significance test. 'No clear difference' \
     means the data does not support a claim either way.",
];

fn evidence_label(e: Evidence) -> &'static str {
    match e {
        Evidence::OsReported => "OS-reported",
        Evidence::HostTimed => "host-timed",
        Evidence::RendererCounters => "renderer counters",
    }
}

fn fmt_summary(s: &Summary, unit: &str) -> String {
    let mut out = format!(
        "median {:.0} {unit} (IQR {:.0}–{:.0}, range {:.0}–{:.0}, n = {})",
        s.median, s.q1, s.q3, s.min, s.max, s.n
    );
    if let Some(p90) = s.p90 {
        let _ = write!(out, ", p90 {p90:.0} {unit}");
    }
    out
}

pub fn markdown(d: &Diagnosis, opts: ReportOptions) -> String {
    let mut md = String::new();
    let _ = writeln!(md, "# Couchlab diagnostic report\n");
    let _ = writeln!(md, "- Generated: {} (Couchlab {})", d.created, d.couchlab_version);
    let _ = writeln!(md, "- Device: {}", d.device_model);
    let _ = writeln!(
        md,
        "- Identifiers: {}\n",
        if opts.include_identifiers {
            "included at the user's request"
        } else {
            "redacted (serials, network addresses, third-party package names)"
        }
    );

    md.push_str("## Device\n\n| Field | Value | Source |\n|---|---|---|\n");
    for (key, value, note) in observed_fields(&d.inventory) {
        let (value, note) = match value {
            Some(v) => (v, note),
            None => ("Unavailable".to_string(), note),
        };
        let _ = writeln!(md, "| {} | {} | {} |", key, cell(&value), cell(&note));
    }
    if opts.include_identifiers {
        if let Some(s) = d.inventory.get("serial").and_then(|s| s.as_str()) {
            let _ = writeln!(md, "| serial | {} | adb |", cell(s));
        }
    }

    md.push_str("\n## Measurements\n\n");
    if d.results.is_empty() {
        md.push_str("No measurements were taken.\n");
    }
    for r in &d.results {
        match r {
            BenchResult::AppLaunch { package, evidence, samples, summary, failures, non_cold_runs, .. } => {
                let _ = writeln!(md, "### Cold launch: {package}\n");
                let _ = writeln!(
                    md,
                    "Method: `am force-stop`, 1.5 s pause, `am start -W`; one warm-up launch discarded. Evidence: {}.\n",
                    evidence_label(*evidence)
                );
                match summary {
                    Some(s) => {
                        let _ = writeln!(md, "- Result: {}", fmt_summary(s, "ms"));
                    }
                    None => md.push_str("- Result: no successful launches\n"),
                }
                let raw: Vec<String> = samples.iter().map(|s| s.total_ms.to_string()).collect();
                let _ = writeln!(md, "- Samples (ms): {}", if raw.is_empty() { "—".into() } else { raw.join(", ") });
                if *non_cold_runs > 0 {
                    let _ = writeln!(md, "- {non_cold_runs} run(s) were not reported as COLD");
                }
                if !failures.is_empty() {
                    let _ = writeln!(md, "- Failed attempts: {}", failures.len());
                }
                md.push('\n');
            }
            BenchResult::ShellRoundTrip { evidence, summary, host_overhead_ms, .. } => {
                let _ = writeln!(
                    md,
                    "### Connection round trip (`adb shell true`)\n\nEvidence: {}.\n",
                    evidence_label(*evidence)
                );
                if let Some(s) = summary {
                    let _ = writeln!(md, "- Result: {}", fmt_summary(s, "ms"));
                }
                if let Some(h) = host_overhead_ms {
                    let _ = writeln!(md, "- Of this, starting adb on this computer (`adb version`): median {h:.0} ms");
                }
                md.push('\n');
            }
            BenchResult::MemorySnapshot { mem_total_kb, mem_available_kb, process_count, evidence } => {
                let _ =
                    writeln!(md, "### Memory snapshot\n\nEvidence: {}, single sample.\n", evidence_label(*evidence));
                let mb = |v: &Option<u64>| v.map_or("unavailable".into(), |k| format!("{} MB", k / 1024));
                let _ = writeln!(md, "- MemTotal: {}", mb(mem_total_kb));
                let _ = writeln!(md, "- MemAvailable: {}", mb(mem_available_kb));
                let _ =
                    writeln!(md, "- Processes: {}\n", process_count.map_or("unavailable".into(), |c| c.to_string()));
            }
            BenchResult::AmbientRender { evidence, duration_s, frames, pss_kb } => {
                let _ = writeln!(
                    md,
                    "### Ambient scene rendering\n\nCouchlab's 'Low Tide' scene for {duration_s} s. Evidence: {}.\n",
                    evidence_label(*evidence)
                );
                let _ = writeln!(
                    md,
                    "- Frames: {} rendered, {} janky ({:.1}%)",
                    frames.total_frames, frames.janky_frames, frames.janky_pct
                );
                let pct = |v: Option<u64>| v.map_or("—".into(), |x| format!("{x} ms"));
                let _ = writeln!(
                    md,
                    "- Frame time: p50 {}, p90 {}, p99 {}",
                    pct(frames.p50_ms),
                    pct(frames.p90_ms),
                    pct(frames.p99_ms)
                );
                let _ = writeln!(
                    md,
                    "- App memory (PSS): {}\n",
                    pss_kb.map_or("unavailable".into(), |k| format!("{} MB", k / 1024))
                );
            }
            BenchResult::Navigation { evidence, key_events, frames } => {
                let _ = writeln!(
                    md,
                    "### Navigation on the Couchlab home screen\n\n{key_events} D-pad key events on Couchlab's own \
                     home screen; a proxy for menu smoothness on this TV, not a measurement of other apps. \
                     Evidence: {}.\n",
                    evidence_label(*evidence)
                );
                let pct = |v: Option<u64>| v.map_or("—".into(), |x| format!("{x} ms"));
                let _ = writeln!(
                    md,
                    "- Frames: {} rendered, {} janky ({:.1}%)\n- Frame time: p50 {}, p90 {}, p99 {}\n",
                    frames.total_frames,
                    frames.janky_frames,
                    frames.janky_pct,
                    pct(frames.p50_ms),
                    pct(frames.p90_ms),
                    pct(frames.p99_ms)
                );
            }
        }
    }
    if let Some(scan) = &d.scan {
        scan_markdown(&mut md, scan);
    }
    if !d.errors.is_empty() {
        md.push_str("### Not measured\n\n");
        for e in &d.errors {
            let _ = writeln!(md, "- {}", e);
        }
        md.push('\n');
    }

    md.push_str("## Findings\n\n");
    let f = findings(d);
    if f.is_empty() {
        md.push_str(
            "No rule matched. This does not mean the TV has no problems; Couchlab checks only what it measured.\n\n",
        );
    }
    for x in f {
        let _ = writeln!(
            md,
            "- **{}** ({:?}, confidence {:?})  \n  Evidence: {}  \n  Suggested action: {}",
            x.title, x.severity, x.confidence, x.evidence, x.action
        );
    }

    md.push_str("\n## Limitations\n\n");
    for l in LIMITATIONS {
        let _ = writeln!(md, "- {l}");
    }

    if opts.include_identifiers { md } else { redact(&md, d) }
}

/// Comparison of two diagnoses of the same device, per comparable benchmark.
pub fn compare_markdown(before: &Diagnosis, after: &Diagnosis) -> String {
    let mut md = format!("## Before / after\n\n- Before: {}\n- After: {}\n\n", before.created, after.created);
    if before.device_fingerprint != after.device_fingerprint {
        md.push_str(
            "> The two runs come from different builds or devices; differences may not be caused by your changes.\n\n",
        );
    }
    md.push_str("| Measurement | Before (median) | After (median) | Change | Verdict |\n|---|---|---|---|---|\n");
    let mut any = false;
    for a in &after.results {
        let Some(b) = before.results.iter().find(|b| b.key() == a.key()) else { continue };
        let (Some(bs), Some(as_)) = (b.comparable_samples(), a.comparable_samples()) else { continue };
        let Some(c) = compare(&bs, &as_, 0.05) else { continue };
        any = true;
        let verdict = match c.verdict {
            Verdict::Lower => "faster",
            Verdict::Higher => "slower",
            Verdict::NoClearDifference => "no clear difference",
            Verdict::Insufficient => "not enough runs",
        };
        let _ = writeln!(
            md,
            "| {} | {:.0} ms | {:.0} ms | {:+.0} ms ({:+.1}%) | {verdict} |",
            a.key(),
            c.before.median,
            c.after.median,
            c.median_delta,
            c.median_delta_pct
        );
    }
    if !any {
        md.push_str("| — | | | | no measurement present in both runs |\n");
    }
    md.push_str("\nMethod: interquartile ranges must not overlap and the median must change by more than 5%.\n");
    redact(&md, after)
}

/// The diagnosis as JSON; redacted the same way as the Markdown report
/// unless identifiers were requested.
pub fn json(d: &Diagnosis, opts: ReportOptions) -> String {
    if opts.include_identifiers {
        return serde_json::to_string_pretty(d).unwrap_or_default();
    }
    // The device key is a hash of the hardware serial: stable across exports, so it identifies the TV.
    let mut shared = d.clone();
    shared.device_key = None;
    redact(&serde_json::to_string_pretty(&shared).unwrap_or_default(), d)
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// `**bold**` and `` `code` `` on already-escaped text.
fn inline(s: &str) -> String {
    let mut out = String::new();
    for (i, part) in s.split("**").enumerate() {
        if i % 2 == 1 {
            out.push_str("<strong>");
        }
        for (j, seg) in part.split('`').enumerate() {
            if j % 2 == 1 {
                let _ = write!(out, "<code>{seg}</code>");
            } else {
                out.push_str(seg);
            }
        }
        if i % 2 == 1 {
            out.push_str("</strong>");
        }
    }
    out
}

/// Renders the Markdown subset Couchlab itself writes. Everything is escaped
/// first; the output contains no scripts, links or external resources.
pub fn markdown_to_html(md: &str) -> String {
    let mut html = String::new();
    let lines: Vec<&str> = md.lines().collect();
    let mut i = 0;
    let mut in_list = false;
    let close_list = |html: &mut String, in_list: &mut bool| {
        if *in_list {
            html.push_str("</ul>\n");
            *in_list = false;
        }
    };
    while i < lines.len() {
        let l = lines[i];
        if l.starts_with('|') {
            close_list(&mut html, &mut in_list);
            let mut rows = Vec::new();
            while i < lines.len() && lines[i].starts_with('|') {
                rows.push(lines[i]);
                i += 1;
            }
            let cells = |r: &str| -> Vec<String> {
                r.trim().trim_matches('|').split(" | ").map(|c| inline(&escape_html(c.trim()))).collect()
            };
            html.push_str("<table><thead><tr>");
            for c in cells(rows[0]) {
                let _ = write!(html, "<th>{c}</th>");
            }
            html.push_str("</tr></thead><tbody>");
            for r in rows.iter().skip(2) {
                html.push_str("<tr>");
                for c in cells(r) {
                    let _ = write!(html, "<td>{}</td>", c.replace("\\|", "|"));
                }
                html.push_str("</tr>");
            }
            html.push_str("</tbody></table>\n");
            continue;
        }
        let text = |s: &str| inline(&escape_html(s.trim_end_matches("  ")));
        if let Some(h) = l.strip_prefix("### ") {
            close_list(&mut html, &mut in_list);
            let _ = writeln!(html, "<h3>{}</h3>", text(h));
        } else if let Some(h) = l.strip_prefix("## ") {
            close_list(&mut html, &mut in_list);
            let _ = writeln!(html, "<h2>{}</h2>", text(h));
        } else if let Some(h) = l.strip_prefix("# ") {
            close_list(&mut html, &mut in_list);
            let _ = writeln!(html, "<h1>{}</h1>", text(h));
        } else if let Some(item) = l.strip_prefix("- ") {
            if !in_list {
                html.push_str("<ul>\n");
                in_list = true;
            }
            let mut body = text(item);
            // Continuation lines ("  Evidence: ...") belong to the item.
            while i + 1 < lines.len() && lines[i + 1].starts_with("  ") && !lines[i + 1].trim().is_empty() {
                i += 1;
                let _ = write!(body, "<br>{}", text(lines[i].trim()));
            }
            let _ = writeln!(html, "<li>{body}</li>");
        } else if let Some(q) = l.strip_prefix("> ") {
            close_list(&mut html, &mut in_list);
            let _ = writeln!(html, "<p class=\"note\">{}</p>", text(q));
        } else if !l.trim().is_empty() {
            close_list(&mut html, &mut in_list);
            let _ = writeln!(html, "<p>{}</p>", text(l));
        }
        i += 1;
    }
    close_list(&mut html, &mut in_list);
    html
}

const HTML_STYLE: &str = "body{font:16px/1.5 system-ui,sans-serif;max-width:60rem;margin:2rem auto;padding:0 1rem;color:#1c2433}\
table{border-collapse:collapse;width:100%;margin:.5rem 0 1rem}th,td{text-align:left;padding:4px 8px;border-bottom:1px solid #d5dbe3;vertical-align:top}\
code{font-family:ui-monospace,Consolas,monospace;font-size:.9em}.note{border-left:4px solid #c98a1c;padding-left:.75rem}\
h1{font-size:1.6rem}h2{font-size:1.3rem;margin-top:2rem}h3{font-size:1.1rem}";

/// A standalone HTML page (no scripts, no external resources).
pub fn html_document(title: &str, md: &str) -> String {
    format!(
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{}</title><style>{HTML_STYLE}</style></head><body>\n{}</body></html>\n",
        escape_html(title),
        markdown_to_html(md)
    )
}

pub fn html(d: &Diagnosis, opts: ReportOptions) -> String {
    html_document(&format!("Couchlab report {}", d.created), &markdown(d, opts))
}

/// Two different TVs measured with Couchlab, side by side. Only
/// measurements present in both runs are compared, and a warning is shown
/// when the runs did not measure the same things.
pub fn compare_devices_markdown(a: &Diagnosis, b: &Diagnosis) -> String {
    let mut md = String::from("## Two TVs\n\n");
    if a.device_fingerprint == b.device_fingerprint && a.device_model == b.device_model {
        md.push_str(
            "> Both runs appear to come from the same TV and build; a before/after comparison may suit better.\n\n",
        );
    }
    let keys_a: Vec<String> = a.results.iter().map(|r| r.key()).collect();
    let keys_b: Vec<String> = b.results.iter().map(|r| r.key()).collect();
    let runs = |d: &Diagnosis| -> Vec<usize> {
        d.results
            .iter()
            .filter_map(|r| match r {
                BenchResult::AppLaunch { samples, .. } => Some(samples.len()),
                _ => None,
            })
            .collect()
    };
    let mut differences = Vec::new();
    if keys_a.iter().any(|k| !keys_b.contains(k)) || keys_b.iter().any(|k| !keys_a.contains(k)) {
        differences.push("the runs measured different things; only measurements present in both are compared");
    }
    if runs(a).iter().chain(runs(b).iter()).min() != runs(a).iter().chain(runs(b).iter()).max() {
        differences.push("the number of launches per app differs");
    }
    if a.couchlab_version != b.couchlab_version {
        differences.push("the runs were made with different Couchlab versions");
    }
    if !differences.is_empty() {
        let _ = writeln!(md, "> Scenarios differ: {}.\n", differences.join("; "));
    }
    md.push_str("| Field | TV A | TV B |\n|---|---|---|\n");
    let fa = observed_fields(&a.inventory);
    let fb = observed_fields(&b.inventory);
    for label in ["Model", "TV platform", "Android version", "Memory", "Storage (/data)", "Display", "Chipset platform"]
    {
        let get = |f: &[(String, Option<String>, String)]| {
            f.iter().find(|x| x.0 == label).and_then(|x| x.1.clone()).unwrap_or_else(|| "—".into())
        };
        let _ = writeln!(md, "| {label} | {} | {} |", cell(&get(&fa)), cell(&get(&fb)));
    }
    md.push_str("\n| Measurement | TV A (median) | TV B (median) | Difference | Verdict |\n|---|---|---|---|---|\n");
    let mut any = false;
    for ra in &a.results {
        let Some(rb) = b.results.iter().find(|r| r.key() == ra.key()) else { continue };
        let (Some(sa), Some(sb)) = (ra.comparable_samples(), rb.comparable_samples()) else { continue };
        let Some(c) = compare(&sa, &sb, 0.05) else { continue };
        any = true;
        let verdict = match c.verdict {
            Verdict::Lower => "TV B lower",
            Verdict::Higher => "TV B higher",
            Verdict::NoClearDifference => "no clear difference",
            Verdict::Insufficient => "not enough runs",
        };
        let _ = writeln!(
            md,
            "| {} | {:.0} ms | {:.0} ms | {:+.0} ms ({:+.1}%) | {verdict} |",
            ra.key(),
            c.before.median,
            c.after.median,
            c.median_delta,
            c.median_delta_pct
        );
    }
    if !any {
        md.push_str("| — | | | | no measurement present in both runs |\n");
    }
    md.push_str(
        "\nLower is better for all of these. The same rule as before/after is used: interquartile ranges must not \
         overlap and the median must differ by more than 5%. Different TVs run different software, so a \
         difference shows how they compare, not why.\n",
    );
    // Serials and addresses of both TVs are removed.
    redact(&redact(&md, a), b)
}

/// Biggest apps first, at most 15 rows; the full list is in the JSON export.
pub fn scan_markdown(md: &mut String, scan: &crate::scan::QuickScan) {
    md.push_str("## Storage, memory and start-up apps\n\n");
    for (label, src) in
        [("Storage per app", &scan.sizes), ("Memory per app", &scan.memory), ("Start-up apps", &scan.boot)]
    {
        let _ = writeln!(
            md,
            "- {label}: {}",
            if src.available { src.note.clone() } else { format!("unavailable — {}", src.note) }
        );
    }
    md.push('\n');
    let mut apps: Vec<&crate::scan::AppUsage> = scan.apps.iter().collect();
    apps.sort_by_key(|a| (std::cmp::Reverse(a.total_bytes()), std::cmp::Reverse(a.pss_kb)));
    let mb = |b: Option<u64>| b.map_or("—".to_string(), |b| format!("{:.0} MB", b as f64 / 1e6));
    md.push_str("| App | Kind | Storage | of which cache | Memory now | Starts with TV |\n|---|---|---|---|---|---|\n");
    for a in apps.iter().take(15) {
        let _ = writeln!(
            md,
            "| {} | {} | {} | {} | {} | {} |",
            cell(a.package.as_str()),
            if a.system { "pre-installed" } else { "installed by user" },
            if scan.sizes.available { mb(Some(a.total_bytes())) } else { "—".into() },
            mb(a.cache_bytes),
            a.pss_kb.map_or("—".into(), |k| format!("{} MB", k / 1024)),
            if a.starts_at_boot { "yes" } else { "" }
        );
    }
    md.push('\n');
}

fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

/// Packages that are not pre-installed, in order of first appearance.
/// Unknown (`is_system: None`) counts as third-party.
fn third_party_packages(d: &Diagnosis) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for r in &d.results {
        if let BenchResult::AppLaunch { package, is_system, .. } = r {
            if *is_system != Some(true) && !out.iter().any(|p| p == package.as_str()) {
                out.push(package.to_string());
            }
        }
    }
    for a in d.scan.iter().flat_map(|s| &s.apps) {
        if !a.system && !out.iter().any(|p| p == a.package.as_str()) {
            out.push(a.package.to_string());
        }
    }
    out
}

/// Redaction of everything the report may contain: the device serial,
/// third-party package names (replaced by stable pseudonyms), and IPv4/IPv6
/// and MAC addresses.
pub fn redact(text: &str, d: &Diagnosis) -> String {
    let mut out = text.to_string();
    if let Some(serial) = d.inventory.get("serial").and_then(|s| s.as_str()).filter(|s| s.len() >= 4) {
        out = out.replace(serial, "[serial]");
    }
    let names = third_party_packages(d);
    // Longest first, so `com.a.b.c` is not partially replaced via `com.a.b`.
    let mut order: Vec<usize> = (0..names.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(names[i].len()));
    for i in order {
        out = out.replace(&names[i], &format!("third-party app #{}", i + 1));
    }
    redact_addresses(&out)
}

pub fn redact_addresses(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if let Some(len) =
            match_mac(&chars[i..]).or_else(|| match_ipv4(&chars[i..])).or_else(|| match_ipv6(&chars[i..]))
        {
            let prev_ok =
                i == 0 || !(chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '.' || chars[i - 1] == ':');
            if prev_ok {
                out.push_str("[redacted-address]");
                i += len;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn match_ipv4(c: &[char]) -> Option<usize> {
    let mut i = 0;
    for part in 0..4 {
        let start = i;
        while i < c.len() && c[i].is_ascii_digit() && i - start < 3 {
            i += 1;
        }
        if i == start {
            return None;
        }
        let n: u32 = c[start..i].iter().collect::<String>().parse().ok()?;
        if n > 255 {
            return None;
        }
        if part < 3 {
            if i >= c.len() || c[i] != '.' {
                return None;
            }
            i += 1;
        }
    }
    // Reject version-like strings such as 1.2.3.4.5 and trailing alphanumerics.
    if i < c.len()
        && (c[i].is_ascii_alphanumeric() || (c[i] == '.' && c.get(i + 1).is_some_and(|x| x.is_ascii_digit())))
    {
        return None;
    }
    Some(i)
}

fn match_mac(c: &[char]) -> Option<usize> {
    if c.len() < 17 {
        return None;
    }
    for (i, ch) in c.iter().take(17).enumerate() {
        let ok = if i % 3 == 2 { *ch == ':' || *ch == '-' } else { ch.is_ascii_hexdigit() };
        if !ok {
            return None;
        }
    }
    if c.get(17).is_some_and(|x| x.is_ascii_hexdigit() || *x == ':') {
        return None;
    }
    Some(17)
}

/// Conservative IPv6 matcher: hex groups separated by ':' with at least
/// three colons and at least one non-empty group of letters or digits.
fn match_ipv6(c: &[char]) -> Option<usize> {
    let mut i = 0;
    let mut colons = 0;
    let mut group = 0;
    while i < c.len() && (c[i].is_ascii_hexdigit() || c[i] == ':') {
        if c[i] == ':' {
            colons += 1;
            group = 0;
        } else {
            group += 1;
            if group > 4 {
                return None;
            }
        }
        i += 1;
    }
    if colons >= 3 && i >= 6 && (i >= c.len() || !c[i].is_ascii_alphanumeric()) { Some(i) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_is_escaped_and_script_free() {
        let md = "# Report\n\n- **Title** (x)  \n  Evidence: <script>alert(1)</script> `cmd`\n\n| A | B |\n|---|---|\n| x \\| y | <img src=x onerror=1> |\n\n> note & more\n";
        let h = html_document("t<b>", md);
        assert!(!h.contains("<script>") && !h.contains("<img"), "{h}");
        assert!(h.contains("&lt;script&gt;"));
        assert!(h.contains("<strong>Title</strong>"));
        assert!(h.contains("<br>Evidence:"));
        assert!(h.contains("<code>cmd</code>"));
        assert!(h.contains("<td>x | y</td>"));
        assert!(h.contains("default-src 'none'"));
        assert!(h.contains("<title>t&lt;b&gt;</title>"));
    }

    #[test]
    fn redacts_addresses_not_versions() {
        let s = "tv at 192.168.1.20:5555, mac aa:bb:cc:dd:ee:ff, v6 fe80::1a2b:3c4d:5e6f:7a8b, build 14.0.0.123, \
                 Android 12.1.2.3.4, time 10:30:00";
        let r = redact_addresses(s);
        assert!(!r.contains("192.168"), "{r}");
        assert!(!r.contains("aa:bb"), "{r}");
        assert!(!r.contains("fe80"), "{r}");
        assert!(r.contains("12.1.2.3.4"), "{r}");
        assert!(r.contains("10:30:00"), "{r}");
        assert!(!redact_addresses("256.1.1.1").contains("redacted"));
    }
}
