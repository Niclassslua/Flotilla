//! Model catalog parsing, display names, family grouping, and static fallbacks.

use std::cmp::Reverse;
use std::collections::HashMap;

use serde_json::Value;

use super::descriptor::{agent_descriptor, ModelCatalogFormat};
use super::effort::{
    effort_label, effort_static_options, effort_summary, AgentEffortOption,
};
use crate::domain::{AgentEffort, AgentKind};

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AgentModelProfile {
    pub slug: String,
    pub display_name: Option<String>,
    pub description: Option<String>,
    pub effort_options: Vec<AgentEffortOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ModelSlugEntry {
    pub slug: String,
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ModelFamilyVariant {
    pub effort: AgentEffort,
    pub slug: String,
}

/// One model whose reasoning effort is baked into the slug (Antigravity and Cursor Agent).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ModelFamily {
    pub base_slug: String,
    pub display_name: String,
    pub variants: Vec<ModelFamilyVariant>,
    pub sole_slug: Option<String>,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn model_family_resolved_slug(
    family: ModelFamily,
    effort: Option<AgentEffort>,
) -> Option<String> {
    if family.variants.is_empty() {
        return family.sole_slug;
    }
    if let Some(eff) = effort {
        if let Some(found) = family.variants.iter().find(|v| v.effort == eff) {
            return Some(found.slug.clone());
        }
        return family
            .variants
            .iter()
            .min_by_key(|v| (v.effort.rank() as i16 - eff.rank() as i16).abs())
            .map(|v| v.slug.clone());
    }
    family
        .variants
        .iter()
        .find(|v| v.effort == AgentEffort::Medium)
        .or_else(|| family.variants.first())
        .map(|v| v.slug.clone())
}

pub fn parse_effort_raw(raw: &str) -> Option<AgentEffort> {
    match raw {
        "off" => Some(AgentEffort::Off),
        "minimal" => Some(AgentEffort::Minimal),
        "low" => Some(AgentEffort::Low),
        "medium" => Some(AgentEffort::Medium),
        "high" => Some(AgentEffort::High),
        "xhigh" => Some(AgentEffort::Xhigh),
        "max" => Some(AgentEffort::Max),
        "ultra" => Some(AgentEffort::Ultra),
        _ => None,
    }
}

/// `claude` `initialize` control_response -> profiles.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_claude_initialize_models(output: String) -> Option<Vec<AgentModelProfile>> {
    for line in crate::swift_compat::non_empty_lines(&output) {
        if !line.contains("\"control_response\"") {
            continue;
        }
        let Ok(Value::Object(root)) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if root.get("type").and_then(Value::as_str) != Some("control_response") {
            continue;
        }
        let Some(models) = root
            .get("response")
            .and_then(Value::as_object)
            .and_then(|o| o.get("response"))
            .and_then(Value::as_object)
            .and_then(|i| i.get("models"))
            .and_then(Value::as_array)
        else {
            continue;
        };

        let mut profiles = Vec::new();
        for entry in models {
            let Some(obj) = entry.as_object() else { continue };
            let Some(value) = obj.get("value").and_then(Value::as_str) else { continue };
            if value == "default" {
                continue;
            }
            let display_name = obj.get("displayName").and_then(Value::as_str).map(str::to_string);
            let description = obj.get("description").and_then(Value::as_str).map(str::to_string);
            let supports_effort = obj.get("supportsEffort").and_then(Value::as_bool) == Some(true);

            let mut levels: Vec<AgentEffort> = obj
                .get("supportedEffortLevels")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .filter_map(parse_effort_raw)
                        .collect()
                })
                .unwrap_or_default();
            levels.sort_by_key(|e| e.rank());

            let effort_options = if levels.is_empty() {
                if supports_effort {
                    effort_static_options(AgentKind::ClaudeCode)
                } else {
                    vec![]
                }
            } else {
                levels
                    .into_iter()
                    .map(|level| AgentEffortOption {
                        level,
                        label: effort_label(level, AgentKind::ClaudeCode),
                        summary: effort_summary(level),
                        is_model_default: false,
                    })
                    .collect()
            };

            profiles.push(AgentModelProfile {
                slug: value.to_string(),
                display_name,
                description,
                effort_options,
            });
        }
        return if profiles.is_empty() { None } else { Some(profiles) };
    }
    None
}

/// `pi --list-models` table -> profiles, keyed `provider/model`.
///
/// Columns are found by header name, so added or reordered columns don't break
/// it. Without the expected header (Pi prints "No models available…" when signed
/// out) there are no profiles, and the picker offers only Pi's default.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_pi_model_table(output: String) -> Vec<AgentModelProfile> {
    let mut rows = output
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .skip_while(|cells| !(cells.contains(&"provider") && cells.contains(&"model")));
    let Some(header) = rows.next() else { return vec![] };
    let column = |name: &str| header.iter().position(|cell| *cell == name);
    let (Some(provider), Some(model)) = (column("provider"), column("model")) else { return vec![] };
    let thinking = column("thinking");
    let mut profiles: Vec<_> = rows
        .filter(|cells| cells.len() == header.len())
        .map(|cells| {
            let slug = format!("{}/{}", cells[provider], cells[model]);
            AgentModelProfile {
                // Replaced by the model's name when Pi reports one (`apply_pi_model_names`).
                display_name: Some(slug.clone()),
                description: None,
                effort_options: if thinking.is_some_and(|i| cells[i] == "no") {
                    vec![]
                } else {
                    effort_static_options(AgentKind::Pi)
                },
                slug,
            }
        })
        .collect();
    profiles.sort_by_cached_key(|profile| pi_model_order(&profile.slug));
    profiles
}

/// Pi lists models alphabetically, which puts the oldest first. This keeps
/// providers and families together with the newest version on top, and dated
/// snapshots (`-20251101`, `-2411`) below the undated model. The sort is stable,
/// so llama.cpp, the one provider Pi ranks itself, keeps Pi's order.
fn pi_model_order(slug: &str) -> (String, String, Reverse<Vec<u64>>, bool, Reverse<Vec<u64>>) {
    let (provider, model) = slug.split_once('/').unwrap_or(("", slug));
    let (mut family, mut version, mut date) = (String::new(), vec![], vec![]);
    if provider != "llama.cpp" {
        for run in model.as_bytes().chunk_by(|a, b| a.is_ascii_digit() == b.is_ascii_digit()) {
            let run = String::from_utf8_lossy(run);
            if !run.as_bytes()[0].is_ascii_digit() {
                family.extend(run.chars().filter(|c| c.is_alphanumeric()));
                continue;
            }
            let number = run.parse().unwrap_or(u64::MAX);
            if run.len() >= 4 || !date.is_empty() {
                date.push(number);
            } else {
                version.push(number);
            }
        }
    }
    (provider.to_owned(), family, Reverse(version), !date.is_empty(), Reverse(date))
}

