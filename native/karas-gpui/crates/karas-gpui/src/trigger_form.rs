//! The triggers of a bot: their list in its editor, and the form for one of them.

use std::sync::Arc;

use chrono::{Datelike, Local, TimeZone};
use gpui::{
    AnyElement, Context, CursorStyle, Div, Entity, FontWeight, Hsla, Pixels, SharedString, div,
    prelude::*, px,
};
use karas_core::i18n::{Lang, Trouble, tr};
use karas_core::triggers::{
    FEWEST_MINUTES, Preview, Run, Said, Schedule, Setup, Source, Stage, Trigger, When, stage_name, zone,
};

use crate::components::{KarasTextInput, svg_icon};
use crate::dialog::{dialog, folder_field, form_footer, input_field, label, labelled, scrolled};
use crate::mark::Key;
use crate::motion::{rotating_chevron, toggle_switch};
use crate::settings_modal::{pill_btn, segmented_control};
use crate::theme::{KarasTheme, with_alpha};

const LATE: [(u32, &str, &str); 4] =
    [(15, "15 min", "15 分钟"), (60, "1 hour", "1 小时"), (240, "4 hours", "4 小时"), (720, "12 hours", "12 小时")];
const PER_HOUR: [u32; 4] = [2, 6, 12, 30];
const SHOWN_RUNS: usize = 5;

/// What can be done with triggers.
#[derive(Debug, Clone)]
pub enum TriggerAct {
    New,
    Open(String),
    Turn(String, bool),
    /// Changes the open form.
    Set(Change),
    PickFolder,
    Save,
    Delete,
    Try,
    RunNow,
    /// Opens the session of a run.
    Show(String),
    Close,
}

#[derive(Debug, Clone)]
pub enum Change {
    Kind(Kind),
    Day(u8),
    InHours(bool),
    ToMain(bool),
    Late(u32),
    Waits(bool),
    MostPerHour(u32),
    Bot(String),
    Advanced,
}

pub type OnTrigger = Arc<dyn Fn(TriggerAct)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Daily,
    Weekdays,
    Weekly,
    Every,
    Cron,
}

/// What is typed in the form.
pub struct Fields {
    pub name: Entity<KarasTextInput>,
    pub time: Entity<KarasTextInput>,
    pub every: Entity<KarasTextInput>,
    pub cron: Entity<KarasTextInput>,
    pub prompt: Entity<KarasTextInput>,
    pub zone: Entity<KarasTextInput>,
    pub most_runs: Entity<KarasTextInput>,
    pub most_hours: Entity<KarasTextInput>,
}

impl Fields {
    pub fn new<T: 'static>(th: &KarasTheme, cx: &mut Context<T>) -> Self {
        let mut field = |multiline: bool| {
            let input = cx.new(|cx| {
                let mut input = KarasTextInput::new(cx, "", multiline, !multiline);
                input.font_size = 12.5;
                input.apply_theme(th);
                input
            });
            // What is typed changes when it fires next.
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            input
        };
        Self {
            name: field(false),
            time: field(false),
            every: field(false),
            cron: field(false),
            prompt: field(true),
            zone: field(false),
            most_runs: field(false),
            most_hours: field(false),
        }
    }

    pub fn apply_language<T>(&self, lang: Lang, cx: &mut Context<T>) {
        let here = zone("").ok().and_then(|zone| zone.iana_name().map(str::to_string));
        let here = here.unwrap_or_default();
        let zone = match lang {
            Lang::Zh => format!("跟随这台电脑（{here}）"),
            Lang::En => format!("This computer's ({here})"),
        };
        let name = tr(lang, "Optional, such as Morning brief", "可不填，比如：早间简报");
        for (input, text) in [(&self.name, name.to_string()), (&self.zone, zone)] {
            input.update(cx, |input, _| input.placeholder = text.into());
        }
    }

    pub fn all(&self) -> [&Entity<KarasTextInput>; 8] {
        [
            &self.name, &self.time, &self.every, &self.cron, &self.prompt, &self.zone,
            &self.most_runs, &self.most_hours,
        ]
    }
}

/// What is chosen in the form.
#[derive(Debug, Clone)]
pub struct Form {
    /// Of the trigger that is changed, `None` for a new one.
    pub id: Option<String>,
    bot: String,
    on: bool,
    kind: Kind,
    days: Vec<u8>,
    in_hours: bool,
    to_main: bool,
    pub folder: String,
    late_minutes: u32,
    waits: bool,
    most_per_hour: u32,
    advanced: bool,
    pub preview: Option<Preview>,
    pub wrong: Option<Said>,
}

