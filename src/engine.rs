use std::collections::{BTreeMap, HashMap};

use crate::json::escape_json_str;

#[derive(Debug, Clone)]
pub struct AnalyzeOptions {
    pub collapse_recursion: bool,
    pub min_sample_pct: f64,
    pub strip_addresses: bool,
    pub filename: String,
    pub baseline_filename: String,
}

impl Default for AnalyzeOptions {
    fn default() -> Self {
        Self {
            collapse_recursion: true,
            min_sample_pct: 0.25,
            strip_addresses: true,
            filename: "profile.folded".to_string(),
            baseline_filename: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ParsedProfile {
    pub format: String,
    pub stacks: Vec<(Vec<String>, u64)>,
    pub total_samples: u64,
    pub lines_parsed: usize,
    pub lines_skipped: usize,
}

#[derive(Debug, Clone)]
pub struct FlameNode {
    pub id: usize,
    pub name: String,
    pub depth: usize,
    pub start: u64,
    pub value: u64,
    pub self_value: u64,
    pub pct: f64,
    pub self_pct: f64,
    pub baseline_pct: f64,
    pub delta_pct: f64,
    pub subsystem: String,
    pub parent_id: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct FrameStat {
    pub name: String,
    pub subsystem: String,
    pub self_samples: u64,
    pub self_pct: f64,
    pub total_samples: u64,
    pub total_pct: f64,
    pub baseline_total_pct: f64,
    pub delta_total_pct: f64,
    pub call_sites: usize,
}

#[derive(Debug, Clone)]
pub struct SubsystemSlice {
    pub name: String,
    pub samples: u64,
    pub pct: f64,
    pub color: String,
}

#[derive(Debug, Clone)]
pub struct Finding {
    pub severity: String,
    pub code: String,
    pub title: String,
    pub impact_pct: f64,
    pub detail: String,
    pub recommendation: String,
}

#[derive(Debug, Clone)]
pub struct AnalysisResult {
    pub filename: String,
    pub baseline_filename: String,
    pub detected_format: String,
    pub diff_mode: bool,
    pub verdict: String,
    pub health_score: u32,
    pub total_samples: u64,
    pub baseline_total_samples: u64,
    pub unique_stacks: usize,
    pub unique_frames: usize,
    pub max_depth: usize,
    pub lines_parsed: usize,
    pub lines_skipped: usize,
    pub flame_nodes: Vec<FlameNode>,
    pub hotspots: Vec<FrameStat>,
    pub regressions: Vec<FrameStat>,
    pub subsystems: Vec<SubsystemSlice>,
    pub findings: Vec<Finding>,
    pub normalized_folded: String,
    pub svg: String,
    pub markdown_report: String,
}

struct TrieNode {
    name: String,
    total: u64,
    self_samples: u64,
    children: BTreeMap<String, TrieNode>,
}

impl TrieNode {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            total: 0,
            self_samples: 0,
            children: BTreeMap::new(),
        }
    }

    fn insert(&mut self, frames: &[String], count: u64) {
        self.total = self.total.saturating_add(count);
        if frames.is_empty() {
            self.self_samples = self.self_samples.saturating_add(count);
            return;
        }
        let child = self
            .children
            .entry(frames[0].clone())
            .or_insert_with(|| TrieNode::new(&frames[0]));
        child.insert(&frames[1..], count);
    }
}

pub fn classify_subsystem(frame: &str) -> (&'static str, &'static str) {
    let lower = frame.to_ascii_lowercase();
    if lower.contains("alloc")
        || lower.contains("malloc")
        || lower.contains("realloc")
        || lower.contains("calloc")
        || lower.contains("free")
        || lower.contains("jemalloc")
        || lower.contains("mimalloc")
        || lower.contains("raw_vec")
        || lower.contains("vec::reserve")
    {
        ("Memory & Alloc", "#DC2626")
    } else if lower.contains("mutex")
        || lower.contains("futex")
        || lower.contains("rwlock")
        || lower.contains("parking_lot")
        || lower.contains("pthread_mutex")
        || lower.contains("spinlock")
        || lower.contains("condvar")
        || lower.contains("lock_slow")
    {
        ("Locks & Sync", "#D97706")
    } else if lower.contains("kernel")
        || lower.contains("sys_")
        || lower.contains("syscall")
        || lower.contains("vfs_")
        || lower.contains("ext4_")
        || lower.contains("fsync")
        || lower.contains("epoll")
        || lower.contains("do_futex")
    {
        ("Kernel & Syscall", "#7C3AED")
    } else if lower.contains("serde")
        || lower.contains("json")
        || lower.contains("protobuf")
        || lower.contains("prost")
        || lower.contains("regex")
        || lower.contains("bincode")
        || lower.contains("xml")
    {
        ("Parsing & Regex", "#0284C7")
    } else if lower.contains("tls")
        || lower.contains("ssl")
        || lower.contains("rustls")
        || lower.contains("openssl")
        || lower.contains("socket")
        || lower.contains("hyper")
        || lower.contains("sqlx")
        || lower.contains("http")
        || lower.contains("tokio")
        || lower.contains("sha256")
        || lower.contains("crypto")
    {
        ("I/O, Net & TLS", "#0D9488")
    } else {
        ("Application", "#2346FF")
    }
}

fn clean_frame_name(raw: &str, strip_addresses: bool) -> String {
    let mut s = raw.trim().to_string();
    if strip_addresses {
        if let Some(idx) = s.rfind(" (") {
            if s.ends_with(')') {
                s.truncate(idx);
            }
        }
        if let Some(idx) = s.rfind("+0x") {
            s.truncate(idx);
        }
    }
    let trimmed = s.trim();
    if trimmed.is_empty() {
        "[unknown]".to_string()
    } else {
        trimmed.to_string()
    }
}

fn collapse_adjacent_recursion(frames: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(frames.len());
    for f in frames {
        if out.last().map(|prev| prev.as_str()) != Some(f.as_str()) {
            out.push(f);
        }
    }
    out
}

fn looks_like_perf_script(text: &str) -> bool {
    let mut header_hits = 0usize;
    let mut indented_hex_hits = 0usize;
    for line in text.lines().take(60) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !line.starts_with(' ') && !line.starts_with('\t') && trimmed.ends_with(':') {
            header_hits += 1;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(first_tok) = trimmed.split_whitespace().next() {
                if first_tok.len() >= 6 && first_tok.chars().all(|c| c.is_ascii_hexdigit()) {
                    indented_hex_hits += 1;
                }
            }
        }
    }
    header_hits >= 1 && indented_hex_hits >= 2
}

fn looks_like_csv(text: &str) -> bool {
    for line in text.lines().take(10) {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let lower = t.to_ascii_lowercase();
        if lower.starts_with("stack,") || lower.starts_with("frames,") {
            return true;
        }
        if t.contains(';') && t.contains(',') {
            if let Some(last) = t.rsplit(',').next() {
                if last.trim().parse::<u64>().is_ok() {
                    return true;
                }
            }
        }
    }
    false
}

pub fn parse_profile(input: &str, opts: &AnalyzeOptions) -> Result<ParsedProfile, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Profile input is empty. Upload a .folded, perf script, or CSV stack trace.".to_string());
    }

    if looks_like_perf_script(trimmed) {
        return parse_perf_script(trimmed, opts);
    }
    if looks_like_csv(trimmed) {
        return parse_csv_stacks(trimmed, opts);
    }
    parse_folded_stacks(trimmed, opts)
}