/// Replaces Pi's `provider/model` labels with the names from its RPC
/// `get_available_models` response. A name several models share keeps the slug
/// beside it, so every label stays unique. Models without a name keep the slug.
pub(crate) fn apply_pi_model_names(profiles: &mut [AgentModelProfile], rpc_output: &str) {
    let names: HashMap<String, String> = rpc_output
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|message| message["command"] == "get_available_models")
        .filter_map(|message| message["data"]["models"].as_array().cloned())
        .flatten()
        .filter_map(|model| {
            let name = model["name"].as_str()?.trim();
            let slug = format!("{}/{}", model["provider"].as_str()?, model["id"].as_str()?);
            (!name.is_empty()).then(|| (slug, name.to_owned()))
        })
        .collect();
    let mut uses: HashMap<&str, usize> = HashMap::new();
    for name in profiles.iter().filter_map(|profile| names.get(&profile.slug)) {
        *uses.entry(name).or_default() += 1;
    }
    for profile in profiles {
        let Some(name) = names.get(&profile.slug) else { continue };
        profile.display_name = Some(if uses[name.as_str()] > 1 {
            format!("{name} ({})", profile.slug)
        } else {
            name.clone()
        });
    }
}

/// `codex debug models` JSON -> profiles.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_codex_model_catalog(output: String) -> Option<Vec<AgentModelProfile>> {
    let root: Value = serde_json::from_str(&output).ok()?;
    let models = root.get("models")?.as_array()?;

    struct ParsedEntry<'a> {
        priority: i64,
        obj: &'a serde_json::Map<String, Value>,
    }

    let mut visible: Vec<ParsedEntry<'_>> = models
        .iter()
        .filter_map(|v| v.as_object())
        .filter(|obj| obj.get("visibility").and_then(Value::as_str) == Some("list"))
        .filter_map(|obj| {
            let priority = obj.get("priority").and_then(Value::as_i64)?;
            let _ = obj.get("slug").and_then(Value::as_str)?;
            Some(ParsedEntry { priority, obj })
        })
        .collect();

    visible.sort_by_key(|e| e.priority);

    let profiles = visible
        .into_iter()
        .map(|entry| {
            let obj = entry.obj;
            let slug = obj.get("slug").and_then(Value::as_str).unwrap().to_string();
            let display_name = obj.get("display_name").and_then(Value::as_str).map(str::to_string);
            let description = obj.get("description").and_then(Value::as_str).map(str::to_string);
            let default_level = obj.get("default_reasoning_level").and_then(Value::as_str);

            let mut options = Vec::new();
            if let Some(levels) = obj.get("supported_reasoning_levels").and_then(Value::as_array) {
                for item in levels {
                    let Some(level_obj) = item.as_object() else { continue };
                    let Some(raw) = level_obj.get("effort").and_then(Value::as_str) else { continue };
                    let Some(effort) = parse_effort_raw(raw) else { continue };
                    let summary = level_obj
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| effort_summary(effort));
                    options.push(AgentEffortOption {
                        level: effort,
                        label: effort_label(effort, AgentKind::CodexCli),
                        summary,
                        is_model_default: default_level == Some(raw),
                    });
                }
            }

            if options.is_empty() {
                options = effort_static_options(AgentKind::CodexCli);
            }

            AgentModelProfile {
                slug,
                display_name,
                description,
                effort_options: options,
            }
        })
        .collect();

    Some(profiles)
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_opencode_model_list(output: String) -> Vec<String> {
    output
        .split('\n')
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_matches(|c: char| c == ' ' || c == '\t'))
        .filter(|s| s.contains('/') && !s.contains(' '))
        .map(str::to_string)
        .collect()
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_opencode_verbose_model_list(output: String) -> Vec<AgentModelProfile> {
    let options = effort_static_options(AgentKind::OpenCode);
    let mut profiles = Vec::new();
    let bytes = output.as_bytes();
    let mut idx = 0;

    while idx < bytes.len() {
        let Some(rel_start) = bytes[idx..].iter().position(|&b| b == b'{') else {
            break;
        };
        let brace_start = idx + rel_start;
        let Some(brace_end) = json_object_end(&output, brace_start) else {
            break;
        };
        let slice = &output[brace_start..=brace_end];
        if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(slice) {
            if let Some(id) = obj.get("id").and_then(Value::as_str) {
                let provider_id = obj.get("providerID").and_then(Value::as_str);
                let name = obj.get("name").and_then(Value::as_str).map(str::to_string);
                let slug = match provider_id {
                    Some(p) => format!("{p}/{id}"),
                    None => id.to_string(),
                };
                profiles.push(AgentModelProfile {
                    slug,
                    display_name: name,
                    description: None,
                    effort_options: options.clone(),
                });
            }
        }
        idx = brace_end + 1;
    }

    profiles
}