impl Form {
    pub fn new<T>(bot: &str, folder: String, lang: Lang, fields: &Fields, cx: &mut Context<T>) -> Self {
        let prompt = tr(lang, "Do your scheduled work now.", "现在开始做这次的例行工作。");
        let setup = Setup {
            name: String::new(),
            bot: bot.to_string(),
            on: true,
            source: Source::Schedule(Schedule {
                when: When::Days { days: (1..=7).collect(), hour: 9, minute: 0 },
                timezone: String::new(),
            }),
            prompt: prompt.to_string(),
            to_main: false,
            folder,
            late_minutes: 240,
            waits: false,
            most_per_hour: 12,
        };
        Self::fill(None, &setup, fields, cx).expect("it is a schedule")
    }

    /// `None` for what this form can't change.
    pub fn of<T>(trigger: &Trigger, fields: &Fields, cx: &mut Context<T>) -> Option<Self> {
        Self::fill(Some(trigger.id.clone()), &trigger.setup, fields, cx)
    }

    fn fill<T>(id: Option<String>, setup: &Setup, fields: &Fields, cx: &mut Context<T>) -> Option<Self> {
        let Source::Schedule(schedule) = &setup.source else { return None };
        let mut form = Self {
            id,
            bot: setup.bot.clone(),
            on: setup.on,
            kind: Kind::Daily,
            days: (1..=5).collect(),
            in_hours: false,
            to_main: setup.to_main,
            folder: setup.folder.clone(),
            late_minutes: setup.late_minutes,
            waits: setup.waits,
            most_per_hour: setup.most_per_hour,
            advanced: false,
            preview: None,
            wrong: None,
        };
        let number = |number: &Option<u32>| number.map(|n| n.to_string()).unwrap_or_default();
        let (mut time, mut every, mut cron) = ("09:00".to_string(), "30".to_string(), "0 9 * * *".to_string());
        let (mut most_runs, mut most_hours) = Default::default();
        match &schedule.when {
            When::Days { days, hour, minute } => {
                form.kind = match days[..] {
                    [1, 2, 3, 4, 5, 6, 7] => Kind::Daily,
                    [1, 2, 3, 4, 5] => Kind::Weekdays,
                    _ => Kind::Weekly,
                };
                form.days = days.clone();
                time = format!("{hour:02}:{minute:02}");
            }
            When::Every { minutes, most_runs: runs, most_hours: hours } => {
                form.kind = Kind::Every;
                form.in_hours = minutes % 60 == 0;
                every = if form.in_hours { minutes / 60 } else { *minutes }.to_string();
                (most_runs, most_hours) = (number(runs), number(hours));
            }
            When::Cron { expression } => {
                (form.kind, form.advanced) = (Kind::Cron, true);
                cron = expression.clone();
            }
        }
        let texts = [
            (&fields.name, setup.name.clone()),
            (&fields.time, time),
            (&fields.every, every),
            (&fields.cron, cron),
            (&fields.prompt, setup.prompt.clone()),
            (&fields.zone, schedule.timezone.clone()),
            (&fields.most_runs, most_runs),
            (&fields.most_hours, most_hours),
        ];
        for (input, text) in texts {
            input.update(cx, |input, cx| input.set_text(text, cx));
        }
        Some(form)
    }

    pub fn change(&mut self, change: Change) {
        self.preview = None;
        self.wrong = None;
        match change {
            Change::Kind(kind) => {
                if kind == Kind::Weekly && self.kind != Kind::Weekly {
                    self.days = vec![1];
                }
                self.kind = kind;
            }
            Change::Day(day) => match self.days.iter().position(|d| *d == day) {
                Some(at) => drop(self.days.remove(at)),
                None => {
                    self.days.push(day);
                    self.days.sort_unstable();
                }
            },
            Change::InHours(hours) => self.in_hours = hours,
            Change::ToMain(main) => self.to_main = main,
            Change::Late(minutes) => self.late_minutes = minutes,
            Change::Waits(waits) => self.waits = waits,
            Change::MostPerHour(most) => self.most_per_hour = most,
            Change::Bot(bot) => self.bot = bot,
            Change::Advanced => self.advanced = !self.advanced,
        }
    }

