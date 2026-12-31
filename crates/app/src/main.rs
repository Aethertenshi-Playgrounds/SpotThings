mod hotkey;
mod icons;

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use iced::border::Radius;
use iced::event::{self, Event};
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::widget::{
    button, column, container, mouse_area, row, scrollable, stack, text, text_input,
};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Shadow, Size, Subscription, Task, Theme,
    window,
};
use spotthings_core::{
    AppEntry, CalcResult, IndexConfig, PathArena, SearchEngine, SearchItemKind, UnifiedResult,
    build_index, clean_exec_args, default_cache_path, discover_apps, discover_roots, evaluate_calc,
    load_arena, save_arena,
};

const SEARCH_INPUT_ID: &str = "spotthings-search-input";
const MAX_RESULTS: usize = 30;
const BASE_CARD_WIDTH: f32 = 800.0;
const ROW_ESTIMATED_HEIGHT: f32 = 56.0;
const MAX_LIST_HEIGHT: f32 = 448.0;
const CALC_CARD_HEIGHT: f32 = 88.0;
const MAX_DRAWER_HEIGHT: f32 = 500.0;
const FOOTER_HEIGHT: f32 = 44.0;
const EMPTY_DRAWER_HEIGHT: f32 = 96.0;
const OPEN_DURATION: Duration = Duration::from_millis(200);
const CLOSE_DURATION: Duration = Duration::from_millis(160);
const EXPAND_DURATION: Duration = Duration::from_millis(250);

// Graphite dark neutral ramp (unslop tokens)
fn surface_card(alpha: f32) -> Color {
    Color::from_rgba(0.098, 0.098, 0.106, 0.97 * alpha) // #19191b
}
fn surface_raised(alpha: f32) -> Color {
    Color::from_rgba(0.137, 0.137, 0.145, alpha) // #232325
}
fn surface_keycap(alpha: f32) -> Color {
    Color::from_rgba(0.165, 0.165, 0.176, alpha) // #2a2a2d
}
fn text_primary(alpha: f32) -> Color {
    Color::from_rgba(0.929, 0.929, 0.929, alpha) // #ededed
}
fn text_secondary(alpha: f32) -> Color {
    Color::from_rgba(0.631, 0.631, 0.651, alpha) // #a1a1a6
}
fn text_muted(alpha: f32) -> Color {
    Color::from_rgba(0.522, 0.522, 0.545, alpha) // #85858b
}
fn hairline(alpha: f32) -> Color {
    Color::from_rgba(0.929, 0.929, 0.929, 0.08 * alpha)
}
fn hairline_strong(alpha: f32) -> Color {
    Color::from_rgba(0.929, 0.929, 0.929, 0.13 * alpha)
}
fn accent(alpha: f32) -> Color {
    Color::from_rgba(0.298, 0.545, 0.961, alpha) // #4c8bf5
}

fn main() -> iced::Result {
    iced::daemon(SpotThings::title, SpotThings::update, SpotThings::view)
        .subscription(SpotThings::subscription)
        .theme(SpotThings::theme)
        .style(|_state, _theme| iced::daemon::Appearance {
            background_color: Color::TRANSPARENT,
            text_color: text_primary(1.0),
        })
        .run_with(SpotThings::new)
}

fn window_settings(visible: bool) -> window::Settings {
    window::Settings {
        size: Size::new(960.0, 680.0),
        position: window::Position::Centered,
        decorations: false,
        transparent: true,
        resizable: false,
        visible,
        level: window::Level::AlwaysOnTop,
        exit_on_close_request: false,
        ..Default::default()
    }
}

#[derive(Debug, Clone, Copy)]
enum AnimState {
    Opening { started: Instant },
    Open,
    Closing { started: Instant },
}

impl AnimState {
    fn is_animating(&self) -> bool {
        matches!(self, AnimState::Opening { .. } | AnimState::Closing { .. })
    }

    fn ease_out_cubic(t: f32) -> f32 {
        1.0 - (1.0 - t).powi(3)
    }

