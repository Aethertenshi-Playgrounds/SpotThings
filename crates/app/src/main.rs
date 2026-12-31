mod hotkey;

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use iced::border::Radius;
use iced::event::{self, Event};
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::widget::{button, column, container, scrollable, text, text_input};
use iced::{
    Background, Border, Color, Element, Length, Size, Subscription, Task, Theme, window,
};
use spotthings_core::{
    IndexConfig, PathArena, SearchEngine, SearchResult, build_index, discover_roots,
};

const SEARCH_INPUT_ID: &str = "spotthings-search-input";
const MAX_RESULTS: usize = 25;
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
        size: Size::new(700.0, 460.0),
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
    arena: PathArena,
    engine: SearchEngine,
    results: Vec<SearchResult>,
    selected: usize,
    indexing: bool,
}

impl SpotThings {
    fn new() -> (Self, Task<Message>) {
        let start_hidden = std::env::args().any(|arg| arg == "--hidden");
        let now = Instant::now();

        let state = Self {
            window_id: None,
            anim: if start_hidden {
                AnimState::Open
            } else {
                AnimState::Opening { started: now }
            },
            now,
            query: String::new(),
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
                if let Some(item) = self.results.get(self.selected) {
                    open_path(&item.path);
                    self.begin_close();
                }
                Task::none()
            }
            Message::ActivateIndex(idx) => {
                if let Some(item) = self.results.get(idx) {
                    self.selected = idx;
                    open_path(&item.path);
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
        self.results = self.engine.search(&self.arena, &self.query, MAX_RESULTS);
        self.selected = 0;
    }

    fn subscription(&self) -> Subscription<Message> {
        let hotkey_sub = hotkey::subscription().map(|()| Message::Toggle);

        let key_sub = keyboard::on_key_press(|key, modifiers| {
            if modifiers.contains(Modifiers::CTRL)
                && matches!(key.as_ref(), Key::Character("q") | Key::Character("Q"))
            {
                return Some(Message::Quit);
            }

            match key.as_ref() {
                Key::Named(Named::ArrowDown) => Some(Message::SelectNext),
                Key::Named(Named::ArrowUp) => Some(Message::SelectPrev),
                Key::Named(Named::Enter) => Some(Message::ActivateSelected),
                Key::Named(Named::Escape) => Some(Message::Hide),
                _ => None,
            }
        });

        let events_sub = event::listen_with(|event, _status, _id| match event {
            Event::Window(window::Event::Unfocused) => Some(Message::Unfocused),
            Event::Window(window::Event::Closed) => None,
            _ => None,
        });

        let close_sub = window::close_events().map(Message::WindowClosed);

        let anim_sub = if self.window_id.is_some() && self.anim.is_animating() {
            window::frames().map(Message::Tick)
        } else {
            Subscription::none()
        };

        Subscription::batch([hotkey_sub, key_sub, events_sub, close_sub, anim_sub])
    }

    fn view(&self, _window_id: window::Id) -> Element<'_, Message> {
        let progress = self.anim.progress(self.now);
        let alpha = progress.clamp(0.0, 1.0);
        let outer_pad = ((1.0 - progress) * 20.0 + 10.0).round() as u16;

        let input = text_input("Search files...", &self.query)
            .id(text_input::Id::new(SEARCH_INPUT_ID))
            .on_input(Message::QueryChanged)
            .on_submit(Message::ActivateSelected)
            .size(22)
            .padding([12, 16])
            .style(move |_theme, _status| text_input::Style {
                background: Background::Color(Color::TRANSPARENT),
                border: Border {
                    width: 0.0,
                    color: Color::TRANSPARENT,
                    radius: Radius::from(0.0),
                },
                icon: Color::from_rgba(0.60, 0.63, 0.70, alpha),
                placeholder: Color::from_rgba(0.62, 0.66, 0.73, 0.75 * alpha),
                value: Color::from_rgba(0.95, 0.96, 0.98, alpha),
                selection: Color::from_rgba(0.28, 0.52, 0.96, 0.45 * alpha),
            });

        let status_label = if self.indexing {
            "Indexing $HOME and mounted NTFS drives...".to_owned()
        } else {
            let mb = self.arena.estimated_bytes() as f64 / (1024.0 * 1024.0);
            format!(
                "{} entries  •  {:.1} MB arena  •  Ctrl+Space toggle",
                self.arena.len(),
                mb
            )
        };

        let status = text(status_label)
            .size(12)
            .color(Color::from_rgba(0.65, 0.69, 0.76, 0.85 * alpha));

        let divider = container(text(""))
            .width(Length::Fill)
            .height(1)
            .style(move |_theme| container::Style {
                background: Some(Background::Color(Color::from_rgba(
                    1.0,
                    1.0,
                    1.0,
                    0.08 * alpha,
                ))),
                ..Default::default()
            });

        let results_view: Element<'_, Message> = if self.query.trim().is_empty() {
            container(
                text("Type to search indexed files")
                    .size(14)
                    .color(Color::from_rgba(0.65, 0.69, 0.76, 0.6 * alpha)),
            )
            .width(Length::Fill)
            .padding([18, 16])
            .into()
        } else if self.results.is_empty() {
            container(
                text("No matches found")
                    .size(14)
                    .color(Color::from_rgba(0.65, 0.69, 0.76, 0.6 * alpha)),
            )
            .width(Length::Fill)
            .padding([18, 16])
            .into()
        } else {
            let rows = self
                .results
                .iter()
                .enumerate()
                .fold(column![].spacing(4), |col, (idx, item)| {
                    let is_selected = idx == self.selected;
                    let kind = if item.is_dir { "DIR " } else { "FILE" };
                    let row_content = column![
                        text(format!("[{}]  {}", kind, item.name))
                            .size(15)
                            .color(Color::from_rgba(0.94, 0.95, 0.98, alpha)),
                        text(item.path.to_string_lossy().into_owned())
                            .size(11)
                            .color(Color::from_rgba(0.66, 0.70, 0.78, 0.82 * alpha)),
                    ]
                    .spacing(2);

                    let row_btn = button(row_content)
                        .width(Length::Fill)
                        .padding([8, 12])
                        .on_press(Message::ActivateIndex(idx))
                        .style(move |_theme, _status| button::Style {
                            background: if is_selected {
                                Some(Background::Color(Color::from_rgba(
                                    0.24,
                                    0.48,
                                    0.92,
                                    0.35 * alpha,
                                )))
                            } else {
                                Some(Background::Color(Color::TRANSPARENT))
                            },
                            text_color: Color::from_rgba(0.94, 0.95, 0.98, alpha),
                            border: Border {
                                radius: Radius::from(8.0),
                                width: 0.0,
                                color: Color::TRANSPARENT,
                            },
                            ..Default::default()
                        });

                    col.push(row_btn)
                });

            scrollable(container(rows).padding([8, 10]))
                .height(Length::Fill)
                .into()
        };

        let card = container(
            column![
                input,
                divider,
                results_view,
                container(status).padding([8, 16]),
            ]
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_theme| container::Style {
            background: Some(Background::Color(Color::from_rgba(
                0.11,
                0.12,
                0.15,
                0.94 * alpha,
            ))),
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.12 * alpha),
                width: 1.0,
                radius: Radius::from(14.0),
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