    /// What the form says, or what is wrong with it.
    pub fn setup(&self, fields: &Fields, cx: &gpui::App) -> anyhow::Result<Setup> {
        let text = |input: &Entity<KarasTextInput>| input.read(cx).text().trim().to_string();
        let days = match self.kind {
            Kind::Daily => (1..=7).collect(),
            Kind::Weekdays => (1..=5).collect(),
            _ => self.days.clone(),
        };
        let when = match self.kind {
            Kind::Daily | Kind::Weekdays | Kind::Weekly => {
                let (hour, minute) = read_time(&text(&fields.time)).ok_or(Trouble(
                    "write the time like 09:00",
                    "时间写成 09:00 这样",
                ))?;
                When::Days { days, hour, minute }
            }
            Kind::Every => {
                let number = read_number(&text(&fields.every))?;
                let minutes = number.unwrap_or(0).saturating_mul(if self.in_hours { 60 } else { 1 });
                When::Every {
                    minutes,
                    most_runs: read_number(&text(&fields.most_runs))?,
                    most_hours: read_number(&text(&fields.most_hours))?,
                }
            }
            Kind::Cron => When::Cron { expression: text(&fields.cron) },
        };
        let setup = Setup {
            name: text(&fields.name),
            bot: self.bot.clone(),
            on: self.on,
            source: Source::Schedule(Schedule { when, timezone: text(&fields.zone) }),
            prompt: text(&fields.prompt),
            to_main: self.to_main,
            folder: self.folder.clone(),
            late_minutes: self.late_minutes,
            waits: self.waits,
            most_per_hour: self.most_per_hour,
        };
        setup.check()?;
        Ok(setup)
    }
}

/// `9`, `9:05`, `0905` and `９：05` are times.
fn read_time(text: &str) -> Option<(u8, u8)> {
    let text = text.replace('：', ":");
    let (hour, minute) = match text.split_once(':') {
        Some(parts) => parts,
        None if text.len() > 2 && text.is_ascii() => text.split_at(text.len() - 2),
        None => (text.as_str(), "0"),
    };
    let digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit()).then(|| part.parse().ok()).flatten();
    let (hour, minute) = (digits(hour)?, digits(minute)?);
    (hour < 24 && minute < 60).then_some((hour, minute))
}

fn read_number(text: &str) -> anyhow::Result<Option<u32>> {
    if text.is_empty() {
        return Ok(None);
    }
    text.parse().map(Some).map_err(|_| Trouble("write a whole number", "请填整数").into())
}

fn day_name(day: u8, lang: Lang) -> &'static str {
    const DAYS: [(&str, &str); 7] = [
        ("Mon", "周一"), ("Tue", "周二"), ("Wed", "周三"), ("Thu", "周四"), ("Fri", "周五"),
        ("Sat", "周六"), ("Sun", "周日"),
    ];
    let (en, zh) = DAYS[usize::from(day.clamp(1, 7)) - 1];
    tr(lang, en, zh)
}

/// When it goes off, in words.
fn describe(source: &Source, lang: Lang) -> String {
    let schedule = match source {
        Source::Schedule(schedule) => schedule,
        Source::Stream { template, .. } => return template.clone(),
    };
    let zh = lang == Lang::Zh;
    let words = match &schedule.when {
        When::Days { days, hour, minute } => {
            let days = match days[..] {
                [1, 2, 3, 4, 5, 6, 7] => tr(lang, "Every day", "每天").to_string(),
                [1, 2, 3, 4, 5] => tr(lang, "Weekdays", "工作日").to_string(),
                _ => {
                    let names: Vec<_> = days.iter().map(|day| day_name(*day, lang)).collect();
                    names.join(tr(lang, ", ", "、"))
                }
            };
            format!("{days}{}{hour:02}:{minute:02}", tr(lang, " at ", " "))
        }
        When::Every { minutes, .. } => match (minutes % 60 == 0, minutes / 60) {
            (true, 1) => tr(lang, "Every hour", "每小时").to_string(),
            (true, hours) if zh => format!("每 {hours} 小时"),
            (true, hours) => format!("Every {hours} hours"),
            (false, _) if zh => format!("每 {minutes} 分钟"),
            (false, _) => format!("Every {minutes} minutes"),
        },
        When::Cron { expression } => format!("cron {expression}"),
    };
    match schedule.timezone.as_str() {
        "" => words,
        zone if zh => format!("{words}（{zone}）"),
        zone => format!("{words} ({zone})"),
    }
}

