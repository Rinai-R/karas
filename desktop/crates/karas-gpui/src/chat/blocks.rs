//! The transcript as the blocks the feed shows, and finding text in them.

use gpui::{Div, prelude::*, px};
use karas_core::transcript::{ChatItem, ChatItemKind, SentBy};
use crate::ui::theme::{KarasTheme, with_alpha};

pub(super) enum FeedBlock<'a> {
    Single(&'a ChatItem),
    ActivityGroup {
        key: String,
        items: Vec<&'a ChatItem>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FindMatchState {
    None,
    Matched,
    Active,
}

pub(super) fn block_matches_query(block: &FeedBlock<'_>, needle_lower: &str) -> bool {
    match block {
        FeedBlock::Single(item) => match &item.kind {
            ChatItemKind::User { sender: Some(SentBy::Trigger(event)), .. } => {
                let said = [&event.trigger, &event.prompt, &event.text];
                said.iter().any(|said| said.to_lowercase().contains(needle_lower))
            }
            ChatItemKind::User { text, .. }
            | ChatItemKind::Assistant { text }
            | ChatItemKind::Notice { text }
            | ChatItemKind::Error { text } => text.to_lowercase().contains(needle_lower),
            _ => false,
        },
        FeedBlock::ActivityGroup { items, .. } => items.iter().any(|it| match &it.kind {
            ChatItemKind::Thinking { text } => text.to_lowercase().contains(needle_lower),
            ChatItemKind::Tool(tc) => {
                tc.name.to_lowercase().contains(needle_lower)
                    || tc.summary.to_lowercase().contains(needle_lower)
                    || tc
                        .result
                        .as_deref()
                        .is_some_and(|r| r.to_lowercase().contains(needle_lower))
            }
            _ => false,
        }),
    }
}

pub(super) fn group_chat_items(items: &[ChatItem]) -> Vec<FeedBlock<'_>> {
    let mut blocks = Vec::new();
    let mut pending: Vec<&ChatItem> = Vec::new();
    for item in items {
        match &item.kind {
            ChatItemKind::Thinking { .. } | ChatItemKind::Tool(_) => {
                pending.push(item);
            }
            _ => {
                if !pending.is_empty() {
                    let key = format!("grp-{}", pending[0].id);
                    blocks.push(FeedBlock::ActivityGroup {
                        key,
                        items: std::mem::take(&mut pending),
                    });
                }
                blocks.push(FeedBlock::Single(item));
            }
        }
    }
    if !pending.is_empty() {
        let key = format!("grp-{}", pending[0].id);
        blocks.push(FeedBlock::ActivityGroup {
            key,
            items: pending,
        });
    }
    blocks
}

/// Computes the exact direct-child index inside `chat-feed-scroll` for the active `Cmd+F` match
/// so `ScrollHandle::scroll_to_item(idx)` scrolls the matching message straight into view.
pub fn chat_find_match_scroll_index(
    items: &[ChatItem],
    total_items: usize,
    visible_limit: usize,
    query: &str,
    active_idx: usize,
) -> Option<usize> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return None;
    }
    let total_mem = items.len();
    let all_blocks = group_chat_items(items);
    let block_cap = (visible_limit / 2).max(28);
    let block_start = all_blocks.len().saturating_sub(block_cap);
    let older_in_mem: usize = all_blocks[..block_start]
        .iter()
        .map(|b| match b {
            FeedBlock::Single(_) => 1,
            FeedBlock::ActivityGroup { items, .. } => items.len(),
        })
        .sum();
    let older_count = older_in_mem + total_items.saturating_sub(total_mem);
    let blocks: Vec<FeedBlock<'_>> = all_blocks.into_iter().skip(block_start).collect();
    let matches: Vec<usize> = blocks
        .iter()
        .enumerate()
        .filter_map(|(idx, blk)| block_matches_query(blk, &needle).then_some(idx))
        .collect();
    if matches.is_empty() {
        return None;
    }
    let matched_block_idx = matches[active_idx % matches.len()];
    let offset = usize::from(older_count > 0);
    Some(offset + matched_block_idx)
}

/// Puts a frame around what the search found.
pub(super) fn found_frame(d: Div, found: FindMatchState, th: KarasTheme) -> Div {
    let (border, ground) = match found {
        FindMatchState::None => return d,
        FindMatchState::Matched => (0.38, 0.04),
        FindMatchState::Active => (0.78, 0.08),
    };
    d.px(px(10.0))
        .py(px(8.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(with_alpha(th.primary, border))
        .bg(with_alpha(th.primary, ground))
}

pub(super) fn found_fill(found: FindMatchState, th: KarasTheme) -> Option<gpui::Hsla> {
    match found {
        FindMatchState::Active => Some(with_alpha(th.primary, 0.32)),
        FindMatchState::Matched => Some(with_alpha(th.primary, 0.16)),
        FindMatchState::None => None,
    }
}