    fn progress(&self, now: Instant) -> f32 {
        match *self {
            AnimState::Open => 1.0,
            AnimState::Opening { started } => {
                let t = (now.saturating_duration_since(started).as_secs_f32()
                    / OPEN_DURATION.as_secs_f32())
                .clamp(0.0, 1.0);
                Self::ease_out_cubic(t)
            }
            AnimState::Closing { started } => {
                let t = (now.saturating_duration_since(started).as_secs_f32()
                    / CLOSE_DURATION.as_secs_f32())
                .clamp(0.0, 1.0);
                1.0 - Self::ease_out_cubic(t)
            }
        }
    }

    /// Scale factor: `1.15x -> 1.0x` on open, `1.0x -> 0.85x` on close.
    fn scale(&self, now: Instant) -> f32 {
        match *self {
            AnimState::Open => 1.0,
            AnimState::Opening { started } => {
                let t = (now.saturating_duration_since(started).as_secs_f32()
                    / OPEN_DURATION.as_secs_f32())
                .clamp(0.0, 1.0);
                1.15 - 0.15 * Self::ease_out_cubic(t)
            }
            AnimState::Closing { started } => {
                let t = (now.saturating_duration_since(started).as_secs_f32()
                    / CLOSE_DURATION.as_secs_f32())
                .clamp(0.0, 1.0);
                1.0 - 0.15 * Self::ease_out_cubic(t)
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct HeightTween {
    from: f32,
    to: f32,
    started: Instant,
}

impl HeightTween {
    fn static_at(value: f32, now: Instant) -> Self {
        Self {
            from: value,
            to: value,
            started: now,
        }
    }

    fn value(&self, now: Instant) -> f32 {
        if (self.to - self.from).abs() <= 0.5 {
            return self.to;
        }
        let t = (now.saturating_duration_since(self.started).as_secs_f32()
            / EXPAND_DURATION.as_secs_f32())
        .clamp(0.0, 1.0);
        self.from + (self.to - self.from) * AnimState::ease_out_cubic(t)
    }

    fn is_active(&self, now: Instant) -> bool {
        (self.to - self.from).abs() > 0.5
            && now.saturating_duration_since(self.started) < EXPAND_DURATION
    }

    fn set_target(&mut self, target: f32, now: Instant) {
        if (target - self.to).abs() > 0.5 {
            let current = self.value(now);
            self.from = current;
            self.to = target;
            self.started = now;
        }
    }
}

#[derive(Debug, Clone)]
enum Message {
    QueryChanged(String),
    IndexReady(PathArena),
    Reindex,
    Toggle,
    WindowOpened(window::Id),
    WindowClosed(window::Id),
    Tick(Instant),
    SelectNext,
    SelectPrev,
    ActivateSelected,
    ActivateIndex(usize),
    CopyCalc,
    Hide,
    Unfocused,
    Quit,
    Noop,
}

struct SpotThings {
    window_id: Option<window::Id>,
    visible: bool,
    once_mode: bool,
    anim: AnimState,
    drawer_height: HeightTween,
    now: Instant,
    query: String,
    calc: Option<CalcResult>,
    calc_focused: bool,
    apps: Vec<AppEntry>,
    arena: PathArena,
    engine: SearchEngine,
    results: Vec<UnifiedResult>,
    selected: usize,
    indexing: bool,
}

impl SpotThings {
    fn new() -> (Self, Task<Message>) {
        let once_mode = std::env::args().any(|arg| arg == "--once");
        let start_hidden = !once_mode && std::env::args().any(|arg| arg == "--hidden");
        let force_reindex = std::env::args().any(|arg| arg == "--reindex");
        let now = Instant::now();
        let apps = discover_apps();

        let cached_arena = if force_reindex {
            None
        } else {
            default_cache_path()
                .and_then(|path| load_arena(&path).ok())
                .filter(|arena| !arena.is_empty())
        };

        let (arena, indexing, index_task) = match cached_arena {
            Some(arena) => (arena, false, Task::none()),
            None => (PathArena::new(), true, spawn_reindex_task()),
        };

        let visible = !start_hidden;
        let state = Self {
            window_id: None,
            visible,
            once_mode,
            anim: if visible {
                AnimState::Opening { started: now }
            } else {
                AnimState::Open
            },
            drawer_height: HeightTween::static_at(0.0, now),
            now,
            query: String::new(),
            calc: None,
            calc_focused: false,
            apps,
            arena,
            engine: SearchEngine::new(),
            results: Vec::new(),
            selected: 0,
            indexing,
        };

        let (_id, open_task) = window::open(window_settings(visible));
        let initial_window_task = open_task.map(Message::WindowOpened);

        (state, Task::batch([index_task, initial_window_task]))
    }

    fn title(&self, _window_id: window::Id) -> String {
        "SpotThings".to_owned()
    }

    fn theme(&self, _window_id: window::Id) -> Theme {
        Theme::Dark
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::QueryChanged(query) => {
                self.query = query;
                self.run_search();
                Task::none()
            }
            Message::IndexReady(arena) => {
                self.arena = arena;
                self.indexing = false;
                self.run_search();
                Task::none()
            }
            Message::Reindex => {
                if !self.indexing {
                    self.indexing = true;
                    self.apps = discover_apps();
                    return spawn_reindex_task();
                }
                Task::none()
            }
            Message::Toggle => {
                if !self.visible {
                    let now = Instant::now();
                    self.visible = true;
                    self.now = now;
                    self.anim = AnimState::Opening { started: now };
                    self.drawer_height = HeightTween::static_at(0.0, now);
                    if let Some(id) = self.window_id {
                        return Task::batch([
                            window::change_mode(id, window::Mode::Windowed),
                            window::gain_focus(id),
                            text_input::focus(text_input::Id::new(SEARCH_INPUT_ID)),
                        ]);
                    }
                    let (id, open_task) = window::open(window_settings(true));
                    self.window_id = Some(id);
                    open_task.map(Message::WindowOpened)
                } else {
                    self.begin_close();
                    Task::none()
                }
            }
            Message::WindowOpened(id) => {
                self.window_id = Some(id);
                if self.visible {
                    let now = Instant::now();
                    self.now = now;
                    self.anim = AnimState::Opening { started: now };
                    Task::batch([
                        window::gain_focus(id),
                        text_input::focus(text_input::Id::new(SEARCH_INPUT_ID)),
                    ])
                } else {
                    window::change_mode(id, window::Mode::Hidden)
                }
            }
            Message::WindowClosed(id) => {
                if self.window_id == Some(id) {
                    let now = Instant::now();
                    self.window_id = None;
                    self.visible = false;
                    self.query.clear();
                    self.calc = None;
                    self.calc_focused = false;
                    self.results.clear();
                    self.selected = 0;
                    self.anim = AnimState::Open;
                    self.drawer_height = HeightTween::static_at(0.0, now);
                    self.now = now;
                    if self.once_mode {
                        return iced::exit();
                    }
                }
                Task::none()
            }
            Message::Tick(now) => {
                self.now = now;
                match self.anim {
                    AnimState::Opening { started } => {
                        if now.saturating_duration_since(started) >= OPEN_DURATION {
                            self.anim = AnimState::Open;
                        }
                        Task::none()
                    }
                    AnimState::Closing { started } => {
                        if now.saturating_duration_since(started) >= CLOSE_DURATION {
                            self.visible = false;
                            self.query.clear();
                            self.calc = None;
                            self.calc_focused = false;
                            self.results.clear();
                            self.selected = 0;
                            self.anim = AnimState::Open;
                            self.drawer_height = HeightTween::static_at(0.0, now);
                            if self.once_mode {
                                return iced::exit();
                            }
                            if let Some(id) = self.window_id {
                                return window::change_mode(id, window::Mode::Hidden);
                            }
                        }
                        Task::none()
                    }
                    AnimState::Open => Task::none(),
                }
            }
            Message::SelectNext => {
                if self.calc_focused {
                    if !self.results.is_empty() {
                        self.calc_focused = false;
                        self.selected = 0;
                    }
                } else if !self.results.is_empty() {
                    self.selected = (self.selected + 1).min(self.results.len() - 1);
                }
                Task::none()
            }
            Message::SelectPrev => {
                if self.calc_focused {
                    return Task::none();
                }
                if self.selected > 0 {
                    self.selected -= 1;
                } else if self.calc.is_some() {
                    self.calc_focused = true;
                }
                Task::none()
            }
            Message::CopyCalc => {
                if !matches!(self.anim, AnimState::Closing { .. })
                    && let Some(calc) = &self.calc
                {
                    let raw = calc.raw.clone();
                    let clip_task = copy_to_clipboard(&raw);
                    self.begin_close();
                    return clip_task;
                }
                Task::none()
            }
            Message::ActivateSelected => {
                if matches!(self.anim, AnimState::Closing { .. }) {
                    return Task::none();
                }
                if self.calc_focused
                    && let Some(calc) = &self.calc
                {
                    let raw = calc.raw.clone();
                    let clip_task = copy_to_clipboard(&raw);
                    self.begin_close();
                    return clip_task;
                }
                if let Some(item) = self.results.get(self.selected) {
                    activate_item(&item.kind);
                    self.begin_close();
                }
                Task::none()
            }
            Message::ActivateIndex(idx) => {
                if !matches!(self.anim, AnimState::Closing { .. })
                    && let Some(item) = self.results.get(idx)
                {
                    self.selected = idx;
                    activate_item(&item.kind);
                    self.begin_close();
                }
                Task::none()
            }
            Message::Hide => {
                self.begin_close();
                Task::none()
            }
            Message::Unfocused => {
                if self.visible && matches!(self.anim, AnimState::Open) {
                    self.begin_close();
                }
                Task::none()
            }
            Message::Quit => iced::exit(),
            Message::Noop => Task::none(),
        }
    }

    fn begin_close(&mut self) {
        if self.visible && !matches!(self.anim, AnimState::Closing { .. }) {
            let now = Instant::now();
            self.now = now;
            self.anim = AnimState::Closing { started: now };
        }
    }

    fn run_search(&mut self) {
        self.calc = evaluate_calc(&self.query);
        self.calc_focused = self.calc.is_some();
        self.results = self
            .engine
            .search_all(&self.apps, &self.arena, &self.query, MAX_RESULTS);
        self.selected = 0;

        let now = Instant::now();
        self.now = now;
        let target_height = if self.query.trim().is_empty() {
            0.0
        } else if self.calc.is_some() && self.results.is_empty() {
            CALC_CARD_HEIGHT + FOOTER_HEIGHT
        } else if self.calc.is_some() {
            let list_height =
                ((self.results.len() as f32) * ROW_ESTIMATED_HEIGHT + 16.0).min(MAX_LIST_HEIGHT);
            (CALC_CARD_HEIGHT + list_height + FOOTER_HEIGHT).min(MAX_DRAWER_HEIGHT)
        } else if self.results.is_empty() {
            EMPTY_DRAWER_HEIGHT
        } else {
            let list_height =
                ((self.results.len() as f32) * ROW_ESTIMATED_HEIGHT + 16.0).min(MAX_LIST_HEIGHT);
            list_height + FOOTER_HEIGHT
        };
        self.drawer_height.set_target(target_height, now);
    }

    fn subscription(&self) -> Subscription<Message> {
        let hotkey_sub = if self.once_mode {
            Subscription::none()
        } else {
            hotkey::subscription().map(|()| Message::Toggle)
        };

        let events_sub = if self.visible {
            event::listen_with(|event, _status, _id| match event {
                Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                    if modifiers.contains(Modifiers::CTRL) {
                        match key.as_ref() {
                            Key::Character("q") | Key::Character("Q") => {
                                return Some(Message::Quit);
                            }
                            Key::Character("r") | Key::Character("R") => {
                                return Some(Message::Reindex);
                            }
                            _ => {}
                        }
                    }

                    match key.as_ref() {
                        Key::Named(Named::Escape) => Some(Message::Hide),
                        Key::Named(Named::ArrowDown) => Some(Message::SelectNext),
                        Key::Named(Named::ArrowUp) => Some(Message::SelectPrev),
                        Key::Named(Named::Enter) => Some(Message::ActivateSelected),
                        _ => None,
                    }
                }
                Event::Window(window::Event::Unfocused) => Some(Message::Unfocused),
                _ => None,
            })
        } else {
            Subscription::none()
        };

        let close_sub = window::close_events().map(Message::WindowClosed);

        let anim_sub =
            if self.visible && (self.anim.is_animating() || self.drawer_height.is_active(self.now))
            {
                window::frames().map(Message::Tick)
            } else {
                Subscription::none()
            };

        Subscription::batch([hotkey_sub, events_sub, close_sub, anim_sub])
    }

    fn view(&self, _window_id: window::Id) -> Element<'_, Message> {
        if !self.visible {
            return container(text(""))
                .width(Length::Fill)
                .height(Length::Fill)
                .into();
        }

        let alpha = self.anim.progress(self.now).clamp(0.0, 1.0);
        let scale = self.anim.scale(self.now);
        let card_width = (BASE_CARD_WIDTH * scale).round();
        let bar_v_pad = (16.0 * scale).round().max(8.0) as u16;
        let bar_h_pad = (20.0 * scale).round().max(12.0) as u16;
        let current_drawer = self.drawer_height.value(self.now);
        let has_query = !self.query.trim().is_empty();

        let input = text_input("Search", &self.query)
            .id(text_input::Id::new(SEARCH_INPUT_ID))
            .on_input(Message::QueryChanged)
            .size(20)
            .padding([4, 0])
            .style(move |_theme, _status| text_input::Style {
                background: Background::Color(Color::TRANSPARENT),
                border: Border {
                    width: 0.0,
                    color: Color::TRANSPARENT,
                    radius: Radius::from(0.0),
                },
                icon: text_muted(alpha),
                placeholder: text_muted(alpha),
                value: text_primary(alpha),
                selection: Color::from_rgba(0.298, 0.545, 0.961, 0.35 * alpha),
            });

        let search_trailing: Element<'_, Message> = if let Some(calc) = &self.calc {
            row![
                container(
                    text(format!("= {}", calc.display))
                        .size(16)
                        .color(text_secondary(alpha))
                )
                .padding([4, 10])
                .style(move |_theme| container::Style {
                    background: Some(Background::Color(surface_keycap(alpha))),
                    border: Border {
                        color: hairline_strong(alpha),
                        width: 1.0,
                        radius: Radius::from(8.0),
                    },
                    ..Default::default()
                }),
                icons::calculator_icon(alpha),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .into()
        } else if self.indexing && !has_query {
            text("Indexing...")
                .size(12)
                .color(text_muted(alpha))
                .into()
        } else if !has_query {
            keycap("Esc", alpha)
        } else {
            container(text("")).width(Length::Shrink).into()
        };

        let search_bar = container(
            row![icons::search_icon(alpha), input, search_trailing]
                .spacing(12)
                .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([bar_v_pad, bar_h_pad]);

        let mut card_content = column![search_bar].width(Length::Fill);

        if current_drawer >= 1.0 {
            let divider = container(text(""))
                .width(Length::Fill)
                .height(1)
                .style(move |_theme| container::Style {
                    background: Some(Background::Color(hairline(alpha))),
                    ..Default::default()
                });

            let calc_section: Option<Element<'_, Message>> = self.calc.as_ref().map(|calc| {
                let is_focused = self.calc_focused;
                let copy_badge = container(icons::copy_icon(alpha))
                    .width(Length::Fixed(32.0))
                    .height(Length::Fixed(32.0))
                    .center_x(Length::Fixed(32.0))
                    .center_y(Length::Fixed(32.0))
                    .style(move |_theme| container::Style {
                        background: Some(Background::Color(surface_keycap(alpha))),
                        border: Border {
                            color: hairline_strong(alpha),
                            width: 1.0,
                            radius: Radius::from(16.0),
                        },
                        ..Default::default()
                    });

                let calc_row = row![
                    column![
                        text(format!("{} =", calc.expression))
                            .size(12)
                            .color(text_secondary(alpha)),
                        text(calc.display.clone())
                            .size(24)
                            .color(text_primary(alpha)),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    copy_badge,
                ]
                .spacing(12)
                .align_y(Alignment::Center);

                let calc_btn = button(calc_row)
                    .width(Length::Fill)
                    .padding([12, 16])
                    .on_press(Message::CopyCalc)
                    .style(move |_theme, status| {
                        let bg = if is_focused || matches!(status, button::Status::Hovered) {
                            surface_raised(alpha)
                        } else {
                            Color::from_rgba(0.125, 0.125, 0.133, alpha)
                        };
                        button::Style {
                            background: Some(Background::Color(bg)),
                            text_color: text_primary(alpha),
                            border: Border {
                                radius: Radius::from(10.0),
                                width: 1.0,
                                color: if is_focused {
                                    hairline_strong(alpha)
                                } else {
                                    hairline(alpha)
                                },
                            },
                            ..Default::default()
                        }
                    });

                container(calc_btn)
                    .width(Length::Fill)
                    .padding([10, 12])
                    .into()
            });

            let body: Element<'_, Message> = if self.results.is_empty() {
                if let Some(calc_el) = calc_section {
                    container(calc_el)
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .into()
                } else {
                    container(text("No matches").size(14).color(text_muted(alpha)))
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .padding([16, 20])
                        .into()
                }
            } else {
                let calc_focused = self.calc_focused;
                let rows = self
                    .results
                    .iter()
                    .enumerate()
                    .fold(column![].spacing(4), |col, (idx, item)| {
                        let is_selected = !calc_focused && idx == self.selected;
                        let icon_kind = match &item.kind {
                            SearchItemKind::App {
                                is_terminal_app, ..
                            } => {
                                if *is_terminal_app {
                                    icons::IconKind::TerminalApp
                                } else {
                                    icons::IconKind::App
                                }
                            }
                            SearchItemKind::File { path, is_dir, .. } => {
                                icons::classify_file(path, *is_dir)
                            }
                        };

                        let meta_label = match &item.kind {
                            SearchItemKind::App { .. } => "App".to_owned(),
                            SearchItemKind::File { is_dir: true, .. } => "Folder".to_owned(),
                            SearchItemKind::File { path, .. } => path
                                .extension()
                                .and_then(|e| e.to_str())
                                .map(|ext| format!(".{}", ext.to_ascii_lowercase()))
                                .unwrap_or_else(|| "File".to_owned()),
                        };

                        let accent_bar = container(text(""))
                            .width(Length::Fixed(3.0))
                            .height(Length::Fixed(20.0))
                            .style(move |_theme| container::Style {
                                background: if is_selected {
                                    Some(Background::Color(accent(alpha)))
                                } else {
                                    None
                                },
                                border: Border {
                                    radius: Radius::from(2.0),
                                    ..Default::default()
                                },
                                ..Default::default()
                            });

                        let mut trailing =
                            row![text(meta_label).size(12).color(text_muted(alpha))]
                                .spacing(8)
                                .align_y(Alignment::Center);

                        if is_selected {
                            trailing = trailing.push(keycap("↵", alpha));
                        }

                        let row_content = row![
                            accent_bar,
                            icons::file_icon(icon_kind, alpha),
                            column![
                                text(item.name.clone()).size(14).color(text_primary(alpha)),
                                text(item.subtitle.clone())
                                    .size(12)
                                    .color(text_secondary(alpha)),
                            ]
                            .spacing(2)
                            .width(Length::Fill),
                            trailing,
                        ]
                        .spacing(12)
                        .align_y(Alignment::Center);

                        let row_btn = button(row_content)
                            .width(Length::Fill)
                            .padding([8, 12])
                            .on_press(Message::ActivateIndex(idx))
                            .style(move |_theme, status| {
                                let bg = if is_selected {
                                    Some(Background::Color(surface_raised(alpha)))
                                } else if matches!(status, button::Status::Hovered) {
                                    Some(Background::Color(Color::from_rgba(
                                        0.137,
                                        0.137,
                                        0.145,
                                        0.55 * alpha,
                                    )))
                                } else {
                                    Some(Background::Color(Color::TRANSPARENT))
                                };

                                button::Style {
                                    background: bg,
                                    text_color: text_primary(alpha),
                                    border: Border {
                                        // Nested radius: 16 (card) - 8 (list pad) = 8
                                        radius: Radius::from(8.0),
                                        width: if is_selected { 1.0 } else { 0.0 },
                                        color: if is_selected {
                                            hairline_strong(alpha)
                                        } else {
                                            Color::TRANSPARENT
                                        },
                                    },
                                    ..Default::default()
                                }
                            });

                        col.push(row_btn)
                    });

                let list_el = scrollable(container(rows).padding([8, 8]))
                    .height(Length::Fill)
                    .direction(scrollable::Direction::Vertical(
                        scrollable::Scrollbar::new()
                            .width(6)
                            .margin(2)
                            .scroller_width(4),
                    ))
                    .style(move |_theme, status| {
                        let scroller_color = match status {
                            scrollable::Status::Dragged { .. }
                            | scrollable::Status::Hovered { .. } => {
                                Color::from_rgba(0.29, 0.29, 0.32, 0.9 * alpha)
                            }
                            scrollable::Status::Active => {
                                Color::from_rgba(0.22, 0.22, 0.25, 0.85 * alpha)
                            }
                        };

                        scrollable::Style {
                            container: container::Style::default(),
                            vertical_rail: scrollable::Rail {
                                background: None,
                                border: Border::default(),
                                scroller: scrollable::Scroller {
                                    color: scroller_color,
                                    border: Border {
                                        radius: Radius::from(4.0),
                                        ..Default::default()
                                    },
                                },
                            },
                            horizontal_rail: scrollable::Rail {
                                background: None,
                                border: Border::default(),
                                scroller: scrollable::Scroller {
                                    color: Color::TRANSPARENT,
                                    border: Border::default(),
                                },
                            },
                            gap: None,
                        }
                    });

                if let Some(calc_el) = calc_section {
                    column![calc_el, list_el]
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .into()
                } else {
                    list_el.into()
                }
            };

            let left_status = if self.indexing {
                format!("{} apps · Indexing files", format_count(self.apps.len()))
            } else {
                let mb = self.arena.estimated_bytes() as f64 / (1024.0 * 1024.0);
                format!(
                    "{} apps · {} files · {:.1} MB",
                    format_count(self.apps.len()),
                    format_count(self.arena.len()),
                    mb
                )
            };

            let hints = row![
                row![
                    keycap("↵", alpha),
                    text("Open").size(12).color(text_muted(alpha))
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                row![
                    keycap("Esc", alpha),
                    text("Close").size(12).color(text_muted(alpha))
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                row![
                    keycap("Ctrl", alpha),
                    keycap("R", alpha),
                    text("Reindex").size(12).color(text_muted(alpha))
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            ]
            .spacing(16)
            .align_y(Alignment::Center);

            let footer = container(
                row![
                    text(left_status)
                        .size(12)
                        .color(text_muted(alpha))
                        .width(Length::Fill),
                    hints,
                ]
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .height(Length::Fixed(FOOTER_HEIGHT))
            .padding([0, 20])
            .center_y(Length::Fixed(FOOTER_HEIGHT));

            let footer_divider = container(text(""))
                .width(Length::Fill)
                .height(1)
                .style(move |_theme| container::Style {
                    background: Some(Background::Color(hairline(alpha))),
                    ..Default::default()
                });

            let drawer_inner = column![body, footer_divider, footer]
                .width(Length::Fill)
                .height(Length::Fill);

            let drawer = container(drawer_inner)
                .width(Length::Fill)
                .height(Length::Fixed((current_drawer * scale).max(1.0)))
                .clip(true);

            card_content = card_content.push(divider).push(drawer);
        }

        let card = container(card_content)
            .width(Length::Fixed(card_width))
            .height(Length::Shrink)
            .style(move |_theme| container::Style {
                background: Some(Background::Color(surface_card(alpha))),
                border: Border {
                    color: hairline_strong(alpha),
                    width: 1.0,
                    radius: Radius::from(16.0 * scale),
                },
                shadow: Shadow::default(),
                ..Default::default()
            });

        // Prevent clicks inside the card from dismissing it via the backdrop.
        let card_guard = mouse_area(card).on_press(Message::Noop);

        let dismiss_backdrop =
            mouse_area(container(text("")).width(Length::Fill).height(Length::Fill))
                .on_press(Message::Hide);

        stack![
            dismiss_backdrop,
            container(card_guard)
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }
}

fn spawn_reindex_task() -> Task<Message> {
    Task::perform(
        async {
            let roots = discover_roots();
            let config = IndexConfig::default();
            let arena = build_index(&roots, &config);
            if let Some(path) = default_cache_path()
                && let Err(err) = save_arena(&arena, &path)
            {
                eprintln!("spotthings: failed to save index cache: {err}");
            }
            arena
        },
        Message::IndexReady,
    )
}

fn keycap<'a>(label: &'a str, alpha: f32) -> Element<'a, Message> {
    container(text(label).size(11).color(text_secondary(alpha)))
        .padding([2, 6])
        .style(move |_theme| container::Style {
            background: Some(Background::Color(surface_keycap(alpha))),
            border: Border {
                color: hairline_strong(alpha),
                width: 1.0,
                radius: Radius::from(4.0),
            },
            ..Default::default()
        })
        .into()
}

fn format_count(n: usize) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

fn copy_to_clipboard(text_value: &str) -> Task<Message> {
    #[cfg(target_os = "linux")]
    {
        use std::io::Write;
        use std::process::Stdio;
        let spawned = Command::new("xclip")
            .args(["-selection", "clipboard"])
            .stdin(Stdio::piped())
            .spawn()
            .or_else(|_| {
                Command::new("xsel")
                    .args(["--clipboard", "--input"])
                    .stdin(Stdio::piped())
                    .spawn()
            });
        if let Ok(mut child) = spawned
            && let Some(mut stdin) = child.stdin.take()
        {
            let _ = stdin.write_all(text_value.as_bytes());
        }
    }

    iced::clipboard::write(text_value.to_owned())
}

fn activate_item(kind: &SearchItemKind) {
    match kind {
        SearchItemKind::App { exec, terminal, .. } => {
            let args = clean_exec_args(exec);
            let Some(program) = args.first() else {
                return;
            };
            if *terminal {
                let _ = Command::new("x-terminal-emulator")
                    .arg("-e")
                    .args(&args)
                    .spawn();
            } else {
                let _ = Command::new(program).args(&args[1..]).spawn();
            }
        }
        SearchItemKind::File { path, .. } => {
            open_path(path);
        }
    }
}

fn open_path(path: &Path) {
    #[cfg(target_os = "linux")]
    let cmd = "xdg-open";
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let cmd = "xdg-open";

    let _ = Command::new(cmd).arg(path).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_and_closing_progress_and_scale_curves() {
        let t0 = Instant::now();
        let opening = AnimState::Opening { started: t0 };
        assert!((opening.progress(t0) - 0.0).abs() < 0.001);
        assert!((opening.progress(t0 + OPEN_DURATION) - 1.0).abs() < 0.001);
        assert!((opening.scale(t0) - 1.15).abs() < 0.001);
        assert!((opening.scale(t0 + OPEN_DURATION) - 1.0).abs() < 0.001);

        let closing = AnimState::Closing { started: t0 };
        assert!((closing.progress(t0) - 1.0).abs() < 0.001);
        assert!((closing.progress(t0 + CLOSE_DURATION) - 0.0).abs() < 0.001);
        assert!((closing.scale(t0) - 1.0).abs() < 0.001);
        assert!((closing.scale(t0 + CLOSE_DURATION) - 0.85).abs() < 0.001);

        assert!((AnimState::Open.progress(t0) - 1.0).abs() < 0.001);
        assert!((AnimState::Open.scale(t0) - 1.0).abs() < 0.001);
    }

    #[test]
    fn height_tween_interpolates_over_250ms() {
        let t0 = Instant::now();
        let mut tween = HeightTween::static_at(0.0, t0);
        assert!(!tween.is_active(t0));

        tween.set_target(200.0, t0);
        assert!(tween.is_active(t0));
        assert!((tween.value(t0) - 0.0).abs() < 0.001);
        let mid = tween.value(t0 + Duration::from_millis(125));
        assert!(mid > 100.0 && mid < 200.0);
        assert!((tween.value(t0 + EXPAND_DURATION) - 200.0).abs() < 0.001);
        assert!(!tween.is_active(t0 + EXPAND_DURATION));
    }

    #[test]
    fn formats_counts_with_commas() {
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1234), "1,234");
        assert_eq!(format_count(505638), "505,638");
    }
}