/// A time as one says it: only the hour today, and the day as well otherwise.
fn say_time(at: i64, now: i64, lang: Lang) -> String {
    let local = |ms: i64| Local.timestamp_millis_opt(ms).single().unwrap_or_default();
    let (at, now) = (local(at), local(now));
    let time = at.format("%H:%M");
    match (at.date_naive() - now.date_naive()).num_days() {
        0 => format!("{} {time}", tr(lang, "today", "今天")),
        1 => format!("{} {time}", tr(lang, "tomorrow", "明天")),
        -1 => format!("{} {time}", tr(lang, "yesterday", "昨天")),
        2..=6 => format!("{} {time}", day_name(at.weekday().number_from_monday() as u8, lang)),
        _ if lang == Lang::Zh => format!("{}月{}日 {time}", at.month(), at.day()),
        _ => format!("{} {time}", at.format("%b %-d")),
    }
}

/// What the sidebar says of a bot's triggers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// The next time, shorter than `text`. Empty if something is wrong.
    pub short: SharedString,
    pub text: SharedString,
}

impl Note {
    pub fn of(triggers: &[Trigger], bot: &str, now: i64, lang: Lang) -> Option<Self> {
        let own = || triggers.iter().filter(|t| t.setup.bot == bot);
        if let Some(run) = own().find_map(Trigger::trouble) {
            let text = format!(
                "{} · {}",
                tr(lang, "Trigger", "触发器"),
                outcome(run, lang)
            );
            return Some(Self { short: SharedString::default(), text: text.into() });
        }
        let next = own().filter_map(|t| t.next(now)).min()?;
        let at = Local.timestamp_millis_opt(next).single()?;
        // Within a day the hour says it all.
        let short = if next - now <= 24 * 3_600_000 {
            at.format("%H:%M").to_string()
        } else if next - now < 6 * 24 * 3_600_000 {
            day_name(at.weekday().number_from_monday() as u8, lang).to_string()
        } else {
            format!("{}/{}", at.month(), at.day())
        };
        let text = format!("{} {}", tr(lang, "Next run", "下次运行"), say_time(next, now, lang));
        Some(Self { short: short.into(), text: text.into() })
    }
}

/// What became of a run, and why.
fn outcome(run: &Run, lang: Lang) -> String {
    let mut words = stage_name(run.stage, lang).to_string();
    if run.times > 1 {
        words += &format!(" ×{}", run.times);
    }
    if let Some(why) = &run.why {
        words += tr(lang, ": ", "：");
        words += why.text(lang);
    }
    words
}

fn colour(stage: Stage, th: KarasTheme) -> Hsla {
    match stage {
        Stage::Done => th.success,
        Stage::Failed | Stage::Unsure => th.danger,
        Stage::Missed | Stage::Limited | Stage::Skipped => th.warning,
        Stage::Waiting | Stage::Sending | Stage::Running => th.primary,
        Stage::Cancelled | Stage::Tried => th.muted_fg,
    }
}

fn dot(stage: Stage, th: KarasTheme) -> Div {
    div().size(px(6.0)).flex_shrink_0().rounded_full().bg(colour(stage, th))
}

fn hint(text: impl Into<SharedString>, th: KarasTheme) -> Div {
    div().text_size(px(11.5)).text_color(with_alpha(th.muted_fg, 0.9)).child(text.into())
}

/// What the list and the form show beside the triggers.
#[derive(Clone)]
pub struct Shown {
    pub now: i64,
    /// Another open Karas fires instead.
    pub elsewhere: bool,
    /// They can't be read or saved.
    pub problem: Option<Said>,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub on: OnTrigger,
}

impl Shown {
    fn does(&self, act: TriggerAct) -> impl Fn() + 'static {
        let on = self.on.clone();
        move || on(act.clone())
    }

    fn sets(&self, change: Change) -> Arc<dyn Fn() + 'static> {
        Arc::new(self.does(TriggerAct::Set(change)))
    }

    /// Whether they fire at all.
    fn note(&self) -> Div {
        let (th, lang) = (self.theme, self.lang);
        if let Some(problem) = &self.problem {
            return hint(problem.text(lang).to_string(), th).text_color(th.danger);
        }
        if self.elsewhere {
            let text = tr(
                lang,
                "Another open Karas fires its triggers. These wait until it is closed.",
                "另一个打开的 Karas 正在负责触发，关闭它之后这里的才会触发。",
            );
            return hint(text, th).text_color(th.warning);
        }
        let text = tr(lang, "Triggers only fire while Karas is open.", "Karas 开着时才会触发。");
        hint(text, th)
    }
}