fn parse_perf_script(input: &str, opts: &AnalyzeOptions) -> Result<ParsedProfile, String> {
    let mut agg: BTreeMap<Vec<String>, u64> = BTreeMap::new();
    let mut current_frames: Vec<String> = Vec::new();
    let mut current_comm = String::new();
    let mut lines_parsed = 0usize;
    let mut lines_skipped = 0usize;

    let flush_sample = |frames: &mut Vec<String>,
                        comm: &str,
                        agg: &mut BTreeMap<Vec<String>, u64>,
                        collapse_rec: bool| {
        if frames.is_empty() {
            return;
        }
        frames.reverse();
        let mut full = Vec::with_capacity(frames.len() + 1);
        if !comm.is_empty() {
            full.push(comm.to_string());
        }
        full.extend(frames.drain(..));
        let normalized = if collapse_rec {
            collapse_adjacent_recursion(full)
        } else {
            full
        };
        *agg.entry(normalized).or_insert(0) += 1;
    };

    for line in input.lines() {
        if line.trim().is_empty() {
            flush_sample(
                &mut current_frames,
                &current_comm,
                &mut agg,
                opts.collapse_recursion,
            );
            continue;
        }
        if !line.starts_with(' ') && !line.starts_with('\t') {
            if line.trim_start().starts_with('#') {
                continue;
            }
            flush_sample(
                &mut current_frames,
                &current_comm,
                &mut agg,
                opts.collapse_recursion,
            );
            current_comm = line
                .split_whitespace()
                .next()
                .unwrap_or("process")
                .to_string();
            lines_parsed += 1;
        } else {
            let trimmed = line.trim();
            let mut parts = trimmed.splitn(2, char::is_whitespace);
            let first = parts.next().unwrap_or("");
            let rest = parts.next().unwrap_or("").trim();
            if !rest.is_empty() && first.chars().all(|c| c.is_ascii_hexdigit()) {
                current_frames.push(clean_frame_name(rest, opts.strip_addresses));
                lines_parsed += 1;
            } else if !trimmed.is_empty() {
                current_frames.push(clean_frame_name(trimmed, opts.strip_addresses));
                lines_parsed += 1;
            } else {
                lines_skipped += 1;
            }
        }
    }
    flush_sample(
        &mut current_frames,
        &current_comm,
        &mut agg,
        opts.collapse_recursion,
    );

    let total_samples: u64 = agg.values().copied().sum();
    if total_samples == 0 {
        return Err("No valid stack samples found in perf script input.".to_string());
    }
    Ok(ParsedProfile {
        format: "Linux perf script".to_string(),
        stacks: agg.into_iter().collect(),
        total_samples,
        lines_parsed,
        lines_skipped,
    })
}

