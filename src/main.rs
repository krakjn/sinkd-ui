mod browser;
mod config;
mod daemon;
mod highlight;
mod icon;
mod listing;
mod pane;
mod preview;
mod service;
mod settings;
mod style;

use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};

use iced::clipboard;
use iced::keyboard::{self, key::Named, Key, Modifiers};
use iced::widget::{button, column, container, row, rule, text, Space};
use iced::{window, Alignment, Element, Length, Point, Subscription, Task, Theme};

use config::{AnchorDraft, Draft};
use icon::{icon, Icon};
use listing::{
    base_name, child, collapse_trail, crumbs, parent, sort_entries, CrumbTrail, HubAnchor, HubDir,
    HubEntry, SortKey,
};

fn title(app: &App) -> String {
    match (app.page, &app.selected) {
        (Page::Preview, _) => "Preview - sinkd".into(),
        (Page::Settings, _) => "Settings - sinkd".into(),
        (Page::Browse, Some(_)) if app.dir.is_empty() => {
            format!("{} - sinkd", base_name(&app.selected_path))
        }
        (Page::Browse, Some(_)) => format!("{} - sinkd", base_name(&app.dir)),
        (Page::Browse, None) => "sinkd".into(),
    }
}

fn theme(app: &App) -> Theme {
    app.theme.clone()
}

fn subscription(_app: &App) -> Subscription<Message> {
    Subscription::batch([
        iced::time::every(Duration::from_secs(2)).map(|_| Message::Poll),
        keyboard::listen().map(Message::Key),
        iced::event::listen_with(ui_event),
    ])
}

fn ui_event(event: iced::Event, _status: iced::event::Status, _id: window::Id) -> Option<Message> {
    match event {
        iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
            Some(Message::Pointer(position))
        }
        iced::Event::Window(window::Event::Resized(size)) => Some(Message::Resize(size)),
        _ => None,
    }
}