/// The triggers of the bot that is edited.
pub fn render_triggers(triggers: &[&Trigger], p: &Shown) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let on_new = p.does(TriggerAct::New);
    let head = div()
        .flex()
        .items_center()
        .justify_between()
        .child(label(tr(lang, "Triggers", "触发器"), th))
        .child(
            div()
                .key("trigger-new")
                .flex()
                .items_center()
                .gap(px(4.0))
                .px(px(7.0))
                .py(px(3.0))
                .mr(px(-7.0))
                .rounded(px(6.0))
                .cursor(CursorStyle::PointingHand)
                .text_size(px(12.0))
                .text_color(th.muted_fg)
                .hover(move |s| s.bg(th.hover).text_color(th.fg))
                .on_click(move |_, _, _| on_new())
                .child(svg_icon("icons/plus.svg", 11.0, th.muted_fg))
                .child(tr(lang, "New trigger", "新建触发器")),
        );
    let rows = triggers.iter().enumerate().map(|(at, trigger)| {
        let row = trigger_row(trigger, p);
        div().when(at > 0, |d| d.border_t_1().border_color(with_alpha(th.border, 0.55))).child(row)
    });
    let list = div()
        .overflow_hidden()
        .rounded(px(8.0))
        .bg(th.muted)
        .border_1()
        .border_color(th.border)
        .children(rows);
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(head)
        .when(!triggers.is_empty(), |d| d.child(list))
        .child(if triggers.is_empty() && p.problem.is_none() && !p.elsewhere {
            hint(
                tr(
                    lang,
                    "Wakes this bot at set times, while Karas is open.",
                    "到点自动叫醒这个机器人，Karas 开着时才会触发。",
                ),
                th,
            )
        } else {
            p.note()
        })
        .into_any_element()
}