fn parse_csv_stacks(input: &str, opts: &AnalyzeOptions) -> Result<ParsedProfile, String> {
    let mut agg: BTreeMap<Vec<String>, u64> = BTreeMap::new();
    let mut lines_parsed = 0usize;
    let mut lines_skipped = 0usize;

    for (idx, line) in input.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if idx == 0 && (t.to_ascii_lowercase().starts_with("stack,") || t.to_ascii_lowercase().starts_with("frames,")) {
            continue;
        }
        if let Some(comma) = t.rfind(',') {
            let stack_part = t[..comma].trim().trim_matches('"');
            let count_part = t[comma + 1..].trim().trim_matches('"');
            if let Ok(count) = count_part.parse::<u64>() {
                if count > 0 {
                    let mut frames: Vec<String> = stack_part
                        .split(';')
                        .map(|f| clean_frame_name(f, opts.strip_addresses))
                        .filter(|f| !f.is_empty())
                        .collect();
                    if opts.collapse_recursion {
                        frames = collapse_adjacent_recursion(frames);
                    }
                    if !frames.is_empty() {
                        *agg.entry(frames).or_insert(0) += count;
                        lines_parsed += 1;
                        continue;
                    }
                }
            }
        }
        lines_skipped += 1;
    }

    let total_samples: u64 = agg.values().copied().sum();
    if total_samples == 0 {
        return Err("No valid CSV stack rows found. Expected 'frameA;frameB,count'.".to_string());
    }
    Ok(ParsedProfile {
        format: "CSV Stack Trace".to_string(),
        stacks: agg.into_iter().collect(),
        total_samples,
        lines_parsed,
        lines_skipped,
    })
}

fn parse_folded_stacks(input: &str, opts: &AnalyzeOptions) -> Result<ParsedProfile, String> {
    let mut agg: BTreeMap<Vec<String>, u64> = BTreeMap::new();
    let mut lines_parsed = 0usize;
    let mut lines_skipped = 0usize;

    for line in input.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(ws) = t.rfind(|c: char| c.is_ascii_whitespace()) {
            let stack_part = t[..ws].trim();
            let count_part = t[ws..].trim();
            if let Ok(count) = count_part.parse::<u64>() {
                if count > 0 && !stack_part.is_empty() {
                    let mut frames: Vec<String> = stack_part
                        .split(';')
                        .map(|f| clean_frame_name(f, opts.strip_addresses))
                        .filter(|f| !f.is_empty())
                        .collect();
                    if opts.collapse_recursion {
                        frames = collapse_adjacent_recursion(frames);
                    }
                    if !frames.is_empty() {
                        *agg.entry(frames).or_insert(0) += count;
                        lines_parsed += 1;
                        continue;
                    }
                }
            }
        }
        lines_skipped += 1;
    }

    let total_samples: u64 = agg.values().copied().sum();
    if total_samples == 0 {
        return Err(
            "No valid folded stack lines found. Expected format: 'frameA;frameB;frameC 42' or Linux perf script."
                .to_string(),
        );
    }
    Ok(ParsedProfile {
        format: "Folded Stacks (.folded)".to_string(),
        stacks: agg.into_iter().collect(),
        total_samples,
        lines_parsed,
        lines_skipped,
    })
}

fn compute_frame_totals(profile: &ParsedProfile) -> HashMap<String, (u64, u64, usize)> {
    let mut map: HashMap<String, (u64, u64, usize)> = HashMap::new();
    for (frames, count) in &profile.stacks {
        if let Some(leaf) = frames.last() {
            let entry = map.entry(leaf.clone()).or_insert((0, 0, 0));
            entry.0 = entry.0.saturating_add(*count);
        }
        let mut seen: Vec<&str> = Vec::with_capacity(frames.len());
        for f in frames {
            if !seen.contains(&f.as_str()) {
                seen.push(f.as_str());
                let entry = map.entry(f.clone()).or_insert((0, 0, 0));
                entry.1 = entry.1.saturating_add(*count);
                entry.2 += 1;
            }
        }
    }
    map
}

