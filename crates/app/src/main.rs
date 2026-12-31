use iced::border::Radius;
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{button, column, container, scrollable, text, text_input};
use iced::{Background, Border, Color, Element, Length, Size, Subscription, Task, Theme, window};
use spotthings_core::{IndexConfig, PathArena, SearchEngine, SearchResult, build_index, discover_roots};

const SEARCH_INPUT_ID: &str = "spotthings-search-input";
const MAX_RESULTS: usize = 25;

fn main() -> iced::Result {
    iced::application("SpotThings", SpotThings::update, SpotThings::view)
        .subscription(SpotThings::subscription)
        .theme(SpotThings::theme)
        .style(|_state, _theme| iced::application::Appearance {
            background_color: Color::TRANSPARENT,
            text_color: Color::from_rgb(0.93, 0.94, 0.96),
        })
        .window(window::Settings {
            size: Size::new(680.0, 440.0),
            position: window::Position::Centered,
            decorations: false,
            transparent: true,
            resizable: false,
            level: window::Level::AlwaysOnTop,
            ..Default::default()
        })
        .run_with(SpotThings::new)
}

#[derive(Debug, Clone)]
enum Message {
    QueryChanged(String),
    IndexReady(PathArena),
    SelectNext,
    SelectPrev,
    SelectIndex(usize),
    Close,
}

struct SpotThings {
    query: String,
    arena: PathArena,
    engine: SearchEngine,
    results: Vec<SearchResult>,
    selected: usize,
    indexing: bool,
}

impl SpotThings {
    fn new() -> (Self, Task<Message>) {
        let state = Self {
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

        let focus_task = text_input::focus(text_input::Id::new(SEARCH_INPUT_ID));

        (state, Task::batch([index_task, focus_task]))
    }

    fn theme(&self) -> Theme {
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
            Message::SelectIndex(idx) => {
                if idx < self.results.len() {
                    self.selected = idx;
                }
                Task::none()
            }
            Message::Close => window::get_latest().and_then(window::close),
        }
    }

    fn run_search(&mut self) {
        self.results = self.engine.search(&self.arena, &self.query, MAX_RESULTS);
        self.selected = 0;
    }

    fn subscription(&self) -> Subscription<Message> {
        keyboard::on_key_press(|key, _modifiers| match key.as_ref() {
            Key::Named(Named::ArrowDown) => Some(Message::SelectNext),
            Key::Named(Named::ArrowUp) => Some(Message::SelectPrev),
            Key::Named(Named::Escape) => Some(Message::Close),
            _ => None,
        })
    }

    fn view(&self) -> Element<'_, Message> {
        let input = text_input("Search files...", &self.query)
            .id(text_input::Id::new(SEARCH_INPUT_ID))
            .on_input(Message::QueryChanged)
            .size(22)
            .padding([12, 16])
            .style(|_theme, _status| text_input::Style {
                background: Background::Color(Color::TRANSPARENT),
                border: Border {
                    width: 0.0,
                    color: Color::TRANSPARENT,
                    radius: Radius::from(0.0),
                },
                icon: Color::from_rgb(0.60, 0.63, 0.70),
                placeholder: Color::from_rgba(0.62, 0.66, 0.73, 0.75),
                value: Color::from_rgb(0.95, 0.96, 0.98),
                selection: Color::from_rgba(0.28, 0.52, 0.96, 0.45),
            });

        let status_label = if self.indexing {
            "Indexing $HOME and mounted NTFS drives...".to_owned()
        } else {
            let mb = self.arena.estimated_bytes() as f64 / (1024.0 * 1024.0);
            format!("{} entries  •  {:.1} MB arena", self.arena.len(), mb)
        };

        let status = text(status_label)
            .size(12)
            .color(Color::from_rgba(0.65, 0.69, 0.76, 0.85));

        let divider = container(text(""))
            .width(Length::Fill)
            .height(1)
            .style(|_theme| container::Style {
                background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.08))),
                ..Default::default()
            });

        let results_view: Element<'_, Message> = if self.query.trim().is_empty() {
            container(
                text("Type to search indexed files")
                    .size(14)
                    .color(Color::from_rgba(0.65, 0.69, 0.76, 0.6)),
            )
            .width(Length::Fill)
            .padding([18, 16])
            .into()
        } else if self.results.is_empty() {
            container(
                text("No matches found")
                    .size(14)
                    .color(Color::from_rgba(0.65, 0.69, 0.76, 0.6)),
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
                            .color(Color::from_rgb(0.94, 0.95, 0.98)),
                        text(item.path.to_string_lossy().into_owned())
                            .size(11)
                            .color(Color::from_rgba(0.66, 0.70, 0.78, 0.82)),
                    ]
                    .spacing(2);

                    let row_btn = button(row_content)
                        .width(Length::Fill)
                        .padding([8, 12])
                        .on_press(Message::SelectIndex(idx))
                        .style(move |_theme, _status| button::Style {
                            background: if is_selected {
                                Some(Background::Color(Color::from_rgba(0.24, 0.48, 0.92, 0.35)))
                            } else {
                                Some(Background::Color(Color::TRANSPARENT))
                            },
                            text_color: Color::from_rgb(0.94, 0.95, 0.98),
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
        .style(|_theme| container::Style {
            background: Some(Background::Color(Color::from_rgba(0.11, 0.12, 0.15, 0.94))),
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.12),
                width: 1.0,
                radius: Radius::from(14.0),
            },
            ..Default::default()
        });

        container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(10)
            .into()
    }
}