fn trigger_row(trigger: &Trigger, p: &Shown) -> impl IntoElement {
    let (th, lang) = (p.theme, p.lang);
    let (id, setup) = (&trigger.id, &trigger.setup);
    let when = describe(&setup.source, lang);
    let mut about = Vec::new();
    if !setup.name.is_empty() {
        about.push(when.clone());
    }
    about.push(match trigger.next(p.now) {
        Some(next) => format!("{} {}", tr(lang, "next", "下次"), say_time(next, p.now, lang)),
        None if !setup.on => tr(lang, "off", "已停用").to_string(),
        None => tr(lang, "no next time", "没有下一次").to_string(),
    });
    let on_open = p.does(TriggerAct::Open(id.clone()));
    let line = || div().truncate().text_size(px(11.5));
    // A test isn't what became of it.
    let last = trigger.state.runs.iter().rfind(|run| run.stage != Stage::Tried).map(|run| {
        let bad = matches!(run.stage, Stage::Failed | Stage::Unsure);
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(dot(run.stage, th))
            .child(
                line()
                    .flex_1()
                    .min_w_0()
                    .text_color(if bad { th.danger } else { th.muted_fg })
                    .child(format!("{} · {}", say_time(run.at, p.now, lang), outcome(run, lang))),
            )
    });
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .pr(px(10.0))
        .child(
            div()
                .key(SharedString::from(format!("trigger-{id}")))
                .flex_1()
                .min_w_0()
                .px(px(10.0))
                .py(px(7.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .on_click(move |_, _, _| on_open())
                .child(
                    div()
                        .truncate()
                        .text_size(px(12.5))
                        .text_color(if setup.on { th.fg } else { th.muted_fg })
                        .child(if setup.name.is_empty() { when } else { setup.name.clone() }),
                )
                .child(line().text_color(th.muted_fg).child(about.join(" · ")))
                .children(last),
        )
        .child(toggle_switch(
            SharedString::from(format!("trigger-on-{id}")),
            setup.on,
            th,
            Arc::new(p.does(TriggerAct::Turn(id.clone(), !setup.on))),
        ))
}

pub struct FormProps<'a> {
    pub form: &'a Form,
    pub fields: &'a Fields,
    /// What it says, or what is wrong with that.
    pub setup: anyhow::Result<Setup>,
    /// As it is saved.
    pub trigger: Option<&'a Trigger>,
    /// Ids and names.
    pub bots: Vec<(String, String)>,
    /// The sessions that can be opened.
    pub sessions: Vec<String>,
    pub most_height: Pixels,
    pub shown: Shown,
}

pub fn render_trigger_form(p: FormProps<'_>) -> AnyElement {
    let (form, fields, shown) = (p.form, p.fields, &p.shown);
    let (th, lang) = (shown.theme, shown.lang);
    let small = |id: &'static str, input, width: f32| input_field(id, input, th).w(px(width));

    let on_kind = shown.on.clone();
    let kinds = segmented_control(
        "trigger-kind",
        th,
        vec![
            (Kind::Daily, tr(lang, "Every day", "每天")),
            (Kind::Weekdays, tr(lang, "Weekdays", "工作日")),
            (Kind::Weekly, tr(lang, "Weekly", "每周")),
            (Kind::Every, tr(lang, "Repeatedly", "每隔一段")),
        ],
        &form.kind,
        None,
        Arc::new(move |kind| on_kind(TriggerAct::Set(Change::Kind(kind)))),
    );
    let line = || div().flex().flex_wrap().items_center().gap(px(8.0));
    let days = (1..=7).map(|day| {
        let id = format!("trigger-day-{day}");
        pill_btn(id, th, day_name(day, lang), form.days.contains(&day), shown.sets(Change::Day(day)))
    });
    let on_unit = shown.on.clone();
    let when = match form.kind {
        Kind::Cron => line().child(input_field("trigger-cron", &fields.cron, th).flex_1()),
        Kind::Every => line()
            .child(small("trigger-every", &fields.every, 64.0))
            .child(segmented_control(
                "trigger-unit",
                th,
                vec![(false, tr(lang, "minutes", "分钟")), (true, tr(lang, "hours", "小时"))],
                &form.in_hours,
                None,
                Arc::new(move |hours| on_unit(TriggerAct::Set(Change::InHours(hours)))),
            ))
            .child(hint(
                match lang {
                    Lang::Zh => format!("最短 {FEWEST_MINUTES} 分钟"),
                    Lang::En => format!("{FEWEST_MINUTES} minutes at least"),
                },
                th,
            )),
        kind => line()
            .child(small("trigger-time", &fields.time, 72.0))
            .when(kind == Kind::Weekly, |d| d.child(line().gap(px(4.0)).children(days))),
    };
    let next = match (&p.setup, &form.wrong) {
        (_, Some(wrong)) => hint(wrong.text(lang).to_string(), th).text_color(th.danger),
        (Err(err), _) => hint(Said::of(err).text(lang).to_string(), th).text_color(th.danger),
        (Ok(setup), _) => hint(next_times(setup, p.trigger, shown.now, lang), th),
    };

    let mut body = vec![
        labelled(tr(lang, "Name", "名称"), th, input_field("trigger-name", &fields.name, th))
            .into_any_element(),
        labelled(
            tr(lang, "When", "什么时候"),
            th,
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .when(form.kind != Kind::Cron, |d| d.child(kinds))
                .child(when)
                .child(next.key("trigger-next")),
        )
        .into_any_element(),
        labelled(
            tr(lang, "What to do", "要做什么"),
            th,
            input_field("trigger-prompt", &fields.prompt, th).min_h(px(64.0)),
        )
        .child(hint(
            tr(lang, "The bot's instructions apply as well.", "机器人自己的指令也会一起生效。"),
            th,
        ))
        .into_any_element(),
        labelled(tr(lang, "Where", "在哪里做"), th, places(form, shown)).into_any_element(),
        advanced(&p).into_any_element(),
    ];
    if let Some(preview) = &form.preview {
        body.push(render_preview(preview, th, lang).into_any_element());
    }
    if let Some(trigger) = p.trigger.filter(|t| !t.state.runs.is_empty()) {
        body.push(history(trigger, &p.sessions, shown).into_any_element());
    }
    body.push(shown.note().into_any_element());
    let body = scrolled("trigger-form", body, p.most_height);

    let quiet = |id: &'static str, text: &'static str, colour: Hsla, act: TriggerAct| {
        let does = shown.does(act);
        div()
            .key(id)
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(7.0))
            .cursor(CursorStyle::PointingHand)
            .text_size(px(12.0))
            .text_color(colour)
            .hover(move |s| s.bg(with_alpha(colour, 0.14)))
            .on_click(move |_, _, _| does())
            .child(text)
    };
    let saved = form.id.is_some();
    let aside = div()
        .flex()
        .ml(px(-10.0))
        .when(saved, |d| {
            d.child(quiet("trigger-delete", tr(lang, "Delete", "删除"), th.danger, TriggerAct::Delete))
        })
        .child(quiet("trigger-try", tr(lang, "Test", "试跑"), th.fg, TriggerAct::Try))
        .when(saved, |d| {
            d.child(quiet("trigger-run", tr(lang, "Run now", "立即运行"), th.fg, TriggerAct::RunNow))
        });
    let (title, action) = if saved {
        (tr(lang, "Edit trigger", "编辑触发器"), tr(lang, "Save", "保存"))
    } else {
        (tr(lang, "New trigger", "新建触发器"), tr(lang, "Create and turn on", "创建并启用"))
    };
    let on_close: Arc<dyn Fn()> = Arc::new(shown.does(TriggerAct::Close));
    let on_save = shown.does(TriggerAct::Save);
    let footer = form_footer(
        ("trigger-cancel", "trigger-save"),
        Some(aside.into_any_element()),
        action,
        p.setup.is_ok(),
        th,
        lang,
        on_close.clone(),
        move |_, _, _| on_save(),
    );
    dialog("trigger", title, vec![body], footer, on_close, th)
}