fn flatten_trie(
    node: &TrieNode,
    depth: usize,
    start: u64,
    parent_id: Option<usize>,
    total_samples: u64,
    min_pct: f64,
    baseline_pcts: &HashMap<String, f64>,
    out: &mut Vec<FlameNode>,
) {
    let pct = if total_samples > 0 {
        (node.total as f64) * 100.0 / (total_samples as f64)
    } else {
        0.0
    };
    if depth > 0 && pct < min_pct {
        return;
    }
    let self_pct = if total_samples > 0 {
        (node.self_samples as f64) * 100.0 / (total_samples as f64)
    } else {
        0.0
    };
    let base_pct = if depth == 0 {
        100.0
    } else {
        *baseline_pcts.get(&node.name).unwrap_or(&0.0)
    };
    let delta_pct = if depth == 0 { 0.0 } else { pct - base_pct };
    let (subsystem, _) = if depth == 0 {
        ("Root", "#0B0E14")
    } else {
        classify_subsystem(&node.name)
    };

    let my_id = out.len();
    out.push(FlameNode {
        id: my_id,
        name: node.name.clone(),
        depth,
        start,
        value: node.total,
        self_value: node.self_samples,
        pct,
        self_pct,
        baseline_pct: base_pct,
        delta_pct,
        subsystem: subsystem.to_string(),
        parent_id,
    });

    let mut cursor = start;
    let mut children: Vec<&TrieNode> = node.children.values().collect();
    children.sort_by(|a, b| b.total.cmp(&a.total).then_with(|| a.name.cmp(&b.name)));
    for child in children {
        flatten_trie(
            child,
            depth + 1,
            cursor,
            Some(my_id),
            total_samples,
            min_pct,
            baseline_pcts,
            out,
        );
        cursor = cursor.saturating_add(child.total);
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn render_svg(
    nodes: &[FlameNode],
    total_samples: u64,
    max_depth: usize,
    diff_mode: bool,
    title: &str,
) -> String {
    let width = 1120.0f64;
    let pad_x = 16.0f64;
    let row_h = 24.0f64;
    let gap = 2.0f64;
    let header_h = 44.0f64;
    let usable_w = width - pad_x * 2.0;
    let height = header_h + ((max_depth + 1) as f64) * (row_h + gap) + 24.0;

    let mut svg = String::with_capacity(nodes.len() * 180 + 1024);
    svg.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {:.0} {:.0}\" width=\"{:.0}\" height=\"{:.0}\" style=\"background:#FFFFFF;font-family:Inter,system-ui,sans-serif\">\n",
        width, height, width, height
    ));
    svg.push_str(&format!(
        "  <text x=\"{:.0}\" y=\"26\" font-size=\"14\" font-weight=\"600\" fill=\"#0B0E14\">{} ({} samples{})</text>\n",
        pad_x,
        xml_escape(title),
        total_samples,
        if diff_mode { " | Differential Mode" } else { "" }
    ));

    let base_y = height - 16.0;
    for node in nodes {
        let x = pad_x + (node.start as f64 / total_samples.max(1) as f64) * usable_w;
        let w = (node.value as f64 / total_samples.max(1) as f64) * usable_w;
        if w < 1.2 {
            continue;
        }
        let y = base_y - ((node.depth + 1) as f64) * (row_h + gap);
        let fill = if node.depth == 0 {
            "#1E293B"
        } else if diff_mode {
            if node.delta_pct >= 5.0 {
                "#DC2626"
            } else if node.delta_pct >= 1.5 {
                "#EA580C"
            } else if node.delta_pct <= -5.0 {
                "#1D4ED8"
            } else if node.delta_pct <= -1.5 {
                "#0284C7"
            } else {
                "#64748B"
            }
        } else {
            classify_subsystem(&node.name).1
        };

        let title_str = if diff_mode && node.depth > 0 {
            format!(
                "{} | {:.1}% ({} samples, self {:.1}%, delta {:+.1}%)",
                node.name, node.pct, node.value, node.self_pct, node.delta_pct
            )
        } else {
            format!(
                "{} | {:.1}% ({} samples, self {:.1}%)",
                node.name, node.pct, node.value, node.self_pct
            )
        };

        svg.push_str(&format!(
            "  <g><title>{}</title><rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"2\" fill=\"{}\" fill-opacity=\"0.88\" stroke=\"#FFFFFF\" stroke-width=\"1\"/>",
            xml_escape(&title_str),
            x,
            y,
            (w - 0.8).max(1.0),
            row_h,
            fill
        ));
        if w >= 52.0 {
            let max_chars = ((w - 10.0) / 6.8).floor() as usize;
            let label = if node.name.len() > max_chars && max_chars > 3 {
                format!("{}...", &node.name[..max_chars - 3])
            } else {
                node.name.clone()
            };
            svg.push_str(&format!(
                "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"11\" font-weight=\"500\" fill=\"#FFFFFF\">{}</text>",
                x + 5.0,
                y + 15.5,
                xml_escape(&label)
            ));
        }
        svg.push_str("</g>\n");
    }
    svg.push_str("</svg>\n");
    svg
}

