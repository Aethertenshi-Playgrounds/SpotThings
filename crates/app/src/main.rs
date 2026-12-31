mod hotkey;
mod icons;

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use iced::border::Radius;
use iced::event::{self, Event};
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::widget::{button, column, container, row, scrollable, text, text_input};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Size, Subscription, Task, Theme, window,
};
use spotthings_core::{
    AppEntry, IndexConfig, PathArena, SearchEngine, SearchItemKind, UnifiedResult, build_index,
    clean_exec_args, discover_apps, discover_roots,
};

const SEARCH_INPUT_ID: &str = "spotthings-search-input";
const MAX_RESULTS: usize = 30;
const OPEN_DURATION: Duration = Duration::from_millis(160);
const CLOSE_DURATION: Duration = Duration::from_millis(110);

fn main() -> iced::Result {
    iced::daemon(SpotThings::title, SpotThings::update, SpotThings::view)
        .subscription(SpotThings::subscription)
        .theme(SpotThings::theme)
        .style(|_state, _theme| iced::daemon::Appearance {
            background_color: Color::TRANSPARENT,
            text_color: Color::from_rgb(0.93, 0.94, 0.96),
        })
        .run_with(SpotThings::new)
}

fn window_settings() -> window::Settings {
    window::Settings {
        size: Size::new(860.0, 620.0),
        position: window::Position::Centered,
        decorations: false,
        transparent: true,
        resizable: false,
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

    fn progress(&self, now: Instant) -> f32 {
        match *self {
            AnimState::Open => 1.0,
            AnimState::Opening { started } => {
                let t = (now.saturating_duration_since(started).as_secs_f32()
                    / OPEN_DURATION.as_secs_f32())
                .clamp(0.0, 1.0);
                // Ease-out cubic
                1.0 - (1.0 - t).powi(3)
            }
            AnimState::Closing { started } => {
                let t = (now.saturating_duration_since(started).as_secs_f32()
                    / CLOSE_DURATION.as_secs_f32())
                .clamp(0.0, 1.0);
                // Ease-in quadratic
                1.0 - t.powi(2)
            }
        }
    }
}

#[derive(Debug, Clone)]
enum Message {
    QueryChanged(String),
    IndexReady(PathArena),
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
        let start_hidden = std::env::args().any(|arg| arg == "--hidden");
        let now = Instant::now();
        // Reading .desktop entries is fast (~5ms), so apps are searchable immediately.
        let apps = discover_apps();

        let state = Self {
            window_id: None,
            anim: if start_hidden {
                AnimState::Open
            } else {
                AnimState::Opening { started: now }
            },
            now,
            query: String::new(),
            apps,
            arena: PathArena::new(),
            engine: SearchEngine::new(),
            results: Vec::new(),
            selected: 0,
            indexing: true,
        };

        let index_task = Task::perform(
            async {
                let roots = discover_roots();
                let config = IndexConfig::default();
                build_index(&roots, &config)
            },
            Message::IndexReady,
        );

        let initial_window_task = if start_hidden {
            Task::none()
        } else {
            let (_id, open_task) = window::open(window_settings());
            open_task.map(Message::WindowOpened)
        };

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
            Message::Toggle => {
                if self.window_id.is_none() {
                    let now = Instant::now();
                    self.now = now;
                    self.anim = AnimState::Opening { started: now };
                    let (id, open_task) = window::open(window_settings());
                    self.window_id = Some(id);
                    open_task.map(Message::WindowOpened)
                } else {
                    self.begin_close();
                    Task::none()
                }
            }
            Message::WindowOpened(id) => {
                let now = Instant::now();
                self.window_id = Some(id);
                self.now = now;
                self.anim = AnimState::Opening { started: now };
                text_input::focus(text_input::Id::new(SEARCH_INPUT_ID))
            }
            Message::WindowClosed(id) => {
                if self.window_id == Some(id) {
                    self.window_id = None;
                    self.query.clear();
                    self.results.clear();
                    self.selected = 0;
                    self.anim = AnimState::Open;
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
                            if let Some(id) = self.window_id.take() {
                                self.query.clear();
                                self.results.clear();
                                self.selected = 0;
                                self.anim = AnimState::Open;
                                return window::close(id);
                            }
                            self.anim = AnimState::Open;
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
                if self.window_id.is_some() && matches!(self.anim, AnimState::Open) {
                    self.begin_close();
                }
                Task::none()
            }
            Message::Quit => iced::exit(),
        }
    }

    fn begin_close(&mut self) {
        if self.window_id.is_some() && !matches!(self.anim, AnimState::Closing { .. }) {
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
        let hotkey_sub = hotkey::subscription().map(|()| Message::Toggle);

        // Listen to all events regardless of `Status` so Escape / Arrows work even
        // when the focused `text_input` captures keyboard events.
        let events_sub = event::listen_with(|event, _status, _id| match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                if modifiers.contains(Modifiers::CTRL)
                    && matches!(key.as_ref(), Key::Character("q") | Key::Character("Q"))
                {
                    return Some(Message::Quit);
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
        });

        let close_sub = window::close_events().map(Message::WindowClosed);

        let anim_sub = if self.window_id.is_some() && self.anim.is_animating() {
            window::frames().map(Message::Tick)
        } else {
            Subscription::none()
        };

        Subscription::batch([hotkey_sub, events_sub, close_sub, anim_sub])
    }

    fn view(&self, _window_id: window::Id) -> Element<'_, Message> {
        let progress = self.anim.progress(self.now);
        let alpha = progress.clamp(0.0, 1.0);
        let outer_pad = ((1.0 - progress) * 14.0 + 14.0).round() as u16;

        let input = text_input("Search apps and files...", &self.query)
            .id(text_input::Id::new(SEARCH_INPUT_ID))
            .on_input(Message::QueryChanged)
            .size(22)
            .padding([6, 0])
            .style(move |_theme, _status| text_input::Style {
                background: Background::Color(Color::TRANSPARENT),
                border: Border {
                    width: 0.0,
                    color: Color::TRANSPARENT,
                    radius: Radius::from(0.0),
                },
                icon: Color::from_rgba(0.62, 0.66, 0.74, alpha),
                placeholder: Color::from_rgba(0.58, 0.62, 0.70, 0.75 * alpha),
                value: Color::from_rgba(0.96, 0.97, 0.99, alpha),
                selection: Color::from_rgba(0.28, 0.52, 0.96, 0.45 * alpha),
            });

        let search_bar = container(
            row![icons::search_icon(alpha), input]
                .spacing(14)
                .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([16, 22]);

        let divider = container(text(""))
            .width(Length::Fill)
            .height(1)
            .style(move |_theme| container::Style {
                background: Some(Background::Color(Color::from_rgba(
                    1.0,
                    1.0,
                    1.0,
                    0.09 * alpha,
                ))),
                ..Default::default()
            });

        let results_view: Element<'_, Message> = if self.query.trim().is_empty() {
            container(
                column![
                    text("Start typing to search apps and files")
                        .size(15)
                        .color(Color::from_rgba(0.72, 0.76, 0.84, 0.75 * alpha)),
                    text(if self.apps.is_empty() {
                        "Index covers $HOME and mounted NTFS drives"
                    } else {
                        "Try \"terminal\", an app name, or any filename"
                    })
                    .size(12.5)
                    .color(Color::from_rgba(0.58, 0.62, 0.70, 0.65 * alpha)),
                ]
                .spacing(6)
                .align_x(Alignment::Center),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
        } else if self.results.is_empty() {
            container(
                text("No matches found")
                    .size(15)
                    .color(Color::from_rgba(0.65, 0.69, 0.76, 0.65 * alpha)),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
        } else {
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

                    let badge_label = match &item.kind {
                        SearchItemKind::App { .. } => "App".to_owned(),
                        SearchItemKind::File { is_dir: true, .. } => "Folder".to_owned(),
                        SearchItemKind::File { path, .. } => path
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|ext| ext.to_ascii_uppercase())
                            .unwrap_or_else(|| "File".to_owned()),
                    };

                    let row_content = row![
                        icons::file_icon(icon_kind, alpha),
                        column![
                            text(item.name.clone())
                                .size(15)
                                .color(Color::from_rgba(0.95, 0.96, 0.99, alpha)),
                            text(item.subtitle.clone())
                                .size(11.5)
                                .color(Color::from_rgba(0.64, 0.68, 0.76, 0.85 * alpha)),
                        ]
                        .spacing(2)
                        .width(Length::Fill),
                        text(badge_label)
                            .size(11)
                            .color(Color::from_rgba(0.60, 0.65, 0.74, 0.75 * alpha)),
                    ]
                    .spacing(14)
                    .align_y(Alignment::Center);

                    let row_btn = button(row_content)
                        .width(Length::Fill)
                        .padding([10, 14])
                        .on_press(Message::ActivateIndex(idx))
                        .style(move |_theme, _status| button::Style {
                            background: if is_selected {
                                Some(Background::Color(Color::from_rgba(
                                    0.27,
                                    0.50,
                                    0.95,
                                    0.26 * alpha,
                                )))
                            } else {
                                Some(Background::Color(Color::TRANSPARENT))
                            },
                            text_color: Color::from_rgba(0.95, 0.96, 0.99, alpha),
                            border: Border {
                                radius: Radius::from(10.0),
                                width: if is_selected { 1.0 } else { 0.0 },
                                color: if is_selected {
                                    Color::from_rgba(0.45, 0.66, 1.0, 0.36 * alpha)
                                } else {
                                    Color::TRANSPARENT
                                },
                            },
                            ..Default::default()
                        });

                    col.push(row_btn)
                });

            scrollable(container(rows).padding([10, 14]))
                .height(Length::Fill)
                .into()
        };

        let left_status = if self.indexing {
            format!("{} apps ready  •  Indexing files...", self.apps.len())
        } else {
            let mb = self.arena.estimated_bytes() as f64 / (1024.0 * 1024.0);
            format!(
                "{} apps  •  {} files  •  {:.1} MB",
                self.apps.len(),
                self.arena.len(),
                mb
            )
        };

        let footer = container(
            row![
                text(left_status)
                    .size(11.5)
                    .color(Color::from_rgba(0.62, 0.66, 0.75, 0.85 * alpha))
                    .width(Length::Fill),
                text("↵ Open  •  Esc Close  •  Ctrl+Space Toggle")
                    .size(11.5)
                    .color(Color::from_rgba(0.56, 0.60, 0.68, 0.75 * alpha)),
            ]
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([10, 22]);

        let footer_divider = container(text(""))
            .width(Length::Fill)
            .height(1)
            .style(move |_theme| container::Style {
                background: Some(Background::Color(Color::from_rgba(
                    1.0,
                    1.0,
                    1.0,
                    0.07 * alpha,
                ))),
                ..Default::default()
            });

        let card = container(
            column![
                search_bar,
                divider,
                results_view,
                footer_divider,
                footer,
            ]
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_theme| container::Style {
            background: Some(Background::Color(Color::from_rgba(
                0.086,
                0.094,
                0.118,
                0.96 * alpha,
            ))),
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.13 * alpha),
                width: 1.0,
                radius: Radius::from(18.0),
            },
            ..Default::default()
        });

        container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(outer_pad)
            .into()
    }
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
}