/// The next two times, going by what is filled in.
fn next_times(setup: &Setup, saved: Option<&Trigger>, now: i64, lang: Lang) -> String {
    let Source::Schedule(schedule) = &setup.source else { return String::new() };
    let Ok(rule) = schedule.rule() else { return String::new() };
    // A repeating one that is left as it is goes on counting.
    let start = saved.filter(|t| t.setup.on && t.setup.source == setup.source).map_or(now, |t| t.state.start);
    let first = rule.next(start, now);
    let second = first.and_then(|first| rule.next(start, first));
    let say = |at: Option<i64>| at.map(|at| say_time(at, now, lang)).unwrap_or_default();
    let (first, second) = (say(first), say(second));
    match lang {
        Lang::Zh if setup.on => format!("下次：{first}，然后{second}"),
        Lang::Zh => format!("启用后：{first}，然后{second}"),
        Lang::En if setup.on => format!("Next {first}, then {second}"),
        Lang::En => format!("Once it is on: {first}, then {second}"),
    }
}

fn places(form: &Form, shown: &Shown) -> Div {
    let (th, lang) = (shown.theme, shown.lang);
    let on = shown.on.clone();
    let about = if form.to_main {
        tr(
            lang,
            "It goes on in the conversation you have with the bot, once that is free.",
            "接着你和它的主会话往下做，主会话忙时会排队。",
        )
    } else {
        tr(
            lang,
            "Each run starts a new session, listed under the bot.",
            "每次新开一个会话，列在这个机器人下面。",
        )
    };
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(segmented_control(
            "trigger-place",
            th,
            vec![
                (false, tr(lang, "New session", "新会话")),
                (true, tr(lang, "Main session", "主会话")),
            ],
            &form.to_main,
            None,
            Arc::new(move |main| on(TriggerAct::Set(Change::ToMain(main)))),
        ))
        .child(hint(about, th))
}

fn advanced(p: &FormProps<'_>) -> Div {
    let (form, fields, shown) = (p.form, p.fields, &p.shown);
    let (th, lang) = (shown.theme, shown.lang);
    let toggle = shown.sets(Change::Advanced);
    let head = div()
        .key("trigger-advanced")
        .flex()
        .items_center()
        .gap(px(4.0))
        .cursor(CursorStyle::PointingHand)
        .on_click(move |_, _, _| toggle())
        .child(label(tr(lang, "Advanced", "高级"), th))
        .child(rotating_chevron("trigger-advanced-chevron", form.advanced, 11.0, th.muted_fg));
    let out = div().flex().flex_col().gap(px(10.0)).child(head);
    if !form.advanced {
        return out;
    }
    let row = |name: &'static str, control: Div| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(label(name, th).flex_shrink_0())
            .child(control.flex().flex_wrap().justify_end().items_center().gap(px(5.0)).min_w_0())
    };
    let pick = |id: String, name: SharedString, chosen: bool, change: Change| {
        pill_btn(id, th, name, chosen, shown.sets(change))
    };
    let on_folder = shown.does(TriggerAct::PickFolder);
    let folder = folder_field("trigger-folder", &form.folder, th, lang, move |_, _, _| on_folder());
    let late = LATE.map(|(minutes, en, zh)| {
        let chosen = form.late_minutes == minutes;
        pick(format!("trigger-late-{minutes}"), tr(lang, en, zh).into(), chosen, Change::Late(minutes))
    });
    let overlap = [
        (false, tr(lang, "Leave it out", "跳过这次")),
        (true, tr(lang, "Wait for it", "等它跑完")),
    ];
    let overlap = overlap.map(|(waits, name)| {
        pick(format!("trigger-waits-{waits}"), name.into(), form.waits == waits, Change::Waits(waits))
    });
    let most = PER_HOUR.map(|most| {
        let chosen = form.most_per_hour == most;
        pick(format!("trigger-most-{most}"), most.to_string().into(), chosen, Change::MostPerHour(most))
    });
    let cron = if form.kind == Kind::Cron {
        pick("trigger-use-cron".into(), tr(lang, "Back to simple times", "换回简单时间").into(), false, Change::Kind(Kind::Daily))
    } else {
        pick("trigger-use-cron".into(), tr(lang, "Write one", "自己写").into(), false, Change::Kind(Kind::Cron))
    };
    let small = |id: &'static str, input| input_field(id, input, th).w(px(56.0));
    let limits = div()
        .child(small("trigger-most-runs", &fields.most_runs))
        .child(hint(tr(lang, "runs or", "次，或"), th))
        .child(small("trigger-most-hours", &fields.most_hours))
        .child(hint(tr(lang, "hours", "小时"), th));
    let bots = p.bots.iter().map(|(id, name)| {
        pick(format!("trigger-bot-{id}"), name.clone().into(), form.bot == *id, Change::Bot(id.clone()))
    });
    out.when(form.kind == Kind::Every, |d| {
        d.child(row(tr(lang, "Turn off after", "满多少后停用"), limits))
    })
    .child(row(tr(lang, "Cron expression", "cron 表达式"), div().child(cron)))
    .child(row(
        tr(lang, "Time zone", "时区"),
        div().child(input_field("trigger-zone", &fields.zone, th).w(px(230.0))),
    ))
    .when(!form.to_main, |d| {
        d.child(row(tr(lang, "Folder", "文件夹"), div().child(folder.w(px(230.0)))))
    })
    .child(row(tr(lang, "May run late by", "错过后多久内补跑"), div().children(late)))
    .child(row(tr(lang, "If the last run isn't over", "上次还没跑完时"), div().children(overlap)))
    .child(row(tr(lang, "Runs per hour, at most", "每小时最多运行"), div().children(most)))
    .when(form.id.is_some() && p.bots.len() > 1, |d| {
        d.child(row(tr(lang, "Bot", "机器人"), div().children(bots)))
    })
}