pub fn analyze(
    primary_input: &str,
    baseline_input: Option<&str>,
    opts: &AnalyzeOptions,
) -> Result<AnalysisResult, String> {
    let primary = parse_profile(primary_input, opts)?;
    let baseline = match baseline_input {
        Some(b) if !b.trim().is_empty() => Some(parse_profile(b, opts)?),
        _ => None,
    };
    let diff_mode = baseline.is_some();

    let mut baseline_pcts: HashMap<String, f64> = HashMap::new();
    let baseline_total_samples = if let Some(ref base) = baseline {
        let base_map = compute_frame_totals(base);
        for (name, (_self_s, tot_s, _sites)) in base_map {
            let pct = (tot_s as f64) * 100.0 / (base.total_samples.max(1) as f64);
            baseline_pcts.insert(name, pct);
        }
        base.total_samples
    } else {
        0
    };

    let mut root = TrieNode::new("all");
    let mut max_depth = 0usize;
    for (frames, count) in &primary.stacks {
        if frames.len() > max_depth {
            max_depth = frames.len();
        }
        root.insert(frames, *count);
    }

    let mut flame_nodes = Vec::new();
    flatten_trie(
        &root,
        0,
        0,
        None,
        primary.total_samples,
        opts.min_sample_pct,
        &baseline_pcts,
        &mut flame_nodes,
    );

    let frame_map = compute_frame_totals(&primary);
    let mut hotspots: Vec<FrameStat> = frame_map
        .iter()
        .map(|(name, &(self_s, tot_s, call_sites))| {
            let self_pct = (self_s as f64) * 100.0 / (primary.total_samples.max(1) as f64);
            let total_pct = (tot_s as f64) * 100.0 / (primary.total_samples.max(1) as f64);
            let base_pct = *baseline_pcts.get(name).unwrap_or(&0.0);
            let (subsystem, _) = classify_subsystem(name);
            FrameStat {
                name: name.clone(),
                subsystem: subsystem.to_string(),
                self_samples: self_s,
                self_pct,
                total_samples: tot_s,
                total_pct,
                baseline_total_pct: base_pct,
                delta_total_pct: if diff_mode { total_pct - base_pct } else { 0.0 },
                call_sites,
            }
        })
        .collect();

    hotspots.sort_by(|a, b| {
        b.self_samples
            .cmp(&a.self_samples)
            .then_with(|| b.total_samples.cmp(&a.total_samples))
            .then_with(|| a.name.cmp(&b.name))
    });

    let mut regressions: Vec<FrameStat> = if diff_mode {
        let mut r: Vec<FrameStat> = hotspots
            .iter()
            .filter(|h| h.delta_total_pct.abs() >= 0.5)
            .cloned()
            .collect();
        r.sort_by(|a, b| {
            b.delta_total_pct
                .partial_cmp(&a.delta_total_pct)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        r
    } else {
        Vec::new()
    };
    regressions.truncate(20);

    let mut sub_counts: BTreeMap<String, (u64, String)> = BTreeMap::new();
    for (frames, count) in &primary.stacks {
        if let Some(leaf) = frames.last() {
            let (sub, color) = classify_subsystem(leaf);
            let entry = sub_counts
                .entry(sub.to_string())
                .or_insert_with(|| (0, color.to_string()));
            entry.0 = entry.0.saturating_add(*count);
        }
    }
    let mut subsystems: Vec<SubsystemSlice> = sub_counts
        .into_iter()
        .map(|(name, (samples, color))| SubsystemSlice {
            name,
            samples,
            pct: (samples as f64) * 100.0 / (primary.total_samples.max(1) as f64),
            color,
        })
        .collect();
    subsystems.sort_by(|a, b| b.samples.cmp(&a.samples));

    let mut findings: Vec<Finding> = Vec::new();
    let mut penalty: i32 = 0;

    let sub_pct = |target: &str| -> f64 {
        subsystems
            .iter()
            .find(|s| s.name == target)
            .map(|s| s.pct)
            .unwrap_or(0.0)
    };

    let alloc_pct = sub_pct("Memory & Alloc");
    if alloc_pct >= 15.0 {
        let sev = if alloc_pct >= 30.0 { "CRITICAL" } else { "WARNING" };
        penalty += if alloc_pct >= 30.0 { 30 } else { 18 };
        findings.push(Finding {
            severity: sev.to_string(),
            code: "ALLOC_THRASH".to_string(),
            title: format!("Heap allocation pressure ({:.1}% self CPU)", alloc_pct),
            impact_pct: alloc_pct,
            detail: "A high fraction of leaf CPU samples land inside heap allocators (malloc/realloc/__rdl_alloc/Vec::reserve).".to_string(),
            recommendation: "Pre-allocate buffers with Vec::with_capacity, reuse scratch buffers across requests, or switch to zero-copy deserialization (&str / Cow<str>).".to_string(),
        });
    }

    let lock_pct = sub_pct("Locks & Sync");
    if lock_pct >= 10.0 {
        let sev = if lock_pct >= 25.0 { "CRITICAL" } else { "WARNING" };
        penalty += if lock_pct >= 25.0 { 28 } else { 16 };
        findings.push(Finding {
            severity: sev.to_string(),
            code: "LOCK_CONTENTION".to_string(),
            title: format!("Mutex / futex lock contention ({:.1}% self CPU)", lock_pct),
            impact_pct: lock_pct,
            detail: "Threads are spending substantial time parked or spinning inside mutex/futex primitives.".to_string(),
            recommendation: "Reduce critical-section scope, shard hot maps (e.g., DashMap or per-core partitions), or replace coarse Mutex with RwLock / atomic counters.".to_string(),
        });
    }

    let kernel_pct = sub_pct("Kernel & Syscall");
    if kernel_pct >= 18.0 {
        penalty += 16;
        findings.push(Finding {
            severity: "WARNING".to_string(),
            code: "SYSCALL_OVERHEAD".to_string(),
            title: format!("Elevated kernel & syscall time ({:.1}% self CPU)", kernel_pct),
            impact_pct: kernel_pct,
            detail: "Frequent kernel transitions (fsync, epoll, VFS, or futex) are dominating leaf execution.".to_string(),
            recommendation: "Batch small writes with BufWriter, use group-commit WAL flushing, and minimize per-record syscalls.".to_string(),
        });
    }

    let regex_new_pct: f64 = hotspots
        .iter()
        .filter(|h| {
            let l = h.name.to_ascii_lowercase();
            l.contains("regex::new") || l.contains("regex_syntax") || l.contains("dfa::build")
        })
        .map(|h| h.total_pct)
        .fold(0.0f64, f64::max);
    if regex_new_pct >= 5.0 {
        penalty += 22;
        findings.push(Finding {
            severity: "CRITICAL".to_string(),
            code: "HOT_REGEX_COMPILE".to_string(),
            title: format!("Regex compiled on hot path ({:.1}% inclusive)", regex_new_pct),
            impact_pct: regex_new_pct,
            detail: "Regex construction or DFA compilation appears inside an active request path instead of once at startup.".to_string(),
            recommendation: "Hoist Regex::new into a static OnceLock/lazy_static or RegexSet compiled once during initialization.".to_string(),
        });
    }

    if diff_mode {
        if let Some(worst) = regressions.first() {
            if worst.delta_total_pct >= 5.0 {
                let sev = if worst.delta_total_pct >= 15.0 {
                    "CRITICAL"
                } else {
                    "WARNING"
                };
                penalty += if worst.delta_total_pct >= 15.0 { 26 } else { 14 };
                findings.push(Finding {
                    severity: sev.to_string(),
                    code: "DIFF_REGRESSION".to_string(),
                    title: format!(
                        "CPU regression in `{}` ({:+.1}% vs baseline)",
                        worst.name, worst.delta_total_pct
                    ),
                    impact_pct: worst.delta_total_pct,
                    detail: format!(
                        "Frame share grew from {:.1}% in baseline to {:.1}% in candidate profile.",
                        worst.baseline_total_pct, worst.total_pct
                    ),
                    recommendation: "Inspect recent commits touching this call path and gate release until inclusive CPU delta returns within +/-2%.".to_string(),
                });
            }
        }
    }

    if findings.is_empty() {
        findings.push(Finding {
            severity: "INFO".to_string(),
            code: "BALANCED_PROFILE".to_string(),
            title: "No severe allocator, lock, or regression bottlenecks detected".to_string(),
            impact_pct: 0.0,
            detail: "CPU time is distributed without exceeding allocator, mutex, syscall, or diff regression thresholds.".to_string(),
            recommendation: "Review the top self-time frames in the Hotspots tab for micro-optimization opportunities.".to_string(),
        });
    }

    let health_score = (100 - penalty).clamp(0, 100) as u32;
    let verdict = if findings.iter().any(|f| f.severity == "CRITICAL") || health_score < 55 {
        "HOTSPOT_CRITICAL"
    } else if findings.iter().any(|f| f.severity == "WARNING") || health_score < 80 {
        "OPTIMIZE_RECOMMENDED"
    } else {
        "HEALTHY_PROFILE"
    }
    .to_string();

    let mut normalized_folded = String::new();
    for (frames, count) in &primary.stacks {
        normalized_folded.push_str(&frames.join(";"));
        normalized_folded.push(' ');
        normalized_folded.push_str(&count.to_string());
        normalized_folded.push('\n');
    }

    let svg = render_svg(
        &flame_nodes,
        primary.total_samples,
        max_depth,
        diff_mode,
        &opts.filename,
    );

    let markdown_report = build_markdown_report(
        &opts.filename,
        &primary.format,
        &verdict,
        health_score,
        primary.total_samples,
        primary.stacks.len(),
        frame_map.len(),
        max_depth,
        diff_mode,
        &subsystems,
        &findings,
        &hotspots,
        &regressions,
    );

    hotspots.truncate(40);

    Ok(AnalysisResult {
        filename: opts.filename.clone(),
        baseline_filename: opts.baseline_filename.clone(),
        detected_format: primary.format,
        diff_mode,
        verdict,
        health_score,
        total_samples: primary.total_samples,
        baseline_total_samples,
        unique_stacks: primary.stacks.len(),
        unique_frames: frame_map.len(),
        max_depth,
        lines_parsed: primary.lines_parsed,
        lines_skipped: primary.lines_skipped,
        flame_nodes,
        hotspots,
        regressions,
        subsystems,
        findings,
        normalized_folded,
        svg,
        markdown_report,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_markdown_report(
    filename: &str,
    format: &str,
    verdict: &str,
    health_score: u32,
    total_samples: u64,
    unique_stacks: usize,
    unique_frames: usize,
    max_depth: usize,
    diff_mode: bool,
    subsystems: &[SubsystemSlice],
    findings: &[Finding],
    hotspots: &[FrameStat],
    regressions: &[FrameStat],
) -> String {
    let mut md = String::new();
    md.push_str(&format!("# Flamegraph Fold Lab — Performance Audit (`{}`)\n\n", filename));
    md.push_str(&format!(
        "- **Verdict**: `{}` (Health Score: **{}/100**)\n",
        verdict, health_score
    ));
    md.push_str(&format!("- **Detected Format**: {}\n", format));
    md.push_str(&format!(
        "- **Samples**: {} across {} unique stacks, {} unique frames (max depth {})\n\n",
        total_samples, unique_stacks, unique_frames, max_depth
    ));

    md.push_str("## Subsystem Breakdown (Self CPU)\n\n");
    md.push_str("| Subsystem | Self Samples | Share |\n| --- | ---: | ---: |\n");
    for s in subsystems {
        md.push_str(&format!("| {} | {} | {:.1}% |\n", s.name, s.samples, s.pct));
    }

    md.push_str("\n## Bottleneck Findings\n\n");
    for f in findings {
        md.push_str(&format!(
            "- **[{} / {}] {}** — {} *Fix:* {}\n",
            f.severity, f.code, f.title, f.detail, f.recommendation
        ));
    }

    md.push_str("\n## Top Hotspots (Self vs Inclusive)\n\n");
    md.push_str("| Frame | Subsystem | Self % | Total % | Samples |\n| --- | --- | ---: | ---: | ---: |\n");
    for h in hotspots.iter().take(12) {
        md.push_str(&format!(
            "| `{}` | {} | {:.1}% | {:.1}% | {} |\n",
            h.name, h.subsystem, h.self_pct, h.total_pct, h.total_samples
        ));
    }

    if diff_mode && !regressions.is_empty() {
        md.push_str("\n## Differential Regressions (Candidate vs Baseline)\n\n");
        md.push_str("| Frame | Baseline % | Candidate % | Delta |\n| --- | ---: | ---: | ---: |\n");
        for r in regressions.iter().take(10) {
            md.push_str(&format!(
                "| `{}` | {:.1}% | {:.1}% | {:+.1}% |\n",
                r.name, r.baseline_total_pct, r.total_pct, r.delta_total_pct
            ));
        }
    }

    md
}

impl AnalysisResult {
    pub fn to_json(&self) -> String {
        let mut s = String::with_capacity(self.svg.len() + self.markdown_report.len() + 8192);
        s.push('{');
        s.push_str(&format!("\"filename\":{},", escape_json_str(&self.filename)));
        s.push_str(&format!(
            "\"baselineFilename\":{},",
            escape_json_str(&self.baseline_filename)
        ));
        s.push_str(&format!(
            "\"detectedFormat\":{},",
            escape_json_str(&self.detected_format)
        ));
        s.push_str(&format!("\"diffMode\":{},", self.diff_mode));
        s.push_str(&format!("\"verdict\":{},", escape_json_str(&self.verdict)));
        s.push_str(&format!("\"healthScore\":{},", self.health_score));
        s.push_str(&format!("\"totalSamples\":{},", self.total_samples));
        s.push_str(&format!(
            "\"baselineTotalSamples\":{},",
            self.baseline_total_samples
        ));
        s.push_str(&format!("\"uniqueStacks\":{},", self.unique_stacks));
        s.push_str(&format!("\"uniqueFrames\":{},", self.unique_frames));
        s.push_str(&format!("\"maxDepth\":{},", self.max_depth));
        s.push_str(&format!("\"linesParsed\":{},", self.lines_parsed));
        s.push_str(&format!("\"linesSkipped\":{},", self.lines_skipped));

        s.push_str("\"subsystems\":[");
        for (i, sub) in self.subsystems.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!(
                "{{\"name\":{},\"samples\":{},\"pct\":{:.2},\"color\":{}}}",
                escape_json_str(&sub.name),
                sub.samples,
                sub.pct,
                escape_json_str(&sub.color)
            ));
        }
        s.push_str("],");

        s.push_str("\"findings\":[");
        for (i, f) in self.findings.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!(
                "{{\"severity\":{},\"code\":{},\"title\":{},\"impactPct\":{:.2},\"detail\":{},\"recommendation\":{}}}",
                escape_json_str(&f.severity),
                escape_json_str(&f.code),
                escape_json_str(&f.title),
                f.impact_pct,
                escape_json_str(&f.detail),
                escape_json_str(&f.recommendation)
            ));
        }
        s.push_str("],");

        s.push_str("\"hotspots\":[");
        for (i, h) in self.hotspots.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!(
                "{{\"name\":{},\"subsystem\":{},\"selfSamples\":{},\"selfPct\":{:.2},\"totalSamples\":{},\"totalPct\":{:.2},\"baselineTotalPct\":{:.2},\"deltaTotalPct\":{:.2},\"callSites\":{}}}",
                escape_json_str(&h.name),
                escape_json_str(&h.subsystem),
                h.self_samples,
                h.self_pct,
                h.total_samples,
                h.total_pct,
                h.baseline_total_pct,
                h.delta_total_pct,
                h.call_sites
            ));
        }
        s.push_str("],");

        s.push_str("\"regressions\":[");
        for (i, r) in self.regressions.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!(
                "{{\"name\":{},\"subsystem\":{},\"selfSamples\":{},\"selfPct\":{:.2},\"totalSamples\":{},\"totalPct\":{:.2},\"baselineTotalPct\":{:.2},\"deltaTotalPct\":{:.2},\"callSites\":{}}}",
                escape_json_str(&r.name),
                escape_json_str(&r.subsystem),
                r.self_samples,
                r.self_pct,
                r.total_samples,
                r.total_pct,
                r.baseline_total_pct,
                r.delta_total_pct,
                r.call_sites
            ));
        }
        s.push_str("],");

        s.push_str("\"flameNodes\":[");
        for (i, n) in self.flame_nodes.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let pid = match n.parent_id {
                Some(p) => p.to_string(),
                None => "null".to_string(),
            };
            s.push_str(&format!(
                "{{\"id\":{},\"name\":{},\"depth\":{},\"start\":{},\"value\":{},\"selfValue\":{},\"pct\":{:.2},\"selfPct\":{:.2},\"baselinePct\":{:.2},\"deltaPct\":{:.2},\"subsystem\":{},\"parentId\":{}}}",
                n.id,
                escape_json_str(&n.name),
                n.depth,
                n.start,
                n.value,
                n.self_value,
                n.pct,
                n.self_pct,
                n.baseline_pct,
                n.delta_pct,
                escape_json_str(&n.subsystem),
                pid
            ));
        }
        s.push_str("],");

        s.push_str(&format!(
            "\"normalizedFolded\":{},",
            escape_json_str(&self.normalized_folded)
        ));
        s.push_str(&format!("\"svg\":{},", escape_json_str(&self.svg)));
        s.push_str(&format!(
            "\"markdownReport\":{}",
            escape_json_str(&self.markdown_report)
        ));
        s.push('}');
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::all_presets;

    #[test]
    fn test_folded_alloc_and_regex_detection() {
        let presets = all_presets();
        let p = &presets[0];
        let res = analyze(p.content, None, &AnalyzeOptions::default()).unwrap();
        assert_eq!(res.detected_format, "Folded Stacks (.folded)");
        assert_eq!(res.total_samples, 1010);
        assert_eq!(res.verdict, "HOTSPOT_CRITICAL");
        assert!(res.findings.iter().any(|f| f.code == "ALLOC_THRASH"));
        assert!(res.findings.iter().any(|f| f.code == "HOT_REGEX_COMPILE"));
        assert!(res.svg.contains("<svg"));
    }

    #[test]
    fn test_perf_script_parsing_and_lock_contention() {
        let presets = all_presets();
        let p = &presets[1];
        let res = analyze(p.content, None, &AnalyzeOptions::default()).unwrap();
        assert_eq!(res.detected_format, "Linux perf script");
        assert_eq!(res.total_samples, 8);
        assert!(res.findings.iter().any(|f| f.code == "LOCK_CONTENTION"));
        assert!(res.normalized_folded.contains("ledger-worker;"));
        assert!(res.normalized_folded.contains("futex_wait_queue"));
    }

    #[test]
    fn test_differential_regression_detection() {
        let presets = all_presets();
        let p = &presets[2];
        let res = analyze(p.content, Some(p.baseline_content), &AnalyzeOptions::default()).unwrap();
        assert!(res.diff_mode);
        assert!(res.findings.iter().any(|f| f.code == "DIFF_REGRESSION"));
        assert!(!res.regressions.is_empty());
        assert!(res.regressions[0].delta_total_pct > 15.0);
    }

    #[test]
    fn test_csv_stack_format_parsing() {
        let csv = "stack,samples\napp::main;app::compute,75\napp::main;app::io,25\n";
        let res = analyze(csv, None, &AnalyzeOptions::default()).unwrap();
        assert_eq!(res.detected_format, "CSV Stack Trace");
        assert_eq!(res.total_samples, 100);
        assert_eq!(res.verdict, "HEALTHY_PROFILE");
    }

    #[test]
    fn test_recursion_collapse_toggle() {
        let input = "main;recurse;recurse;recurse;leaf 50\n";
        let collapsed = analyze(
            input,
            None,
            &AnalyzeOptions {
                collapse_recursion: true,
                ..Default::default()
            },
        )
        .unwrap();
        let raw = analyze(
            input,
            None,
            &AnalyzeOptions {
                collapse_recursion: false,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(collapsed.max_depth, 3);
        assert_eq!(raw.max_depth, 5);
    }

    #[test]
    fn test_empty_input_rejected() {
        let err = analyze("   \n  ", None, &AnalyzeOptions::default());
        assert!(err.is_err());
    }
}
