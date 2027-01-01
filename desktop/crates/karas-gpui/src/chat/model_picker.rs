//! The model and the effort of a session, and how models are grouped and named in their menu.

use karas_core::agents::models::AgentLaunch;
use karas_core::transcript::TranscriptSnapshot;

/// The model a session runs, or will once it starts.
pub(crate) fn active_model<'a>(t: &'a TranscriptSnapshot, launch: &'a AgentLaunch) -> &'a str {
    if t.settings.model.is_empty() { &launch.current_model } else { &t.settings.model }
}

pub(crate) fn active_effort<'a>(t: &'a TranscriptSnapshot, launch: &'a AgentLaunch) -> &'a str {
    let efforts = [t.settings.effort.as_str(), launch.current_effort.as_str(), "medium"];
    efforts.into_iter().find(|effort| !effort.is_empty()).unwrap_or_default()
}

/// Whether `m` is the model a session reports, with or without its provider prefix.
pub(crate) fn is_model_selected(
    m: &karas_core::agents::models::AgentModelOption,
    active_model_id: &str,
) -> bool {
    let is_suffix = |long: &str, short: &str| {
        long.strip_suffix(short).is_some_and(|head| head.is_empty() || head.ends_with('/'))
    };
    !active_model_id.is_empty()
        && (is_suffix(active_model_id, &m.id) || is_suffix(&m.id, active_model_id))
}

/// Derives a clean section header from the model's real selector (`id`) and `group`
/// (e.g. `magpie/glm-gateway/gemini-4-neon` -> `"magpie / glm-gateway"`,
/// `magpie/auto/glm-5.3-flash` -> `"magpie / auto"`, `glm-gateway/claude-opus-5-5` -> `"glm-gateway"`).
pub(crate) fn model_picker_group_key(m: &karas_core::agents::models::AgentModelOption) -> String {
    let parts: Vec<&str> = m.id.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() >= 3 {
        format!("{} / {}", parts[0], parts[1])
    } else if parts.len() == 2 {
        parts[0].to_string()
    } else if !m.group.is_empty() {
        m.group.clone()
    } else {
        "Other".to_string()
    }
}

pub(super) fn model_group_sort_rank(group_key: &str) -> u8 {
    if group_key.ends_with("/ auto") || group_key == "auto" {
        2
    } else if group_key.starts_with("magpie / ") {
        1
    } else {
        0
    }
}

/// Strips Magpie's synthetic `" · routing group"` / `" · GLM Gateway"` suffix from the primary
/// model title because the section header and exact monospace selector already show the provider/route.
pub(crate) fn format_model_picker_title(m: &karas_core::agents::models::AgentModelOption) -> (String, bool) {
    let is_auto = m.id.contains("/auto/")
        || m.label.to_ascii_lowercase().contains("routing group");
    let raw = m.display_name().trim();
    let title = if let Some((head, tail)) = raw.split_once(" · ") {
        let tl = tail.trim().to_ascii_lowercase();
        if tl == "routing group" || tl == "glm gateway" || tl == "chatgpt" || tl == "zcode" {
            head.trim().to_string()
        } else {
            raw.to_string()
        }
    } else {
        raw.to_string()
    };
    (title, is_auto)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::message::clean_image_placeholder_lines;

    #[test]
    fn model_picker_derives_subprovider_group_and_strips_routing_group_suffix() {
        let m_auto = karas_core::agents::models::AgentModelOption {
            id: "magpie/auto/glm-5.3-flash".into(),
            label: "GLM-5.3-Flash · routing group".into(),
            group: "magpie".into(),
            description: String::new(),
            efforts: vec![],
            has_efforts: false,
            default_effort: String::new(),
            context_window: 1_000_000,
        };
        assert_eq!(model_picker_group_key(&m_auto), "magpie / auto");
        assert_eq!(
            format_model_picker_title(&m_auto),
            ("GLM-5.3-Flash".to_string(), true)
        );

        let m_gw = karas_core::agents::models::AgentModelOption {
            id: "magpie/glm-gateway/gemini-4-neon".into(),
            label: "Gemini 4 Neon · GLM Gateway".into(),
            group: "magpie".into(),
            description: String::new(),
            efforts: vec![],
            has_efforts: false,
            default_effort: String::new(),
            context_window: 1_048_576,
        };
        assert_eq!(model_picker_group_key(&m_gw), "magpie / glm-gateway");
        assert_eq!(
            format_model_picker_title(&m_gw),
            ("Gemini 4 Neon".to_string(), false)
        );

        assert_eq!(
            clean_image_placeholder_lines("[Image #1, 1568x1295] 这个模型选项", true),
            "这个模型选项"
        );
    }
}