fn render_preview(preview: &Preview, th: KarasTheme, lang: Lang) -> Div {
    let verdict = match &preview.but {
        None => hint(
            tr(lang, "It would run now, and the bot would get this:", "现在就能跑，机器人会收到："),
            th,
        ),
        Some(but) => hint(
            format!("{}{}", tr(lang, "It wouldn't run right now: ", "现在还不能跑："), but.text(lang)),
            th,
        )
        .text_color(th.warning),
    };
    labelled(
        tr(lang, "Test, nothing was started", "试跑结果，没有真的启动"),
        th,
        div()
            .key("trigger-preview")
            .p(px(10.0))
            .rounded(px(8.0))
            .border_1()
            .border_dashed()
            .border_color(th.border)
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(verdict)
            .child(div().text_size(px(12.0)).text_color(th.fg).child(preview.text.clone())),
    )
}

fn history(trigger: &Trigger, sessions: &[String], shown: &Shown) -> Div {
    let (th, lang) = (shown.theme, shown.lang);
    let rows = trigger.state.runs.iter().rev().take(SHOWN_RUNS).enumerate().map(|(at, run)| {
        let there = sessions.contains(&run.address);
        let show = shown.does(TriggerAct::Show(run.address.clone()));
        div()
            .key(SharedString::from(format!("trigger-run-{at}")))
            .flex()
            .gap(px(8.0))
            .py(px(3.0))
            .rounded(px(5.0))
            .text_size(px(11.5))
            .when(there, |d| {
                d.cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
                    .on_click(move |_, _, _| show())
            })
            .child(div().h(px(17.0)).flex().items_center().child(dot(run.stage, th)))
            .child(
                div()
                    .w(px(104.0))
                    .flex_shrink_0()
                    .text_color(th.muted_fg)
                    .child(say_time(run.at, shown.now, lang)),
            )
            .child(div().flex_1().min_w_0().text_color(th.fg).child(outcome(run, lang)))
            .when(there, |d| {
                let leads = svg_icon("icons/chevron-right.svg", 11.0, th.muted_fg);
                d.child(div().h(px(17.0)).flex().items_center().child(leads))
            })
    });
    labelled(tr(lang, "Recent", "最近"), th, div().flex().flex_col().children(rows))
        .font_weight(FontWeight::NORMAL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_the_way_people_write_them() {
        for (text, time) in [
            ("09:00", Some((9, 0))), ("9", Some((9, 0))), ("0905", Some((9, 5))), ("930", Some((9, 30))),
            ("２", None), ("9：05", Some((9, 5))), ("24:00", None), ("9:60", None), ("", None),
            ("9:", None), ("+9:00", None), ("nine", None), ("23:59", Some((23, 59))),
        ] {
            assert_eq!(read_time(text), time, "{text:?}");
        }
    }
}
