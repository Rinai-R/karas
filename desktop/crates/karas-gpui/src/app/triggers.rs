//! What the app says of the triggers in the settings.

use gpui::{AnyElement, Context};
use karas_core::bots::triggers::{find_bot, old_schedules, times};
use karas_core::system::config::{TriggerConfig, load_state, save_state};
use karas_core::system::i18n::{Lang, tr};

use super::{KarasApp, app_callbacks};
use crate::settings::settings_modal::SettingsPage;
use crate::settings::trigger_list::{Row, render_triggers};
use crate::sidebar::topic_view::clock;

const TOLD_FILE: &str = "schedules-told.json";

impl KarasApp {
    /// Says once that the schedules from when Karas had its own don't wake a bot anymore.
    pub(super) fn tell_of_old_schedules(&mut self, cx: &mut Context<Self>) {
        let count = old_schedules();
        if count == 0 || load_state::<bool>(TOLD_FILE) {
            return;
        }
        let _ = save_state(TOLD_FILE, &true);
        let text = match self.lang {
            Lang::Zh => format!(
                "Karas 不再自带定时，你原来启用的 {count} 个不会再运行，原文件 triggers.json 还留着。\
                 改用 launchd 或脚本叫醒机器人：让任意一个机器人读 Karas skill triggers，它会帮你换。"
            ),
            Lang::En => format!(
                "Karas has no schedules of its own anymore, so those you had on ({count}) don't run. \
                 triggers.json is still there. launchd or a script can wake a bot instead: have one \
                 read `Karas skill triggers`, and it changes them for you."
            ),
        };
        self.say_for_long(text, cx);
    }

    /// Those of the bot in the editor, and those whose bot can't be told, which nobody else shows.
    pub(super) fn bot_triggers(&self) -> Vec<Row> {
        let bots = &self.workspace.bots;
        let times = times();
        let row = |trigger: &TriggerConfig| {
            let state = match find_bot(bots, &trigger.bot, self.lang) {
                Ok(bot) if bot.id != self.bot_draft.id => return None,
                Ok(_) => Ok(match times.get(&trigger.name).and_then(|times| times.last()) {
                    Some(at) => format!("{} {}", tr(self.lang, "Last came", "上次收到"), clock(*at)),
                    None => tr(self.lang, "Nothing came yet", "还没收到过").to_string(),
                }),
                Err(wrong) => Err(wrong),
            };
            Some(Row { name: trigger.name.clone(), state, icon: trigger.icon.clone() })
        };
        self.cfg.triggers.iter().filter_map(row).collect()
    }

    pub(super) fn view_bot_triggers(&self, cx: &Context<Self>) -> AnyElement {
        let rows = self.exits.bot_triggers.shown().map_or(&[][..], |(rows, _)| rows);
        let on_open = app_callbacks(&cx.entity(), &cx.to_async())(|app, cx| {
            app.open_settings(SettingsPage::Config, cx);
        });
        render_triggers(rows, on_open, self.theme.plain(&self.cfg), self.lang)
    }
}