fn json_object_end(s: &str, start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, ch) in s[start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
        } else if ch == '"' {
            in_string = true;
        } else if ch == '{' {
            depth += 1;
        } else if ch == '}' {
            depth -= 1;
            if depth == 0 {
                return Some(start + offset);
            }
        }
    }
    None
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_antigravity_model_entries(output: String) -> Vec<ModelSlugEntry> {
    output
        .split('\n')
        .filter(|s| !s.is_empty())
        .filter_map(|raw| {
            let line = raw.trim();
            if line.is_empty() {
                return None;
            }
            let lower = line.to_lowercase();
            if lower.starts_with("usage")
                || lower.starts_with("available")
                || lower.starts_with("name")
                || line.starts_with('-')
                || line.starts_with('#')
                || lower.starts_with("agy models")
                || lower.starts_with("agy")
            {
                return None;
            }
            let mut parts = line.split_whitespace();
            let slug = parts.next()?;
            if slug.is_empty() || slug.starts_with('-') {
                return None;
            }
            let rest: Vec<&str> = parts.collect();
            let display_name = if rest.is_empty() {
                None
            } else {
                Some(rest.join(" "))
            };
            Some(ModelSlugEntry {
                slug: slug.to_string(),
                display_name,
            })
        })
        .collect()
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_antigravity_effort_levels(output: String) -> Vec<AgentEffort> {
    let Some(effort_line) = output.split('\n').find(|line| line.contains("--effort")) else {
        return vec![];
    };
    let Some(open) = effort_line.find('(') else { return vec![] };
    let Some(rel_close) = effort_line[open..].find(')') else { return vec![] };
    let inner = &effort_line[open + 1..open + rel_close];
    let mut levels: Vec<AgentEffort> = inner
        .split('|')
        .map(|s| s.trim_matches(|c: char| c == ' ' || c == '\t'))
        .filter(|s| !s.is_empty())
        .filter_map(parse_effort_raw)
        .collect();
    levels.sort_by_key(|e| e.rank());
    levels
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_cursor_model_list(output: String) -> Vec<ModelSlugEntry> {
    output
        .split('\n')
        .filter(|s| !s.is_empty())
        .filter_map(|raw| {
            let line = raw.trim();
            if line.is_empty() {
                return None;
            }
            let lower = line.to_lowercase();
            if lower.starts_with("available") || lower.starts_with("usage") {
                return None;
            }
            if let Some(dash) = line.find(" - ") {
                let slug = line[..dash].trim_matches(|c: char| c == ' ' || c == '\t');
                let name = line[dash + 3..].trim_matches(|c: char| c == ' ' || c == '\t');
                if slug.is_empty() || slug.contains(' ') {
                    return None;
                }
                return Some(ModelSlugEntry {
                    slug: slug.to_string(),
                    display_name: if name.is_empty() { None } else { Some(name.to_string()) },
                });
            }
            if line.contains(' ') || line.starts_with('-') {
                return None;
            }
            Some(ModelSlugEntry {
                slug: line.to_string(),
                display_name: None,
            })
        })
        .collect()
}

const DISPLAY_NAME_EFFORT_SUFFIXES: [&str; 3] = [" (low)", " (medium)", " (high)"];

fn strip_display_name_effort_suffix(name: &str) -> String {
    let lower = name.to_lowercase();
    for suffix in DISPLAY_NAME_EFFORT_SUFFIXES {
        if lower.ends_with(suffix) {
            let keep_len = name.len().saturating_sub(suffix.len());
            if name.is_char_boundary(keep_len) {
                return name[..keep_len].to_string();
            }
        }
    }
    name.to_string()
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn group_antigravity_models(entries: Vec<ModelSlugEntry>) -> Vec<ModelFamily> {
    let slug_suffixes: [(&str, AgentEffort); 3] = [
        ("-low", AgentEffort::Low),
        ("-medium", AgentEffort::Medium),
        ("-high", AgentEffort::High),
    ];

    struct Parsed {
        base_slug: String,
        base_display_name: String,
        effort: Option<AgentEffort>,
        slug: String,
    }

    let parsed: Vec<Parsed> = entries
        .into_iter()
        .map(|entry| {
            let name = strip_display_name_effort_suffix(
                entry.display_name.as_deref().unwrap_or(&entry.slug),
            );
            if let Some((suffix, effort)) = slug_suffixes
                .iter()
                .find(|(s, _)| entry.slug.ends_with(s))
                .copied()
            {
                let base = entry.slug[..entry.slug.len() - suffix.len()].to_string();
                Parsed {
                    base_slug: base,
                    base_display_name: name,
                    effort: Some(effort),
                    slug: entry.slug,
                }
            } else {
                Parsed {
                    base_slug: entry.slug.clone(),
                    base_display_name: name,
                    effort: None,
                    slug: entry.slug,
                }
            }
        })
        .collect();

    let mut order: Vec<String> = Vec::new();
    let mut by_base: HashMap<String, Vec<Parsed>> = HashMap::new();
    for entry in parsed {
        if !by_base.contains_key(&entry.base_slug) {
            order.push(entry.base_slug.clone());
        }
        by_base.entry(entry.base_slug.clone()).or_default().push(entry);
    }

    order
        .into_iter()
        .filter_map(|base| {
            let group = by_base.remove(&base)?;
            let first_display_name = group.first()?.base_display_name.clone();
            let first_slug = group.first()?.slug.clone();
            let mut variant_map: HashMap<AgentEffort, String> = HashMap::new();
            let mut sole_slug: Option<String> = None;

            for entry in group {
                if let Some(eff) = entry.effort {
                    variant_map.insert(eff, entry.slug);
                } else {
                    sole_slug = Some(entry.slug);
                }
            }

            let mut variants: Vec<ModelFamilyVariant> = variant_map
                .into_iter()
                .map(|(effort, slug)| ModelFamilyVariant { effort, slug })
                .collect();
            variants.sort_by_key(|v| v.effort.rank());

            let sole = if variants.is_empty() {
                Some(sole_slug.unwrap_or(first_slug))
            } else {
                None
            };

            Some(ModelFamily {
                base_slug: base,
                display_name: first_display_name,
                variants,
                sole_slug: sole,
            })
        })
        .collect()
}

const CURSOR_SLASH_MODEL_ORDER: [&str; 30] = [
    "Auto",
    "Grok 4.7",
    "Grok 4.6",
    "Composer 2.5",
    "Claude Opus 5.5",
    "Claude Opus 5",
    "Claude Opus 4.8",
    "GPT-5.6 Sol",
    "GPT-5.5",
    "Claude Fable 5.1",
    "Claude Fable 5",
    "Grok 4.5",
    "Gemini 3.8 Flash",
    "Gemini 3.7 Flash",
    "Muse Spark 1.3",
    "GPT-5.6 Terra",
    "Claude Sonnet 5",
    "Claude Sonnet 4.6",
    "Codex 5.3",
    "Claude Opus 4.7",
    "GPT-5.4",
    "Claude Opus 4.6",
    "Claude Opus 4.5",
    "GPT-5.2",
    "GPT-5.6 Luna",
    "Gemini 3.6 Flash",
    "Gemini 3.1 Pro",
    "GPT-5.4 Mini",
    "GPT-5.4 Nano",
    "Claude Haiku 4.5",
];

// Full list mirrors ModelCatalog.cursorSlashModelOrder in Swift (39 entries).
const CURSOR_SLASH_MODEL_ORDER_FULL: [&str; 39] = [
    "Auto",
    "Grok 4.7",
    "Grok 4.6",
    "Composer 2.5",
    "Claude Opus 5.5",
    "Claude Opus 5",
    "Claude Opus 4.8",
    "GPT-5.6 Sol",
    "GPT-5.5",
    "Claude Fable 5.1",
    "Claude Fable 5",
    "Grok 4.5",
    "Gemini 3.8 Flash",
    "Gemini 3.7 Flash",
    "Muse Spark 1.3",
    "GPT-5.6 Terra",
    "Claude Sonnet 5",
    "Claude Sonnet 4.6",
    "Codex 5.3",
    "Claude Opus 4.7",
    "GPT-5.4",
    "Claude Opus 4.6",
    "Claude Opus 4.5",
    "GPT-5.2",
    "GPT-5.6 Luna",
    "Gemini 3.6 Flash",
    "Gemini 3.1 Pro",
    "GPT-5.4 Mini",
    "GPT-5.4 Nano",
    "Claude Haiku 4.5",
    "Claude Sonnet 4.5",
    "GPT-5.1",
    "Gemini 3 Flash",
    "Gemini 3.5 Flash",
    "Claude Sonnet 4",
    "GPT-5 Mini",
    "Kimi K3",
    "Kimi K2.7 Code",
    "GLM 5.2",
];

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn cursor_family_display_name(raw: String) -> String {
    let _ = CURSOR_SLASH_MODEL_ORDER;
    let mut name: String = raw
        .chars()
        .filter(|&c| !is_format_or_control(c))
        .collect();

    while let Some(open) = name.find('(') {
        if let Some(rel_close) = name[open..].find(')') {
            name.replace_range(open..=open + rel_close, "");
        } else {
            break;
        }
    }

    let suffixes = [
        "Extra High",
        "No Thinking",
        "Thinking",
        "Minimal",
        "Medium",
        "None",
        "High",
        "Low",
        "Fast",
        "Max",
        "1M",
    ];

    loop {
        let trimmed = name.trim_matches(|c: char| c == ' ' || c == '\t').to_string();
        name = trimmed;
        let lower = name.to_lowercase();
        let mut stripped = false;
        for suffix in suffixes {
            let suffix_lower = suffix.to_lowercase();
            if lower.ends_with(&suffix_lower) {
                let cut = name.len() - suffix.len();
                if name.is_char_boundary(cut) {
                    let at_boundary = cut == 0
                        || name[..cut]
                            .chars()
                            .next_back()
                            .is_some_and(char::is_whitespace);
                    if at_boundary {
                        name.truncate(cut);
                        stripped = true;
                        break;
                    }
                }
            }
        }
        if !stripped {
            break;
        }
    }

    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Approximates Unicode `General_Category == Format || Control` for Swift parity.
fn is_format_or_control(c: char) -> bool {
    c.is_control()
        || matches!(
            c as u32,
            0x00AD
                | 0x061C
                | 0x180E
                | 0x200B..=0x200F
                | 0x202A..=0x202E
                | 0x2060..=0x206F
                | 0xFEFF
                | 0xFFF9..=0xFFFB
        )
}

fn parse_cursor_slug(slug: &str) -> (String, Option<AgentEffort>, i32, bool) {
    let mut parts: Vec<&str> = slug.split('-').filter(|s| !s.is_empty()).collect();
    let mut effort: Option<AgentEffort> = None;
    let mut penalty = 0i32;
    let mut saw_none = false;

    while !parts.is_empty() {
        let len = parts.len();
        if len >= 2 && parts[len - 2] == "extra" && parts[len - 1] == "high" {
            if effort.is_none() {
                effort = Some(AgentEffort::Xhigh);
            }
            parts.truncate(len - 2);
            continue;
        }
        match *parts.last().unwrap() {
            "fast" => {
                penalty += 2;
                parts.pop();
            }
            "thinking" => {
                penalty += 1;
                parts.pop();
            }
            "xhigh" => {
                if effort.is_none() {
                    effort = Some(AgentEffort::Xhigh);
                }
                parts.pop();
            }
            "minimal" => {
                if effort.is_none() {
                    effort = Some(AgentEffort::Minimal);
                }
                parts.pop();
            }
            "low" => {
                if effort.is_none() {
                    effort = Some(AgentEffort::Low);
                }
                parts.pop();
            }
            "medium" => {
                if effort.is_none() {
                    effort = Some(AgentEffort::Medium);
                }
                parts.pop();
            }
            "high" => {
                if effort.is_none() {
                    effort = Some(AgentEffort::High);
                }
                parts.pop();
            }
            "max" => {
                if effort.is_none() {
                    effort = Some(AgentEffort::Max);
                }
                parts.pop();
            }
            "none" => {
                saw_none = true;
                parts.pop();
            }
            _ => break,
        }
    }

    (
        parts.join("-"),
        effort,
        penalty,
        saw_none && effort.is_none(),
    )
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn group_cursor_models(entries: Vec<ModelSlugEntry>) -> Vec<ModelFamily> {
    struct Parsed {
        base_slug: String,
        display_name: String,
        effort: Option<AgentEffort>,
        penalty: i32,
        is_none: bool,
        slug: String,
        source_index: usize,
    }

    let parsed: Vec<Parsed> = entries
        .into_iter()
        .enumerate()
        .map(|(index, entry)| {
            let (base, effort, penalty, is_none) = parse_cursor_slug(&entry.slug);
            let display_name = cursor_family_display_name(
                entry.display_name.unwrap_or_else(|| entry.slug.clone()),
            );
            Parsed {
                base_slug: base,
                display_name,
                effort,
                penalty,
                is_none,
                slug: entry.slug,
                source_index: index,
            }
        })
        .collect();

    let mut order: Vec<String> = Vec::new();
    let mut by_base: HashMap<String, Vec<Parsed>> = HashMap::new();
    for entry in parsed {
        if !by_base.contains_key(&entry.base_slug) {
            order.push(entry.base_slug.clone());
        }
        by_base.entry(entry.base_slug.clone()).or_default().push(entry);
    }

    let rank_by_name: HashMap<&str, usize> = CURSOR_SLASH_MODEL_ORDER_FULL
        .iter()
        .enumerate()
        .map(|(i, &name)| (name, i))
        .collect();

    let mut grouped: Vec<(ModelFamily, usize, usize)> = order
        .into_iter()
        .filter_map(|base| {
            let members = by_base.remove(&base)?;
            let first = members.first()?;
            let first_display_name = first.display_name.clone();
            let first_slug = first.slug.clone();
            let first_index = first.source_index;

            let mut variants: HashMap<AgentEffort, (String, i32)> = HashMap::new();
            let mut plain: Option<(String, i32)> = None;
            let mut none: Option<(String, i32)> = None;

            for member in members {
                if let Some(eff) = member.effort {
                    let keep = variants
                        .get(&eff)
                        .is_none_or(|existing| existing.1 > member.penalty);
                    if keep {
                        variants.insert(eff, (member.slug, member.penalty));
                    }
                } else if member.is_none {
                    let keep = none.as_ref().is_none_or(|e| e.1 > member.penalty);
                    if keep {
                        none = Some((member.slug, member.penalty));
                    }
                } else {
                    let keep = plain.as_ref().is_none_or(|e| e.1 > member.penalty);
                    if keep {
                        plain = Some((member.slug, member.penalty));
                    }
                }
            }

            if let Some(plain_val) = &plain {
                if !variants.contains_key(&AgentEffort::Medium) && !variants.is_empty() {
                    variants.insert(AgentEffort::Medium, plain_val.clone());
                }
            }

            let mut resolved_variants: Vec<ModelFamilyVariant> = variants
                .into_iter()
                .map(|(effort, (slug, _))| ModelFamilyVariant { effort, slug })
                .collect();
            resolved_variants.sort_by_key(|v| v.effort.rank());

            let sole = if resolved_variants.is_empty() {
                Some(
                    plain
                        .map(|p| p.0)
                        .or_else(|| none.map(|n| n.0))
                        .unwrap_or(first_slug),
                )
            } else {
                None
            };

            let rank = rank_by_name.get(first_display_name.as_str()).copied().unwrap_or(usize::MAX);
            Some((
                ModelFamily {
                    base_slug: base,
                    display_name: first_display_name,
                    variants: resolved_variants,
                    sole_slug: sole,
                },
                rank,
                first_index,
            ))
        })
        .collect();

    grouped.sort_by(|lhs, rhs| lhs.1.cmp(&rhs.1).then_with(|| lhs.2.cmp(&rhs.2)));
    grouped.into_iter().map(|(g, _, _)| g).collect()
}

pub fn variant_effort_options(
    slug: &str,
    agent: AgentKind,
    groups: &[ModelFamily],
) -> Vec<AgentEffortOption> {
    let static_opts = effort_static_options(agent);
    let by_level: HashMap<AgentEffort, AgentEffortOption> =
        static_opts.iter().map(|o| (o.level, o.clone())).collect();

    let Some(group) = groups.iter().find(|g| {
        g.variants.iter().any(|v| v.slug == slug)
            || g.sole_slug.as_deref() == Some(slug)
            || g.base_slug == slug
    }) else {
        return static_opts;
    };

    if group.variants.is_empty() {
        return vec![];
    }

    let mut levels: Vec<AgentEffort> = group.variants.iter().map(|v| v.effort).collect();
    levels.sort_by_key(|l| l.rank());
    levels
        .into_iter()
        .filter_map(|l| by_level.get(&l).cloned())
        .collect()
}

const ANTIGRAVITY_FALLBACK_MODELS: [(&str, &str); 14] = [
    ("gemini-3.7-flash-high", "Gemini 3.7 Flash (High)"),
    ("gemini-3.7-flash-medium", "Gemini 3.7 Flash (Medium)"),
    ("gemini-3.7-flash-low", "Gemini 3.7 Flash (Low)"),
    ("gemini-3.6-flash-high", "Gemini 3.6 Flash (High)"),
    ("gemini-3.6-flash-medium", "Gemini 3.6 Flash (Medium)"),
    ("gemini-3.6-flash-low", "Gemini 3.6 Flash (Low)"),
    ("gemini-3.5-flash-high", "Gemini 3.5 Flash (High)"),
    ("gemini-3.5-flash-medium", "Gemini 3.5 Flash (Medium)"),
    ("gemini-3.5-flash-low", "Gemini 3.5 Flash (Low)"),
    ("gemini-3.1-pro-high", "Gemini 3.1 Pro (High)"),
    ("gemini-3.1-pro-low", "Gemini 3.1 Pro (Low)"),
    ("claude-sonnet-4-6", "Claude Sonnet 4.6 (Thinking)"),
    ("claude-opus-4-6-thinking", "Claude Opus 4.6 (Thinking)"),
    ("gpt-oss-120b-medium", "GPT-OSS 120B (Medium)"),
];

fn cursor_fallback_entries() -> Vec<ModelSlugEntry> {
    let families: [(&str, &[&str]); 38] = [
        ("Auto", &["auto"]),
        ("Grok 4.7", &["grok-4.7-low", "grok-4.7-medium", "grok-4.7-high", "grok-4.7-xhigh"]),
        ("Grok 4.6", &["cursor-grok-4.6-low", "cursor-grok-4.6-medium", "cursor-grok-4.6-high", "cursor-grok-4.6-xhigh"]),
        ("Composer 2.5", &["composer-2.5"]),
        ("Claude Opus 5.5", &["claude-opus-5-5-low", "claude-opus-5-5-medium", "claude-opus-5-5-high", "claude-opus-5-5-xhigh", "claude-opus-5-5-max"]),
        ("Claude Opus 5", &["claude-opus-5-low", "claude-opus-5-medium", "claude-opus-5-high", "claude-opus-5-xhigh"]),
        ("Claude Opus 4.8", &["claude-opus-4-8-low", "claude-opus-4-8-medium", "claude-opus-4-8-high", "claude-opus-4-8-xhigh", "claude-opus-4-8-max"]),
        ("GPT-5.6 Sol", &["gpt-5.6-sol-low", "gpt-5.6-sol-medium", "gpt-5.6-sol-high", "gpt-5.6-sol-xhigh", "gpt-5.6-sol-max"]),
        ("GPT-5.5", &["gpt-5.5-low", "gpt-5.5-medium", "gpt-5.5-high", "gpt-5.5-extra-high"]),
        ("Claude Fable 5.1", &["claude-fable-5-1-low", "claude-fable-5-1-medium", "claude-fable-5-1-high", "claude-fable-5-1-xhigh", "claude-fable-5-1-max"]),
        ("Claude Fable 5", &["claude-fable-5-low", "claude-fable-5-medium", "claude-fable-5-high", "claude-fable-5-xhigh", "claude-fable-5-max"]),
        ("Grok 4.5", &["cursor-grok-4.5-low", "cursor-grok-4.5-medium", "cursor-grok-4.5-high"]),
        ("Gemini 3.8 Flash", &["gemini-3.8-flash-low", "gemini-3.8-flash-medium", "gemini-3.8-flash-high"]),
        ("Gemini 3.7 Flash", &["gemini-3.7-flash-low", "gemini-3.7-flash-medium", "gemini-3.7-flash-high"]),
        ("Muse Spark 1.3", &["muse-spark-1.3-minimal", "muse-spark-1.3-low", "muse-spark-1.3-medium", "muse-spark-1.3-high", "muse-spark-1.3-xhigh", "muse-spark-1.3-max"]),
        ("GPT-5.6 Terra", &["gpt-5.6-terra-low", "gpt-5.6-terra-medium", "gpt-5.6-terra-high", "gpt-5.6-terra-xhigh", "gpt-5.6-terra-max"]),
        ("Claude Sonnet 5", &["claude-sonnet-5-low", "claude-sonnet-5-medium", "claude-sonnet-5-high", "claude-sonnet-5-xhigh", "claude-sonnet-5-max"]),
        ("Claude Sonnet 4.6", &["claude-4.6-sonnet-medium"]),
        ("Codex 5.3", &["gpt-5.3-codex-low", "gpt-5.3-codex", "gpt-5.3-codex-high", "gpt-5.3-codex-xhigh"]),
        ("Claude Opus 4.7", &["claude-opus-4-7-low", "claude-opus-4-7-medium", "claude-opus-4-7-high", "claude-opus-4-7-xhigh", "claude-opus-4-7-max"]),
        ("GPT-5.4", &["gpt-5.4-low", "gpt-5.4-medium", "gpt-5.4-high", "gpt-5.4-xhigh"]),
        ("Claude Opus 4.6", &["claude-4.6-opus-high", "claude-4.6-opus-max"]),
        ("Claude Opus 4.5", &["claude-4.5-opus-high"]),
        ("GPT-5.2", &["gpt-5.2-low", "gpt-5.2", "gpt-5.2-high", "gpt-5.2-xhigh"]),
        ("GPT-5.6 Luna", &["gpt-5.6-luna-low", "gpt-5.6-luna-medium", "gpt-5.6-luna-high", "gpt-5.6-luna-xhigh", "gpt-5.6-luna-max"]),
        ("Gemini 3.6 Flash", &["gemini-3.6-flash-minimal", "gemini-3.6-flash-low", "gemini-3.6-flash-medium", "gemini-3.6-flash-high"]),
        ("Gemini 3.1 Pro", &["gemini-3.1-pro"]),
        ("GPT-5.4 Mini", &["gpt-5.4-mini-none", "gpt-5.4-mini-low", "gpt-5.4-mini-medium", "gpt-5.4-mini-high", "gpt-5.4-mini-xhigh"]),
        ("GPT-5.4 Nano", &["gpt-5.4-nano-none", "gpt-5.4-nano-low", "gpt-5.4-nano-medium", "gpt-5.4-nano-high", "gpt-5.4-nano-xhigh"]),
        ("Claude Sonnet 4.5", &["claude-4.5-sonnet"]),
        ("GPT-5.1", &["gpt-5.1-low", "gpt-5.1", "gpt-5.1-high"]),
        ("Gemini 3 Flash", &["gemini-3-flash"]),
        ("Gemini 3.5 Flash", &["gemini-3.5-flash"]),
        ("Claude Sonnet 4", &["claude-4-sonnet"]),
        ("GPT-5 Mini", &["gpt-5-mini"]),
        ("Kimi K3", &["kimi-k3-low", "kimi-k3-high", "kimi-k3-max"]),
        ("Kimi K2.7 Code", &["kimi-k2.7-code"]),
        ("GLM 5.2", &["glm-5.2-high", "glm-5.2-max"]),
    ];
    families
        .into_iter()
        .flat_map(|(name, slugs)| {
            slugs.iter().map(move |&slug| ModelSlugEntry {
                slug: slug.to_string(),
                display_name: Some(name.to_string()),
            })
        })
        .collect()
}

pub fn model_display_name(slug: &str, agent: AgentKind) -> Option<String> {
    match agent_descriptor(agent).model_catalog_format {
        ModelCatalogFormat::ClaudeInitialize => {
            claude_model_metadata(slug).map(|(n, _)| n.to_string())
        }
        ModelCatalogFormat::OpenCodeModels => {
            opencode_model_display_name(slug).map(str::to_string)
        }
        ModelCatalogFormat::CodexDebugModels
        | ModelCatalogFormat::AntigravityModels
        | ModelCatalogFormat::CursorListModels
        | ModelCatalogFormat::PiListModels => None,
    }
}

fn claude_model_metadata(slug: &str) -> Option<(&'static str, &'static str)> {
    match slug {
        "sonnet" => Some(("Sonnet", "Balanced speed and capability for everyday coding tasks.")),
        "opus" => Some(("Opus", "Most capable model — best for complex reasoning and hard problems.")),
        "haiku" => Some(("Haiku", "Fastest and most lightweight — best for quick, simple tasks.")),
        "fable" => Some(("Fable", "Fast, creative model tuned for writing and ideation.")),
        "best" => Some(("Best", "Automatically uses the strongest model available.")),
        "opusplan" => Some(("Opus Plan", "Plans with Opus, then executes with Sonnet.")),
        _ => None,
    }
}

pub fn opencode_model_display_name(slug: &str) -> Option<&'static str> {
    match slug {
        "opencode/nemotron-3-ultra-free" => Some("Nemotron 3 Ultra (Free)"),
        "opencode/nemotron-3.5-lightning-free" => Some("Nemotron 3.5 Lightning (Free)"),
        "opencode/big-pickle" => Some("Big Pickle"),
        "opencode/deepseek-v4-flash-free" => Some("DeepSeek V4 Flash (Free)"),
        "opencode/hy3-free" => Some("HY3 (Free)"),
        "opencode/laguna-s-2.1-free" => Some("Laguna S 2.1 (Free)"),
        "opencode/mimo-v2.5-free" => Some("MiMo V2.5 (Free)"),
        "opencode-go/deepseek-v4-flash" => Some("DeepSeek V4 Flash"),
        "opencode-go/deepseek-v4-pro" => Some("DeepSeek V4 Pro"),
        "opencode-go/glm-5.1" => Some("GLM 5.1"),
        "opencode-go/glm-5.2" => Some("GLM 5.2"),
        "opencode-go/glm-5.3" => Some("GLM 5.3"),
        "opencode-go/gpt-5.6-luna" => Some("GPT-5.6 Luna"),
        "opencode-go/grok-4.5" => Some("Grok 4.5"),
        "opencode-go/hy3" => Some("HY3"),
        "opencode-go/kimi-k2.6" => Some("Kimi K2.6"),
        "opencode-go/kimi-k2.7-code" => Some("Kimi K2.7 Code"),
        "opencode-go/kimi-k3" => Some("Kimi K3"),
        "opencode-go/mimo-v2.5" => Some("MiMo V2.5"),
        "opencode-go/mimo-v2.5-pro" => Some("MiMo V2.5 Pro"),
        "opencode-go/minimax-m2.7" => Some("MiniMax M2.7"),
        "opencode-go/minimax-m3" => Some("MiniMax M3"),
        "opencode-go/qwen3.6-plus" => Some("Qwen3.6 Plus"),
        "opencode-go/qwen3.7-max" => Some("Qwen3.7 Max"),
        "opencode-go/qwen3.7-plus" => Some("Qwen3.7 Plus"),
        "opencode-go/qwen3.8-max" => Some("Qwen3.8 Max"),
        "openrouter/~anthropic/claude-sonnet-latest" => Some("Claude Sonnet (Latest)"),
        "openrouter/~anthropic/claude-opus-latest" => Some("Claude Opus (Latest)"),
        "openrouter/~anthropic/claude-haiku-latest" => Some("Claude Haiku (Latest)"),
        "openrouter/~openai/gpt-latest" => Some("GPT (Latest)"),
        "openrouter/~openai/gpt-mini-latest" => Some("GPT Mini (Latest)"),
        "openrouter/~x-ai/grok-latest" => Some("Grok (Latest)"),
        "openrouter/~deepseek/deepseek-v4-flash-latest" => Some("DeepSeek V4 Flash (Latest)"),
        "openrouter/~moonshotai/kimi-latest" => Some("Kimi (Latest)"),
        "openrouter/anthropic/claude-3.5-sonnet" => Some("Claude 3.5 Sonnet"),
        "openrouter/anthropic/claude-3.5-haiku" => Some("Claude 3.5 Haiku"),
        "openrouter/anthropic/claude-3-opus" => Some("Claude 3 Opus"),
        "openrouter/openai/gpt-4o" => Some("GPT-4o"),
        "openrouter/openai/gpt-4o-mini" => Some("GPT-4o Mini"),
        "openrouter/openai/o1" => Some("OpenAI o1"),
        "openrouter/openai/o3-mini" => Some("OpenAI o3-mini"),
        "openrouter/x-ai/grok-4.5" => Some("Grok 4.5"),
        "openrouter/meta-llama/llama-3.3-70b-instruct" => Some("Llama 3.3 70B"),
        "openrouter/mistralai/mistral-large" => Some("Mistral Large"),
        "openrouter/deepseek/deepseek-chat" => Some("DeepSeek Chat"),
        "openrouter/deepseek/deepseek-r1" => Some("DeepSeek R1"),
        "openrouter/qwen/qwen-2.5-coder-32b-instruct" => Some("Qwen 2.5 Coder 32B"),
        "openrouter/qwen/qwen3-coder" => Some("Qwen3 Coder"),
        "openrouter/nvidia/nemotron-3-ultra-550b-a55b" => Some("Nemotron 3 Ultra 550B"),
        "openrouter/anthropic/claude-opus-4" => Some("Claude Opus 4"),
        "openrouter/anthropic/claude-sonnet-4" => Some("Claude Sonnet 4"),
        _ => None,
    }
}

fn codex_fallback_ceiling(slug: &str) -> AgentEffort {
    match slug {
        "gpt-5.6-sol" | "gpt-5.6-terra" => AgentEffort::Ultra,
        "gpt-5.6-luna" => AgentEffort::Max,
        "gpt-5.5" | "gpt-5.4" | "gpt-5.4-mini" => AgentEffort::Xhigh,
        _ => AgentEffort::Ultra,
    }
}

fn fallback_effort_options(agent: AgentKind, slug: &str) -> Vec<AgentEffortOption> {
    let descriptor = agent_descriptor(agent);
    let all = effort_static_options(agent);
    if descriptor.model_catalog_format != ModelCatalogFormat::CodexDebugModels {
        return all;
    }
    let ceiling = codex_fallback_ceiling(slug);
    all.into_iter()
        .filter(|o| o.level.rank() >= AgentEffort::Low.rank() && o.level.rank() <= ceiling.rank())
        .collect()
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn static_antigravity_groups() -> Vec<ModelFamily> {
    let entries = ANTIGRAVITY_FALLBACK_MODELS
        .iter()
        .map(|(s, d)| ModelSlugEntry {
            slug: (*s).to_string(),
            display_name: Some((*d).to_string()),
        })
        .collect();
    group_antigravity_models(entries)
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn static_cursor_groups() -> Vec<ModelFamily> {
    group_cursor_models(cursor_fallback_entries())
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn static_fallback_models(agent: AgentKind) -> Vec<String> {
    agent_descriptor(agent).fallback_models
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn static_fallback_profiles(agent: AgentKind) -> Vec<AgentModelProfile> {
    let descriptor = agent_descriptor(agent);
    match descriptor.model_catalog_format {
        ModelCatalogFormat::AntigravityModels => {
            let groups = static_antigravity_groups();
            ANTIGRAVITY_FALLBACK_MODELS
                .iter()
                .map(|(slug, display)| AgentModelProfile {
                    slug: (*slug).to_string(),
                    display_name: Some((*display).to_string()),
                    description: None,
                    effort_options: variant_effort_options(slug, agent, &groups),
                })
                .collect()
        }
        ModelCatalogFormat::CursorListModels => {
            let groups = static_cursor_groups();
            cursor_fallback_entries()
                .into_iter()
                .map(|entry| {
                    let options = variant_effort_options(&entry.slug, agent, &groups);
                    AgentModelProfile {
                        slug: entry.slug,
                        display_name: entry.display_name,
                        description: None,
                        effort_options: options,
                    }
                })
                .collect()
        }
        ModelCatalogFormat::ClaudeInitialize
        | ModelCatalogFormat::CodexDebugModels
        | ModelCatalogFormat::OpenCodeModels
        | ModelCatalogFormat::PiListModels => descriptor
            .fallback_models
            .into_iter()
            .map(|slug| {
                let description = if descriptor.model_catalog_format == ModelCatalogFormat::ClaudeInitialize {
                    claude_model_metadata(&slug).map(|(_, d)| d.to_string())
                } else {
                    None
                };
                let effort_options = fallback_effort_options(agent, &slug);
                AgentModelProfile {
                    display_name: model_display_name(&slug, agent),
                    slug,
                    description,
                    effort_options,
                }
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn cli_fixtures_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../FlotillaUnitTests/AgentFixtures/cli")
    }

    #[test]
    fn parses_captured_cli_fixtures() {
        let claude = std::fs::read_to_string(cli_fixtures_dir().join("claude-initialize.jsonl")).unwrap();
        let claude_profiles = parse_claude_initialize_models(claude).unwrap();
        assert!(!claude_profiles.is_empty());
        assert!(!claude_profiles.iter().any(|p| p.slug == "default"));

        let codex = std::fs::read_to_string(cli_fixtures_dir().join("codex-debug-models.json")).unwrap();
        let codex_profiles = parse_codex_model_catalog(codex).unwrap();
        assert!(!codex_profiles.is_empty());

        let opencode = std::fs::read_to_string(cli_fixtures_dir().join("opencode-models-verbose.txt")).unwrap();
        let opencode_profiles = parse_opencode_verbose_model_list(opencode);
        assert!(!opencode_profiles.is_empty());
        assert!(opencode_profiles.iter().all(|p| p.display_name.is_some()));

        let agy_models = std::fs::read_to_string(cli_fixtures_dir().join("agy-models.txt")).unwrap();
        let agy_entries = parse_antigravity_model_entries(agy_models);
        assert!(!agy_entries.is_empty());
        let agy_groups = group_antigravity_models(agy_entries);
        assert!(!agy_groups.is_empty());

        let agy_help = std::fs::read_to_string(cli_fixtures_dir().join("agy-help.txt")).unwrap();
        let agy_efforts = parse_antigravity_effort_levels(agy_help);
        assert!(agy_efforts.contains(&AgentEffort::Low));
        assert!(agy_efforts.contains(&AgentEffort::High));

        let cursor = std::fs::read_to_string(cli_fixtures_dir().join("cursor-list-models.txt")).unwrap();
        let cursor_entries = parse_cursor_model_list(cursor);
        let cursor_groups = group_cursor_models(cursor_entries);
        assert_eq!(cursor_groups.first().map(|g| g.display_name.as_str()), Some("Auto"));
    }

    #[test]
    fn pi_table_keeps_provider_nested_ids_and_thinking_support() {
        let table = std::fs::read_to_string(cli_fixtures_dir().join("pi-list-models.txt")).unwrap();
        let profiles = parse_pi_model_table(table);
        let slugs: Vec<_> = profiles.iter().map(|p| p.slug.as_str()).collect();
        assert_eq!(slugs, ["fake/plain", "fake/shared", "fake/vendor/nested-think", "other/shared"]);
        assert!(profiles[1].effort_options.is_empty());
        assert_eq!(profiles[3].effort_options, effort_static_options(AgentKind::Pi));

        let reordered = parse_pi_model_table("Update available\nmodel  extra  provider\nm/x  1  p\nbroken\n".into());
        assert_eq!(reordered[0].slug, "p/m/x");
        assert_eq!(reordered.len(), 1);
        assert!(parse_pi_model_table("No models available. Use /login to log in.\n".into()).is_empty());
        assert!(static_fallback_profiles(AgentKind::Pi).is_empty());
    }

    #[test]
    fn pi_names_replace_slugs_and_shared_names_stay_distinct() {
        let table = std::fs::read_to_string(cli_fixtures_dir().join("pi-list-models.txt")).unwrap();
        let mut profiles = parse_pi_model_table(table);
        let labels = |profiles: &[AgentModelProfile]| -> Vec<String> {
            profiles.iter().map(|p| p.display_name.clone().unwrap()).collect()
        };
        let slugs = labels(&profiles);
        apply_pi_model_names(&mut profiles, "not json\n{\"type\":\"response\",\"success\":false}\n");
        assert_eq!(labels(&profiles), slugs);

        let rpc = r#"{"type":"extension_ui_request"}
{"type":"response","command":"get_available_models","success":true,"data":{"models":[{"provider":"fake","id":"plain","name":"Plain 1.0"},{"provider":"fake","id":"shared","name":"Shared"},{"provider":"other","id":"shared","name":"Shared"},{"provider":"fake","id":"unlisted","name":"Plain 1.0"}]}}"#;
        apply_pi_model_names(&mut profiles, rpc);
        assert_eq!(
            labels(&profiles),
            ["Plain 1.0", "Shared (fake/shared)", "fake/vendor/nested-think", "Shared (other/shared)"]
        );
    }

    #[test]
    fn pi_models_list_the_newest_version_of_each_family_first() {
        let table = "provider model
anthropic claude-haiku-4-5
anthropic claude-opus-4-5
anthropic claude-opus-4-5-20251101
anthropic claude-opus-4-8
anthropic claude-opus-5
anthropic claude-opus-5-6
llama.cpp preset-1
llama.cpp cached-9
openai gpt-5.10
openai gpt-5.9
openai gpt-5.9-mini
";
        let slugs: Vec<_> = parse_pi_model_table(table.into()).into_iter().map(|p| p.slug).collect();
        assert_eq!(
            slugs,
            [
                "anthropic/claude-haiku-4-5",
                "anthropic/claude-opus-5-6",
                "anthropic/claude-opus-5",
                "anthropic/claude-opus-4-8",
                "anthropic/claude-opus-4-5",
                "anthropic/claude-opus-4-5-20251101",
                "llama.cpp/preset-1",
                "llama.cpp/cached-9",
                "openai/gpt-5.10",
                "openai/gpt-5.9",
                "openai/gpt-5.9-mini",
            ]
        );
    }
}