fn main() -> iced::Result {
    iced::application(App::boot, App::update, App::view)
        .title(title)
        .theme(theme)
        .window(window::Settings {
            size: iced::Size::new(1320.0, 760.0),
            min_size: Some(iced::Size::new(760.0, 480.0)),
            ..window::Settings::default()
        })
        .subscription(subscription)
        .run()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Browse,
    Settings,
    Preview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BrowseLevel {
    Hub,
    Anchor,
}

pub(crate) struct ContextMenu {
    pub name: String,
    pub at: Point,
}

struct Notice {
    text: String,
    error: bool,
    at: Instant,
}

struct App {
    theme: Theme,
    page: Page,
    /// Set when the file on disk did not parse. Save stays off so a click cannot wipe it.
    blocked: Option<String>,
    draft: Draft,
    /// What is on disk, to tell whether the form has unsaved edits.
    saved: Draft,
    new_anchor: String,
    new_share: String,
    code: String,
    notice: Option<Notice>,
    running: bool,
    manager: service::Manager,
    /// A daemon action (start, stop, restart, pair) is in flight.
    busy: bool,
    /// A `sinkd ls` is in flight.
    loading: bool,
    list_error: Option<String>,
    hub: Vec<HubAnchor>,
    level: BrowseLevel,
    parent_entries: Option<Vec<HubEntry>>,
    parent_for: Option<String>,
    parent_gen: u64,
    menu: Option<ContextMenu>,
    crumb_menu: Option<Vec<(String, String)>>,
    marks: BTreeSet<(String, String)>,
    vim: bool,
    pending_g: bool,
    cursor: Point,
    window: iced::Size,
    middle_view: (f32, f32),
    parent_view: (f32, f32),
    download_queue: Vec<(String, String, String, bool)>,
    download_dest: Option<std::path::PathBuf>,
    selected: Option<String>,
    selected_path: String,
    dir: String,
    head: Option<u64>,
    entries: Vec<HubEntry>,
    /// Contents of the selected folder, shown in the right pane. `None` while that listing is in flight.
    peek: Option<Vec<HubEntry>>,
    peek_for: Option<String>,
    sort: (SortKey, bool),
    row: Option<String>,
    shown: preview::Shown,
    preview_gen: u64,
    /// Bytes of a download in flight, when reflect has reported a total.
    transfer: Option<(String, u64, u64)>,
    show_in: Option<String>,
}

#[derive(Debug, Clone)]
enum Message {
    Poll,
    Running(bool),
    Key(keyboard::Event),
    Show(Page),
    Server(String),
    Zenoh(String),
    PairPort(String),
    AnchorPath(usize, String),
    AnchorIgnore(usize, String),
    RemoveAnchor(usize),
    OpenAnchor(usize),
    NewAnchor(String),
    AddAnchor,
    Share(usize, String),
    RemoveShare(usize),
    NewShare(String),
    AddShare,
    Code(String),
    Save,
    Revert,
    Pair,
    Toggle(bool),
    Refresh,
    Pick(String, String),
    Up,
    Jump(String),
    Enter(String),
    Select(String),
    Open(String),
    OpenHere,
    Sort(SortKey),
    Vim(bool),
    MarkdownSource(bool),
    Hub,
    Pointer(Point),
    Resize(iced::Size),
    PaneScroll(bool, f32, f32),
    PeekOpen(String),
    ContextMenu(String),
    CloseMenu,
    CopyPath(String),
    Mark,
    ClearMarks,
    PhaseHint,
    ToggleCrumbMenu,
    DownloadNamed(String),
    ParentClick(String),
    ParentListed(u64, Result<Vec<HubEntry>, String>),
    PreviewReady(u64, Result<preview::Loaded, String>),
    PeekListed(u64, Result<Vec<HubEntry>, String>),
    Download,
    DownloadChosen(Option<std::path::PathBuf>),
    Transfer(Result<daemon::GetUpdate, String>),
    ShowIn,
    Dismiss,
    Done(Result<String, String>),
    Listed(Result<Fetched, String>),
}

#[derive(Debug, Clone)]
struct Fetched {
    anchors: Option<Vec<HubAnchor>>,
    dir: Option<HubDir>,
}

impl App {
    fn boot() -> (Self, Task<Message>) {
        let (draft, blocked) = match config::load(&config::path()) {
            Ok(draft) => (draft, None),
            Err(error) => (Draft::default(), Some(error)),
        };
        let app = Self {
            theme: style::theme(),
            page: Page::Browse,
            blocked,
            saved: draft.clone(),
            draft,
            new_anchor: String::new(),
            new_share: String::new(),
            code: String::new(),
            notice: None,
            running: false,
            manager: service::detect(),
            busy: false,
            loading: true,
            list_error: None,
            hub: Vec::new(),
            level: BrowseLevel::Anchor,
            parent_entries: None,
            parent_for: None,
            parent_gen: 0,
            menu: None,
            crumb_menu: None,
            marks: BTreeSet::new(),
            vim: config::load_vim(),
            pending_g: false,
            cursor: Point::new(200.0, 200.0),
            window: iced::Size::new(1320.0, 760.0),
            middle_view: (0.0, 400.0),
            parent_view: (0.0, 400.0),
            download_queue: Vec::new(),
            download_dest: None,
            selected: None,
            selected_path: String::new(),
            dir: String::new(),
            head: None,
            entries: Vec::new(),
            peek: None,
            peek_for: None,
            sort: (SortKey::Name, true),
            row: None,
            shown: preview::Shown::Off,
            preview_gen: 0,
            transfer: None,
            show_in: None,
        };
        (
            app,
            Task::batch([
                Task::perform(
                    async { service::running(service::detect()) },
                    Message::Running,
                ),
                Task::perform(async { fetch(true, None, String::new()) }, Message::Listed),
            ]),
        )
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Poll => {
                self.manager = service::detect();
                self.running = service::running(self.manager);
                let stale = self.notice.as_ref().is_some_and(|notice| {
                    !notice.error && notice.at.elapsed() > Duration::from_secs(4)
                });
                if stale {
                    self.notice = None;
                }
                Task::none()
            }
            Message::Running(running) => {
                self.running = running;
                Task::none()
            }
            Message::Key(event) => self.shortcut(event),
            Message::Show(Page::Preview) => {
                if let Some(name) = self.row.clone() {
                    if self
                        .entries
                        .iter()
                        .any(|entry| entry.name == name && entry.dir)
                    {
                        return self.browse(Message::Enter(name));
                    }
                }
                self.page = Page::Preview;
                Task::none()
            }
            Message::Show(page) => {
                self.page = page;
                Task::none()
            }
            Message::Server(value) => {
                self.draft.server = value;
                Task::none()
            }
            Message::Zenoh(value) => {
                self.draft.zenoh_port = value;
                Task::none()
            }
            Message::PairPort(value) => {
                self.draft.pair_port = value;
                Task::none()
            }
            Message::AnchorPath(index, value) => {
                if let Some(anchor) = self.draft.anchors.get_mut(index) {
                    anchor.path = value;
                }
                Task::none()
            }
            Message::AnchorIgnore(index, value) => {
                if let Some(anchor) = self.draft.anchors.get_mut(index) {
                    anchor.ignore = value;
                }
                Task::none()
            }
            Message::RemoveAnchor(index) => {
                if index < self.draft.anchors.len() {
                    self.draft.anchors.remove(index);
                }
                Task::none()
            }
            Message::OpenAnchor(index) => {
                let Some(path) = self
                    .draft
                    .anchors
                    .get(index)
                    .map(|anchor| anchor.path.clone())
                else {
                    return Task::none();
                };
                open(path)
            }
            Message::NewAnchor(value) => {
                self.new_anchor = value;
                Task::none()
            }
            Message::AddAnchor => {
                let path = self.new_anchor.trim().to_string();
                if !path.is_empty() {
                    self.draft.anchors.push(AnchorDraft {
                        path,
                        ignore: String::new(),
                    });
                    self.new_anchor.clear();
                }
                Task::none()
            }
            Message::Share(index, value) => {
                if let Some(share) = self.draft.shares.get_mut(index) {
                    *share = value;
                }
                Task::none()
            }
            Message::RemoveShare(index) => {
                if index < self.draft.shares.len() {
                    self.draft.shares.remove(index);
                }
                Task::none()
            }
            Message::NewShare(value) => {
                self.new_share = value;
                Task::none()
            }
            Message::AddShare => {
                let path = self.new_share.trim().to_string();
                if !path.is_empty() {
                    self.draft.shares.push(path);
                    self.new_share.clear();
                }
                Task::none()
            }
            Message::Code(value) => {
                self.code = value;
                Task::none()
            }
            Message::Save => self.save(),
            Message::Revert => {
                self.draft = self.saved.clone();
                Task::none()
            }
            Message::Pair => self.pair(),
            Message::Toggle(on) => {
                if self.busy {
                    return Task::none();
                }
                self.busy = true;
                self.running = on;
                let manager = self.manager;
                Task::perform(
                    async move { service::set(manager, on).map(|()| String::new()) },
                    Message::Done,
                )
            }
            Message::Pick(_, _) => {
                self.page = Page::Browse;
                self.browse(message)
            }
            Message::Hub => self.go_hub(),
            Message::Refresh => {
                if self.level == BrowseLevel::Hub {
                    if self.loading {
                        return Task::none();
                    }
                    self.loading = true;
                    return Task::perform(async { fetch(true, None, String::new()) }, Message::Listed);
                }
                self.browse(Message::Refresh)
            }
            Message::Up | Message::Jump(_) | Message::Enter(_) => self.browse(message),
            Message::Select(name) => {
                self.row = Some(name);
                self.menu = None;
                let reveal = self.reveal(false);
                let load = if self.level == BrowseLevel::Hub {
                    self.load_hub_peek()
                } else {
                    self.load_preview()
                };
                Task::batch([load, reveal])
            }
            Message::PeekOpen(name) => self.open_peek(name),
            Message::ParentClick(name) => self.parent_click(name),
            Message::Pointer(point) => {
                self.cursor = point;
                Task::none()
            }
            Message::Resize(size) => {
                self.window = size;
                Task::none()
            }
            Message::PaneScroll(parent, y, height) => {
                if parent {
                    self.parent_view = (y, height);
                } else {
                    self.middle_view = (y, height);
                }
                Task::none()
            }
            Message::ContextMenu(name) => {
                self.crumb_menu = None;
                self.row = Some(name.clone());
                self.menu = Some(ContextMenu {
                    name,
                    at: self.cursor,
                });
                let reveal = self.reveal(false);
                let load = if self.level == BrowseLevel::Hub {
                    self.load_hub_peek()
                } else {
                    self.load_preview()
                };
                Task::batch([load, reveal])
            }
            Message::CloseMenu => {
                self.menu = None;
                self.crumb_menu = None;
                Task::none()
            }
            Message::CopyPath(name) => {
                self.menu = None;
                let path = self.hub_path(&name);
                self.note(format!("Copied {path}"), false);
                clipboard::write(path)
            }
            Message::ToggleCrumbMenu => {
                if self.crumb_menu.is_some() {
                    self.crumb_menu = None;
                } else {
                    self.crumb_menu = Some(self.hidden_crumbs());
                }
                Task::none()
            }
            Message::Mark => self.toggle_mark(),
            Message::ClearMarks => {
                self.marks.clear();
                Task::none()
            }
            Message::PhaseHint => {
                self.note("Coming in the next phase", false);
                Task::none()
            }
            Message::Vim(on) => {
                self.vim = on;
                config::save_vim(on);
                Task::none()
            }
            Message::DownloadNamed(name) => {
                self.menu = None;
                self.row = Some(name);
                self.start_download()
            }
            Message::Open(name) => match self.local(Some(&name)) {
                Some(path) => open(path),
                None => {
                    self.note(format!("{name} is not on this machine"), true);
                    Task::none()
                }
            },
            Message::OpenHere => match self.local(None).or_else(|| {
                Path::new(&self.selected_path)
                    .exists()
                    .then(|| self.selected_path.clone())
            }) {
                Some(path) => open(path),
                None => {
                    self.note(
                        format!("{} is not on this machine", self.selected_path),
                        true,
                    );
                    Task::none()
                }
            },
            Message::MarkdownSource(source) => {
                if let preview::Shown::Markdown { source: shown, .. } = &mut self.shown {
                    *shown = source;
                }
                Task::none()
            }
            Message::ParentListed(gen, result) => {
                if gen != self.parent_gen {
                    return Task::none();
                }
                self.parent_entries = Some(match result {
                    Ok(mut entries) => {
                        sort_entries(&mut entries, self.sort.0, self.sort.1);
                        entries
                    }
                    Err(_) => Vec::new(),
                });
                self.reveal(true)
            }
            Message::PeekListed(gen, result) => {
                if gen != self.preview_gen {
                    return Task::none();
                }
                self.peek = Some(match result {
                    Ok(mut entries) => {
                        sort_entries(&mut entries, self.sort.0, self.sort.1);
                        entries
                    }
                    Err(error) => {
                        self.note(error, true);
                        Vec::new()
                    }
                });
                Task::none()
            }
            Message::PreviewReady(gen, result) => {
                if gen != self.preview_gen {
                    return Task::none();
                }
                self.shown = match result {
                    Ok(loaded) => preview::Shown::from_loaded(loaded),
                    Err(error) => preview::Shown::Note {
                        title: "No preview".into(),
                        detail: error,
                    },
                };
                Task::none()
            }
            Message::Download => self.start_download(),
            Message::DownloadChosen(path) => {
                if path.is_none() {
                    self.download_queue.clear();
                    self.download_dest = None;
                    return Task::none();
                }
                self.download_dest = path;
                self.start_next_download()
            }
            Message::Transfer(update) => {
                match update {
                    Ok(daemon::GetUpdate::Progress { bytes, total }) => {
                        if let Some((_, at, of)) = &mut self.transfer {
                            *at = bytes;
                            *of = total;
                        }
                    }
                    Ok(daemon::GetUpdate::Done { files, bytes }) => {
                        let name = self
                            .transfer
                            .take()
                            .map(|(name, _, _)| name)
                            .unwrap_or_default();
                        if !self.download_queue.is_empty() {
                            self.download_queue.remove(0);
                        }
                        if self.download_queue.is_empty() {
                            self.download_dest = None;
                            self.note(
                                format!(
                                    "Downloaded {name}: {files} files, {}",
                                    listing::size_text(bytes)
                                ),
                                false,
                            );
                        } else {
                            return self.start_next_download();
                        }
                    }
                    Err(error) => {
                        self.transfer = None;
                        self.note(error, true);
                    }
                }
                Task::none()
            }
            Message::ShowIn => {
                let Some(path) = self.show_in.clone() else {
                    return Task::none();
                };
                open(path)
            }
            Message::Sort(key) => {
                self.sort = if self.sort.0 == key {
                    (key, !self.sort.1)
                } else {
                    (key, true)
                };
                sort_entries(&mut self.entries, self.sort.0, self.sort.1);
                Task::none()
            }
            Message::Dismiss => {
                self.notice = None;
                Task::none()
            }
            Message::Done(result) => {
                self.busy = false;
                match result {
                    Ok(note) if note.is_empty() => {}
                    Ok(note) => self.note(note, false),
                    Err(error) => self.note(error, true),
                }
                self.running = service::running(self.manager);
                Task::none()
            }
            Message::Listed(result) => {
                self.loading = false;
                let fetched = match result {
                    Ok(fetched) => fetched,
                    Err(error) => {
                        self.list_error = Some(error);
                        return Task::none();
                    }
                };
                self.list_error = None;
                if let Some(anchors) = fetched.anchors {
                    self.hub = anchors;
                    let gone = self
                        .selected
                        .as_ref()
                        .is_some_and(|key| !self.hub.iter().any(|anchor| &anchor.key == key));
                    if gone {
                        self.selected = None;
                        self.selected_path.clear();
                        self.dir.clear();
                        self.head = None;
                        self.entries.clear();
                    }
                }
                if let Some(dir) = fetched.dir {
                    if self.head != Some(dir.head) {
                        if let Some(key) = &self.selected {
                            preview::drop_old(key, dir.head);
                        }
                    }
                    self.head = Some(dir.head);
                    self.entries = dir.entries;
                    sort_entries(&mut self.entries, self.sort.0, self.sort.1);
                    let kept = self
                        .row
                        .as_ref()
                        .is_some_and(|row| self.entries.iter().any(|entry| &entry.name == row));
                    if !kept {
                        self.row = None;
                    }
                }
                let follow = if self.level == BrowseLevel::Hub {
                    Task::batch([self.load_hub_peek(), self.reveal(false)])
                } else {
                    Task::batch([self.load_preview(), self.load_parent(), self.reveal(false)])
                };
                match (&self.selected, self.hub.first()) {
                    (None, Some(first)) if self.level == BrowseLevel::Anchor => {
                        let pick = Message::Pick(first.key.clone(), first.path.clone());
                        Task::batch([self.browse(pick), follow])
                    }
                    _ => follow,
                }
            }
        }
    }

    pub(crate) fn marked_entry(&self, name: &str) -> bool {
        self.mark_id(name).is_some_and(|id| self.marks.contains(&id))
    }

    pub(crate) fn marked_hub_anchor(&self, key: &str) -> bool {
        self.marks.contains(&(key.to_string(), String::new()))
    }

    fn mark_id(&self, name: &str) -> Option<(String, String)> {
        let key = self.selected.clone()?;
        let rel = child(&self.dir, name);
        Some((key, rel))
    }

    fn hub_path(&self, name: &str) -> String {
        let mut path = self.selected_path.clone();
        if !self.dir.is_empty() {
            path.push('/');
            path.push_str(&self.dir);
        }
        path.push('/');
        path.push_str(name);
        path
    }

    fn hidden_crumbs(&self) -> Vec<(String, String)> {
        let mut trail = vec![("hub".to_string(), String::new())];
        if self.level == BrowseLevel::Anchor {
            if !self.selected_path.is_empty() {
                trail.push((base_name(&self.selected_path).to_string(), String::new()));
            }
            trail.extend(crumbs("", &self.dir).into_iter().skip(1));
        }
        match collapse_trail(trail) {
            CrumbTrail::Collapsed { hidden, .. } => hidden,
            _ => Vec::new(),
        }
    }

    fn toggle_mark(&mut self) -> Task<Message> {
        if self.level == BrowseLevel::Hub {
            let Some(key) = self.row.clone() else {
                return Task::none();
            };
            let id = (key, String::new());
            if self.marks.contains(&id) {
                self.marks.remove(&id);
            } else {
                self.marks.insert(id);
            }
            return Task::none();
        }
        let Some(name) = self.row.clone() else {
            return Task::none();
        };
        let Some(id) = self.mark_id(&name) else {
            return Task::none();
        };
        if self.marks.contains(&id) {
            self.marks.remove(&id);
        } else {
            self.marks.insert(id);
        }
        Task::none()
    }

    fn go_hub(&mut self) -> Task<Message> {
        self.show_hub(self.selected.clone())
    }

    fn show_hub(&mut self, row: Option<String>) -> Task<Message> {
        self.level = BrowseLevel::Hub;
        self.menu = None;
        self.crumb_menu = None;
        self.selected = None;
        self.selected_path.clear();
        self.dir.clear();
        self.head = None;
        self.entries.clear();
        self.parent_entries = None;
        self.parent_for = None;
        self.row = row
            .filter(|key| self.hub.iter().any(|anchor| &anchor.key == key))
            .or_else(|| self.hub.first().map(|anchor| anchor.key.clone()));
        self.load_hub_peek()
    }

    /// A left-pane row that is not the folder currently open. Show the parent in the center with this row selected, and preview it on the right.
    fn parent_click(&mut self, id: String) -> Task<Message> {
        if self.dir.is_empty() {
            return self.show_hub(Some(id));
        }
        if base_name(&self.dir) == id {
            return self.browse(Message::Up);
        }
        if self.loading {
            return Task::none();
        }
        let parent_dir = parent(&self.dir).unwrap_or("").to_string();
        self.peek = None;
        self.peek_for = None;
        self.menu = None;
        self.crumb_menu = None;
        self.dir = parent_dir;
        self.row = Some(id);
        self.loading = true;
        let key = self.selected.clone();
        let dir = self.dir.clone();
        Task::perform(async move { fetch(false, key, dir) }, Message::Listed)
    }

    fn load_hub_peek(&mut self) -> Task<Message> {
        let Some(key) = self.row.clone() else {
            self.peek = None;
            self.peek_for = None;
            self.shown = preview::Shown::Off;
            return Task::none();
        };
        self.preview_gen = self.preview_gen.wrapping_add(1);
        let gen = self.preview_gen;
        self.peek = None;
        self.peek_for = Some(key.clone());
        self.shown = preview::Shown::Off;
        Task::perform(
            async move {
                fetch(false, Some(key), String::new()).and_then(|fetched| {
                    fetched
                        .dir
                        .map(|dir| dir.entries)
                        .ok_or_else(|| "missing listing".to_string())
                })
            },
            move |result| Message::PeekListed(gen, result),
        )
    }

    fn load_parent(&mut self) -> Task<Message> {
        if self.level != BrowseLevel::Anchor || self.selected.is_none() {
            return Task::none();
        }
        if self.dir.is_empty() {
            self.parent_entries = None;
            self.parent_for = None;
            return Task::none();
        }
        let Some(parent_dir) = parent(&self.dir).map(str::to_string) else {
            return Task::none();
        };
        self.parent_gen = self.parent_gen.wrapping_add(1);
        let gen = self.parent_gen;
        self.parent_for = Some(parent_dir.clone());
        let key = self.selected.clone();
        Task::perform(
            async move {
                fetch(false, key, parent_dir).and_then(|fetched| {
                    fetched
                        .dir
                        .map(|dir| dir.entries)
                        .ok_or_else(|| "missing listing".to_string())
                })
            },
            move |result| Message::ParentListed(gen, result),
        )
    }

    fn start_next_download(&mut self) -> Task<Message> {
        let Some(base) = self.download_dest.clone() else {
            return Task::none();
        };
        let Some((key, rel, name, dir)) = self.download_queue.first().cloned() else {
            return Task::none();
        };
        let out = if dir {
            base.join(&name)
        } else {
            base.join(
                rel.rsplit_once('/')
                    .map(|(_, file)| file)
                    .unwrap_or(&name),
            )
        };
        self.show_in = out.parent().map(|path| path.to_string_lossy().into_owned());
        self.transfer = Some((name, 0, 0));
        Task::stream(daemon::get(key, rel, out)).map(Message::Transfer)
    }

    fn open_peek(&mut self, name: String) -> Task<Message> {
        if self.loading {
            return Task::none();
        }
        let is_dir = self
            .peek
            .as_ref()
            .and_then(|entries| entries.iter().find(|entry| entry.name == name))
            .is_some_and(|entry| entry.dir);
        if self.level == BrowseLevel::Hub {
            let Some(anchor) = self
                .hub
                .iter()
                .find(|anchor| Some(&anchor.key) == self.row.as_ref())
                .cloned()
            else {
                return Task::none();
            };
            self.level = BrowseLevel::Anchor;
            self.selected = Some(anchor.key);
            self.selected_path = anchor.path;
            self.dir = if is_dir { name.clone() } else { String::new() };
            self.row = if is_dir { None } else { Some(name) };
        } else {
            let Some(folder) = self.row.clone() else {
                return Task::none();
            };
            let into = child(&self.dir, &folder);
            if is_dir {
                self.dir = child(&into, &name);
                self.row = None;
            } else {
                self.dir = into;
                self.row = Some(name);
            }
        }
        self.browse(Message::Refresh)
    }

    fn reveal(&mut self, parent: bool) -> Task<Message> {
        let index = if parent {
            let name = base_name(&self.dir);
            self.parent_entries
                .as_ref()
                .and_then(|entries| entries.iter().position(|entry| entry.name == name))
        } else if self.level == BrowseLevel::Hub {
            self.hub
                .iter()
                .position(|anchor| Some(&anchor.key) == self.row.as_ref())
        } else {
            self.entries
                .iter()
                .position(|entry| Some(&entry.name) == self.row.as_ref())
        };
        let Some(index) = index else {
            return Task::none();
        };
        let (offset, height) = if parent {
            self.parent_view
        } else {
            self.middle_view
        };
        let top = index as f32 * pane::ROW_H;
        let bottom = top + pane::ROW_H;
        let margin = 4.0;
        let y = if top < offset + margin {
            (top - margin).max(0.0)
        } else if height > 0.0 && bottom > offset + height - margin {
            (bottom - height + margin).max(0.0)
        } else {
            return Task::none();
        };
        if parent {
            self.parent_view.0 = y;
        } else {
            self.middle_view.0 = y;
        }
        let id = if parent {
            pane::id_parent()
        } else {
            pane::id_middle()
        };
        iced::widget::operation::scroll_to(
            id,
            iced::widget::operation::AbsoluteOffset { x: 0.0, y },
        )
    }

    fn note(&mut self, text: impl Into<String>, error: bool) {
        self.notice = Some(Notice {
            text: text.into(),
            error,
            at: Instant::now(),
        });
    }

    /// The local copy of the current folder, or of an entry in it, if this machine has one.
    fn local(&self, name: Option<&str>) -> Option<String> {
        if self.selected_path.is_empty() {
            return None;
        }
        let mut path = Path::new(&self.selected_path).join(&self.dir);
        if let Some(name) = name {
            path.push(name);
        }
        path.exists().then(|| path.to_string_lossy().into_owned())
    }

    fn shortcut(&mut self, event: keyboard::Event) -> Task<Message> {
        let keyboard::Event::KeyPressed { key, modifiers, .. } = event else {
            return Task::none();
        };
        let command = modifiers.command();
        let plain = modifiers == Modifiers::default();
        if self.vim && self.page == Page::Browse && plain {
            if let Key::Character(ch) = key.as_ref() {
                match ch.as_ref() {
                    "j" => return self.vim_step(1),
                    "k" => return self.vim_step(-1),
                    "h" => {
                        if self.level == BrowseLevel::Anchor && self.dir.is_empty() {
                            return self.go_hub();
                        }
                        return self.browse(Message::Up);
                    }
                    "l" => return self.vim_open(),
                    "g" => {
                        if self.pending_g {
                            self.pending_g = false;
                            return self.vim_jump(true);
                        }
                        self.pending_g = true;
                        return Task::none();
                    }
                    "G" => return self.vim_jump(false),
                    "d" | "y" | "x" | "p" => return self.update(Message::PhaseHint),
                    _ => self.pending_g = false,
                }
            }
        } else {
            self.pending_g = false;
        }
        match (key.as_ref(), self.page) {
            (Key::Named(Named::F5), _) => self.update(Message::Refresh),
            (Key::Character("r"), _) if command => self.update(Message::Refresh),
            (Key::Character(","), _) if command => {
                self.page = Page::Settings;
                Task::none()
            }
            (Key::Named(Named::Escape), Page::Browse) => {
                if !self.marks.is_empty() {
                    return self.update(Message::ClearMarks);
                }
                if self.menu.is_some() {
                    return self.update(Message::CloseMenu);
                }
                if self.crumb_menu.is_some() {
                    self.crumb_menu = None;
                    return Task::none();
                }
                Task::none()
            }
            (Key::Named(Named::Escape), Page::Settings | Page::Preview) => {
                self.page = Page::Browse;
                Task::none()
            }
            (Key::Named(Named::Space), Page::Browse) if self.vim => self.update(Message::Mark),
            (Key::Character("d"), _) if command => self.start_download(),
            (Key::Character("s"), Page::Settings) if command => self.save(),
            (Key::Named(Named::Backspace), Page::Browse) => {
                if self.level == BrowseLevel::Anchor && self.dir.is_empty() {
                    self.go_hub()
                } else {
                    self.browse(Message::Up)
                }
            }
            (Key::Named(Named::ArrowUp), Page::Browse) if modifiers == Modifiers::ALT => {
                self.browse(Message::Up)
            }
            (Key::Named(Named::ArrowUp), Page::Browse) => {
                if self.level == BrowseLevel::Hub {
                    self.step_hub(-1);
                    Task::batch([self.load_hub_peek(), self.reveal(false)])
                } else {
                    self.step(-1);
                    Task::batch([self.load_preview(), self.reveal(false)])
                }
            }
            (Key::Named(Named::ArrowDown), Page::Browse) => {
                if self.level == BrowseLevel::Hub {
                    self.step_hub(1);
                    Task::batch([self.load_hub_peek(), self.reveal(false)])
                } else {
                    self.step(1);
                    Task::batch([self.load_preview(), self.reveal(false)])
                }
            }
            (Key::Named(Named::Enter), Page::Browse) => self.vim_open(),
            _ => Task::none(),
        }
    }

    fn vim_step(&mut self, by: isize) -> Task<Message> {
        if self.level == BrowseLevel::Hub {
            self.step_hub(by);
            return Task::batch([self.load_hub_peek(), self.reveal(false)]);
        }
        self.step(by);
        Task::batch([self.load_preview(), self.reveal(false)])
    }

    fn step_hub(&mut self, by: isize) {
        if self.hub.is_empty() {
            return;
        }
        let at = self
            .row
            .as_ref()
            .and_then(|row| self.hub.iter().position(|anchor| &anchor.key == row));
        let next = match at {
            None if by > 0 => 0,
            None => self.hub.len() - 1,
            Some(at) => at.saturating_add_signed(by).min(self.hub.len() - 1),
        };
        self.row = Some(self.hub[next].key.clone());
    }

    fn vim_jump(&mut self, first: bool) -> Task<Message> {
        if self.level == BrowseLevel::Hub {
            self.row = if first {
                self.hub.first().map(|a| a.key.clone())
            } else {
                self.hub.last().map(|a| a.key.clone())
            };
            return Task::batch([self.load_hub_peek(), self.reveal(false)]);
        }
        if self.entries.is_empty() {
            return Task::none();
        }
        self.row = if first {
            Some(self.entries[0].name.clone())
        } else {
            Some(self.entries[self.entries.len() - 1].name.clone())
        };
        Task::batch([self.load_preview(), self.reveal(false)])
    }

    fn vim_open(&mut self) -> Task<Message> {
        if self.level == BrowseLevel::Hub {
            let Some(key) = self.row.clone() else {
                return Task::none();
            };
            let Some(anchor) = self.hub.iter().find(|a| a.key == key) else {
                return Task::none();
            };
            return self.update(Message::Pick(
                anchor.key.clone(),
                anchor.path.clone(),
            ));
        }
        let Some(name) = self.row.clone() else {
            return Task::none();
        };
        let Some(entry) = self.entries.iter().find(|e| e.name == name).cloned() else {
            return Task::none();
        };
        if entry.dir {
            self.browse(Message::Enter(entry.name))
        } else {
            self.update(Message::Open(entry.name))
        }
    }

    /// Move the row selection by one, clamped to the list.
    fn step(&mut self, by: isize) {
        if self.level == BrowseLevel::Hub {
            self.step_hub(by);
            return;
        }
        if self.entries.is_empty() {
            return;
        }
        let at = self
            .row
            .as_ref()
            .and_then(|row| self.entries.iter().position(|entry| &entry.name == row));
        let next = match at {
            None if by > 0 => 0,
            None => self.entries.len() - 1,
            Some(at) => at.saturating_add_signed(by).min(self.entries.len() - 1),
        };
        self.row = Some(self.entries[next].name.clone());
    }

    fn save(&mut self) -> Task<Message> {
        if self.busy {
            return Task::none();
        }
        if let Some(error) = &self.blocked {
            let error = error.clone();
            self.note(error, true);
            return Task::none();
        }
        if let Err(error) = config::save(&config::path(), &self.draft) {
            self.note(error, true);
            return Task::none();
        }
        self.saved = self.draft.clone();
        if !self.running {
            self.note("Settings saved", false);
            return Task::none();
        }
        self.busy = true;
        self.note("Saved, restarting sinkd so the new anchors apply", false);
        let manager = self.manager;
        Task::perform(
            async move { service::restart(manager).map(|()| "Saved and restarted sinkd".into()) },
            Message::Done,
        )
    }

    fn pair(&mut self) -> Task<Message> {
        if self.busy {
            return Task::none();
        }
        let host = self.draft.server.trim().to_string();
        let code = self.code.trim().to_string();
        if host.is_empty() || code.is_empty() {
            self.note("Server and the hub code are required to pair", true);
            return Task::none();
        }
        let port = self.draft.pair_port.trim().to_string();
        self.busy = true;
        Task::perform(
            async move {
                let mut args = vec!["pair".to_string(), host, "--code".into(), code];
                if !port.is_empty() {
                    args.push("--pair-port".into());
                    args.push(port);
                }
                daemon::run(args)
            },
            |result| Message::Done(result.map(|_| "Paired with the hub".into())),
        )
    }

    fn browse(&mut self, message: Message) -> Task<Message> {
        if self.loading {
            return Task::none();
        }
        self.peek = None;
        self.peek_for = None;
        let mut anchors = false;
        match message {
            Message::Pick(key, path) => {
                self.level = BrowseLevel::Anchor;
                self.crumb_menu = None;
                self.selected = Some(key);
                self.selected_path = path;
                self.dir.clear();
                self.head = None;
                self.entries.clear();
                self.row = None;
            }
            Message::Up => {
                let Some(up) = parent(&self.dir) else {
                    return Task::none();
                };
                self.row = Some(base_name(&self.dir).to_string());
                self.dir = up.to_string();
            }
            Message::Jump(dir) => {
                self.dir = dir;
                self.row = None;
            }
            Message::Enter(name) => {
                self.dir = child(&self.dir, &name);
                self.row = None;
            }
            Message::Refresh => anchors = true,
            _ => return Task::none(),
        }
        self.loading = true;
        let key = self.selected.clone();
        let dir = self.dir.clone();
        Task::perform(async move { fetch(anchors, key, dir) }, Message::Listed)
    }

    fn preview_meta(&self) -> String {
        let Some(name) = &self.row else {
            return String::new();
        };
        let Some(entry) = self.entries.iter().find(|entry| &entry.name == name) else {
            return name.clone();
        };
        format!(
            "{}   {}   {}",
            name,
            listing::size_text(entry.size),
            listing::stamp(entry.mtime)
        )
    }

    fn load_preview(&mut self) -> Task<Message> {
        if self.level == BrowseLevel::Hub {
            return Task::none();
        }
        let Some(name) = self.row.clone() else {
            self.shown = preview::Shown::Off;
            return Task::none();
        };
        let Some(entry) = self
            .entries
            .iter()
            .find(|entry| entry.name == name)
            .cloned()
        else {
            return Task::none();
        };
        self.preview_gen = self.preview_gen.wrapping_add(1);
        let gen = self.preview_gen;
        if entry.dir {
            self.shown = preview::Shown::Off;
            self.peek = None;
            self.peek_for = Some(name.clone());
            let key = self.selected.clone();
            let dir = child(&self.dir, &name);
            return Task::perform(
                async move {
                    fetch(false, key, dir).and_then(|fetched| {
                        fetched
                            .dir
                            .map(|dir| dir.entries)
                            .ok_or_else(|| "missing listing".to_string())
                    })
                },
                move |result| Message::PeekListed(gen, result),
            );
        }
        self.peek = None;
        self.peek_for = None;
        let local = self.local(Some(&name)).map(std::path::PathBuf::from);
        if local.as_ref().is_some_and(|path| path.is_file()) {
            self.shown = preview::Shown::Loading;
            return Task::perform(
                async move { preview::load(&name, &entry, local.as_deref()) },
                move |result| Message::PreviewReady(gen, result),
            );
        }
        let Some(key) = self.selected.clone() else {
            return Task::none();
        };
        let rel = preview::rel(&self.dir, &name);
        let dest = preview::cache_file(&key, self.head.unwrap_or(0), &rel);
        if dest.is_file() {
            self.shown = preview::Shown::Loading;
            let path = dest.clone();
            return Task::perform(
                async move { preview::load(&name, &entry, Some(&path)) },
                move |result| Message::PreviewReady(gen, result),
            );
        }
        self.shown = preview::Shown::Loading;
        Task::perform(
            async move {
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                daemon::get_wait(key, rel, dest.clone())?;
                preview::load(&name, &entry, Some(&dest))
            },
            move |result| Message::PreviewReady(gen, result),
        )
    }

    fn start_download(&mut self) -> Task<Message> {
        self.download_queue.clear();
        if !self.marks.is_empty() {
            for (key, rel) in &self.marks {
                let anchor_path = self
                    .hub
                    .iter()
                    .find(|a| a.key == *key)
                    .map(|a| a.path.as_str())
                    .unwrap_or("");
                let name = rel
                    .rsplit_once('/')
                    .map(|(_, file)| file.to_string())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| base_name(anchor_path).to_string());
                if self.local_at(anchor_path, rel).is_some() {
                    continue;
                }
                let is_dir = rel.is_empty()
                    || self
                        .entries
                        .iter()
                        .any(|e| preview::rel(&self.dir, &e.name) == *rel && e.dir);
                self.download_queue
                    .push((key.clone(), rel.clone(), name, is_dir));
            }
        } else {
            let Some(name) = self.row.clone() else {
                return Task::none();
            };
            if self.local(Some(&name)).is_some() {
                return Task::none();
            }
            let Some(key) = self.selected.clone() else {
                return Task::none();
            };
            let rel = preview::rel(&self.dir, &name);
            let dir = self
                .entries
                .iter()
                .find(|entry| entry.name == name)
                .is_some_and(|entry| entry.dir);
            self.download_queue.push((key, rel, name, dir));
        }
        if self.download_queue.is_empty() {
            return Task::none();
        }
        let marked = !self.marks.is_empty();
        let (name, dir) = {
            let (_, _, name, dir) = self.download_queue[0].clone();
            (name, dir)
        };
        Task::perform(
            async move {
                if marked {
                    rfd::AsyncFileDialog::new()
                        .set_title("Save marked items into")
                        .pick_folder()
                        .await
                        .map(|handle| handle.path().to_path_buf())
                } else if dir {
                    rfd::AsyncFileDialog::new()
                        .set_title("Save folder into")
                        .pick_folder()
                        .await
                        .map(|handle| handle.path().join(&name))
                } else {
                    rfd::AsyncFileDialog::new()
                        .set_file_name(&name)
                        .save_file()
                        .await
                        .map(|handle| handle.path().to_path_buf())
                }
            },
            Message::DownloadChosen,
        )
    }

    fn local_at(&self, anchor_path: &str, rel: &str) -> Option<String> {
        if anchor_path.is_empty() {
            return None;
        }
        let mut path = Path::new(anchor_path).to_path_buf();
        if !rel.is_empty() {
            path.push(rel);
        }
        path.exists().then(|| path.to_string_lossy().into_owned())
    }

    fn view(&self) -> Element<'_, Message> {
        let page = match self.page {
            Page::Browse => browser::page(self),
            Page::Settings => settings::page(self),
            Page::Preview => preview::view(&self.shown, self.preview_meta(), true),
        };
        let body = container(page)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(style::main);
        column![
            body,
            rule::horizontal(1).style(style::divider),
            self.status_bar()
        ]
        .into()
    }

    fn status_bar(&self) -> Element<'_, Message> {
        let daemon = browser::daemon_control(self);
        let left: Element<'_, Message> = if let Some((name, bytes, total)) = &self.transfer {
            let label = if *total == 0 {
                format!("Downloading {name}")
            } else {
                format!(
                    "Downloading {name}: {} of {}",
                    listing::size_text(*bytes),
                    listing::size_text(*total)
                )
            };
            let bar = if *total == 0 {
                Element::from(text(label).size(12))
            } else {
                row![
                    text(label).size(12),
                    container(iced::widget::progress_bar(
                        0.0..=*total as f32,
                        *bytes as f32
                    ))
                    .width(160),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into()
            };
            bar
        } else {
            match &self.notice {
                Some(notice) => {
                    let tone = if notice.error {
                        style::DANGER
                    } else {
                        style::SUCCESS
                    };
                    row![
                        dot(tone),
                        text(&notice.text).size(12).color(style::TEXT),
                        button(icon(Icon::Close, 12.0, style::MUTED))
                            .padding(2)
                            .style(style::icon)
                            .on_press(Message::Dismiss),
                        button(text("Show").size(12))
                            .padding([2, 8])
                            .style(style::ghost)
                            .on_press_maybe(self.show_in.as_ref().map(|_| Message::ShowIn)),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .into()
                }
                None => {
                    let mut hint = match self.page {
                        Page::Browse if self.vim => {
                            "h/l parent/open  ·  j/k move  ·  Space marks  ·  Esc clears marks"
                        }
                        Page::Browse => {
                            "Double-click a folder to open it  ·  Backspace goes up  ·  F5 refreshes"
                        }
                        Page::Settings => "Ctrl+S saves  ·  Esc goes back",
                        Page::Preview => "Esc goes back",
                    };
                    if self.page == Page::Browse && !self.marks.is_empty() {
                        hint = "Esc clears marks";
                    }
                    text(hint).size(12).color(style::FAINT).into()
                }
            }
        };
        let marks = if self.page == Page::Browse && !self.marks.is_empty() {
            Some(text(format!("{} marked", self.marks.len())).size(12).color(style::WARNING))
        } else {
            None
        };
        let right = match self.page {
            Page::Browse if self.level == BrowseLevel::Anchor && self.head.is_some() => {
                let dirs = self.entries.iter().filter(|entry| entry.dir).count();
                let files = self.entries.len() - dirs;
                format!(
                    "head {}  ·  {dirs} {}, {files} {}",
                    self.head.unwrap_or(0),
                    plural(dirs, "folder"),
                    plural(files, "file")
                )
            }
            Page::Settings => config::path().display().to_string(),
            _ => String::new(),
        };
        let mut line = row![daemon, left].spacing(12).align_y(Alignment::Center);
        if let Some(marks) = marks {
            line = line.push(marks);
        }
        line = line.push(Space::new().width(Length::Fill));
        if !right.is_empty() {
            line = line.push(text(right).size(12).color(style::FAINT));
        }
        container(line)
            .height(28)
            .padding([0, 12])
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .style(style::bar)
            .into()
    }
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        word.to_string()
    } else {
        format!("{word}s")
    }
}

/// A small colored circle, for status.
fn dot<'a>(tone: iced::Color) -> Element<'a, Message> {
    container(Space::new().width(8).height(8))
        .style(style::dot(tone))
        .into()
}

fn open(path: String) -> Task<Message> {
    Task::perform(
        async move { daemon::open_path(&path).map(|()| String::new()) },
        Message::Done,
    )
}

fn fetch(anchors: bool, key: Option<String>, dir: String) -> Result<Fetched, String> {
    let anchors = if anchors {
        Some(listing::parse_anchors(&daemon::run(["ls"])?)?)
    } else {
        None
    };
    let dir = match key {
        None => None,
        Some(key) => {
            let text = if dir.is_empty() {
                daemon::run(["ls", &key])?
            } else {
                daemon::run(["ls", &key, &dir])?
            };
            Some(listing::parse_dir(&text)?)
        }
    };
    Ok(Fetched { anchors, dir })
}
