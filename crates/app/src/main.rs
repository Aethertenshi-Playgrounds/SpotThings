mod hotkey;
mod icons;

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use iced::border::Radius;
use iced::event::{self, Event};
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::widget::{button, column, container, mouse_area, row, scrollable, text, text_input};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Shadow, Size, Subscription, Task, Theme,
    window,
};
use spotthings_core::{
    AppEntry, IndexConfig, PathArena, SearchEngine, SearchItemKind, UnifiedResult, build_index,
    clean_exec_args, default_cache_path, discover_apps, discover_roots, load_arena, save_arena,
};

const SEARCH_INPUT_ID: &str = "spotthings-search-input";
const MAX_RESULTS: usize = 30;
const ROW_ESTIMATED_HEIGHT: f32 = 56.0;
const MAX_LIST_HEIGHT: f32 = 448.0;
const OPEN_DURATION: Duration = Duration::from_millis(160);
const CLOSE_DURATION: Duration = Duration::from_millis(120);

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
        size: Size::new(880.0, 624.0),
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
    Hide,
    Unfocused,
    Quit,
}

struct SpotThings {
    window_id: Option<window::Id>,
    visible: bool,
    once_mode: bool,
    anim: AnimState,
    now: Instant,
    query: String,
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
            now,
            query: String::new(),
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
                    self.window_id = None;
                    self.visible = false;
                    self.query.clear();
                    self.results.clear();
                    self.selected = 0;
                    self.anim = AnimState::Open;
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
                            self.results.clear();
                            self.selected = 0;
                            self.anim = AnimState::Open;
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
                if !self.results.is_empty() {
                    self.selected = (self.selected + 1).min(self.results.len() - 1);
                }
                Task::none()
            }
            Message::SelectPrev => {
                if self.selected > 0 {
                    self.selected -= 1;
                }
                Task::none()
            }
            Message::ActivateSelected => {
                if !matches!(self.anim, AnimState::Closing { .. })
                    && let Some(item) = self.results.get(self.selected)
                {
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
        self.results = self
            .engine
            .search_all(&self.apps, &self.arena, &self.query, MAX_RESULTS);
        self.selected = 0;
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

        let anim_sub = if self.visible && self.anim.is_animating() {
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
        let progress = self.anim.progress(self.now);
        let alpha = progress.clamp(0.0, 1.0);
        // 4px grid: 24px -> 16px during open animation
        let outer_pad = ((1.0 - progress) * 8.0 + 16.0).round() as u16;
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

        let search_trailing: Element<'_, Message> = if self.indexing && !has_query {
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
        .padding([16, 20]);

        let mut card_content = column![search_bar].width(Length::Fill);

        if has_query {
            let divider = container(text(""))
                .width(Length::Fill)
                .height(1)
                .style(move |_theme| container::Style {
                    background: Some(Background::Color(hairline(alpha))),
                    ..Default::default()
                });
            card_content = card_content.push(divider);

            if self.results.is_empty() {
                let empty = container(text("No matches").size(14).color(text_muted(alpha)))
                    .width(Length::Fill)
                    .padding([16, 20]);
                card_content = card_content.push(empty);
            } else {
                let list_height =
                    ((self.results.len() as f32) * ROW_ESTIMATED_HEIGHT + 16.0).min(MAX_LIST_HEIGHT);

                let rows = self
                    .results
                    .iter()
                    .enumerate()
                    .fold(column![].spacing(4), |col, (idx, item)| {
                        let is_selected = idx == self.selected;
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

                let list = scrollable(container(rows).padding([8, 8]))
                    .height(Length::Fixed(list_height))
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

                card_content = card_content.push(list);
            }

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
            .padding([12, 20]);

            let footer_divider = container(text(""))
                .width(Length::Fill)
                .height(1)
                .style(move |_theme| container::Style {
                    background: Some(Background::Color(hairline(alpha))),
                    ..Default::default()
                });

            card_content = card_content.push(footer_divider).push(footer);
        }

        let card = container(card_content)
            .width(Length::Fill)
            .height(Length::Shrink)
            .style(move |_theme| container::Style {
                background: Some(Background::Color(surface_card(alpha))),
                border: Border {
                    color: hairline_strong(alpha),
                    width: 1.0,
                    radius: Radius::from(16.0),
                },
                shadow: Shadow::default(),
                ..Default::default()
            });

        // Click transparent space below the compact card to dismiss
        let dismiss_area = mouse_area(container(text("")).width(Length::Fill).height(Length::Fill))
            .on_press(Message::Hide);

        container(column![card, dismiss_area].height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(outer_pad)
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
    fn opening_and_closing_progress_curves() {
        let t0 = Instant::now();
        let opening = AnimState::Opening { started: t0 };
        assert!((opening.progress(t0) - 0.0).abs() < 0.001);
        assert!((opening.progress(t0 + OPEN_DURATION) - 1.0).abs() < 0.001);

        let closing = AnimState::Closing { started: t0 };
        assert!((closing.progress(t0) - 1.0).abs() < 0.001);
        assert!((closing.progress(t0 + CLOSE_DURATION) - 0.0).abs() < 0.001);

        assert!((AnimState::Open.progress(t0) - 1.0).abs() < 0.001);
    }

    #[test]
    fn formats_counts_with_commas() {
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1234), "1,234");
        assert_eq!(format_count(505638), "505,638");
    }
}
