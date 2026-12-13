//! The view owns six retained rows. One worker owns the directory index and
//! reads bounded header prefixes only for visible rows or title searches.
use super::*;
use std::{
    fs,
    io::Read,
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
const ROWS: usize = 6;
const MAX: usize = 32768;
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Command {
    Up,
    Samples,
    Recent,
    Favorites,
    Star,
    Folder,
    Native,
    Search,
    Prev,
    Next,
    Item(usize),
}
use Command::*;

fn samples() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/studio")
}
#[derive(Default)]
struct Places {
    file: PathBuf,
    last: PathBuf,
    recent: Vec<PathBuf>,
    favorites: Vec<PathBuf>,
}
impl Places {
    fn read(file: PathBuf) -> Self {
        let mut p = Self {
            last: samples(),
            file,
            ..Default::default()
        };
        let mut text = String::new();
        if let Ok(f) = fs::File::open(&p.file)
            && f.take(262145).read_to_string(&mut text).is_ok()
            && text.len() <= 262144
        {
            for line in text.lines() {
                let Some((tag, name)) = line.split_once('\t') else {
                    continue;
                };
                if !Path::new(name).is_absolute() || name.chars().any(char::is_control) {
                    continue;
                }
                match tag {
                    "last" => p.last = name.into(),
                    "recent" if p.recent.len() < 16 => p.recent.push(name.into()),
                    "star" if p.favorites.len() < 32 => p.favorites.push(name.into()),
                    _ => {}
                }
            }
        }
        p
    }
    fn store(&self) {
        if self.file.as_os_str().is_empty() {
            return;
        }
        let mut text = String::new();
        for (tag, list) in [
            ("last", std::slice::from_ref(&self.last)),
            ("recent", &self.recent[..]),
            ("star", &self.favorites[..]),
        ] {
            for p in list {
                if let Some(s) = p.to_str()
                    && !s.chars().any(char::is_control)
                {
                    text.push_str(&format!("{tag}\t{s}\n"));
                }
            }
        }
        if let Some(parent) = self.file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Err(e) = fs::write(&self.file, text) {
            eprintln!("Browser preferences unavailable: {e}");
        }
    }
}
#[derive(Clone)]
struct Entry {
    path: PathBuf,
    folder: bool,
    meta: Option<String>,
}
impl Entry {
    fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or(self.path.as_os_str())
            .to_string_lossy()
            .into_owned()
    }
    fn header(&mut self) -> &str {
        if self.folder {
            return "";
        }
        self.meta.get_or_insert_with(|| {
            metadata(&self.path).unwrap_or_else(|| "Unavailable or invalid header".into())
        })
    }
    fn label(&self) -> String {
        if self.folder {
            format!("[DIR]  {}", self.path.display())
        } else {
            format!(
                "{}    /    {}",
                self.name(),
                self.meta.as_deref().unwrap_or("")
            )
        }
    }
}
fn metadata(path: &Path) -> Option<String> {
    let info = path.symlink_metadata().ok()?;
    if !info.is_file() || info.len() > 4 * 1024 * 1024 {
        return None;
    }
    let mut bytes = vec![];
    fs::File::open(path)
        .ok()?
        .take(2048)
        .read_to_end(&mut bytes)
        .ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let mut lines = text.lines();
    let version = lines.next()?.strip_prefix("GamoramaStudio ")?;
    if version != "1" {
        return Some("Unsupported version".into());
    }
    let title = lines.next()?;
    let count = lines
        .next()?
        .strip_prefix("world ")?
        .split_whitespace()
        .nth(14)?
        .parse::<usize>()
        .ok()?;
    let date = info
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs()
        / 86400;
    Some(format!(
        "{:.96}   |   {count} objects   v1   {} B   {}",
        title,
        info.len(),
        utc_day(date)
    ))
}
// Gregorian calendar, reduced to a 400-year era before stepping through years.
fn utc_day(mut days: u64) -> String {
    let mut year = 1970 + days / 146097 * 400;
    days %= 146097;
    loop {
        let leap =
            year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
        let months = [
            31,
            28 + u64::from(leap),
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
            31,
        ];
        for (i, n) in months.into_iter().enumerate() {
            if days < n {
                return format!("{year}-{:02}-{:02}", i + 1, days + 1);
            }
            days -= n;
        }
        year += 1;
    }
}

enum Source {
    Dir(PathBuf),
    Places(Vec<PathBuf>, bool),
}
struct Query {
    id: u64,
    source: Source,
    refresh: bool,
    filter: String,
    page: usize,
}
#[derive(Default)]
struct Page {
    rows: Vec<Entry>,
    count: usize,
    note: String,
    dir: Option<PathBuf>,
}
fn scan(q: &Query, index: &mut Vec<Entry>, generation: &AtomicU64) -> Option<Page> {
    let stale = || generation.load(Ordering::Relaxed) != q.id;
    let mut page = Page::default();
    match &q.source {
        Source::Dir(dir) => {
            if q.refresh {
                index.clear();
                match fs::read_dir(dir) {
                    Ok(files) => {
                        for (n, file) in files.enumerate() {
                            if stale() {
                                return None;
                            }
                            if n >= MAX * 4 || index.len() >= MAX {
                                page.note = "Index limit reached".into();
                                break;
                            }
                            let Ok(file) = file else {
                                page.note = "Some entries unavailable".into();
                                continue;
                            };
                            let Ok(kind) = file.file_type() else { continue };
                            let path = file.path();
                            if kind.is_dir()
                                || (kind.is_file()
                                    && path
                                        .extension()
                                        .is_some_and(|e| e.eq_ignore_ascii_case("scene")))
                            {
                                index.push(Entry {
                                    path,
                                    folder: kind.is_dir(),
                                    meta: None,
                                });
                            }
                        }
                        index.sort_by(|a, b| b.folder.cmp(&a.folder).then(a.path.cmp(&b.path)));
                    }
                    Err(e) => {
                        page.note = format!("Can't read folder: {e}");
                        return Some(page);
                    }
                }
                page.dir = Some(dir.clone());
            }
        }
        Source::Places(paths, folder) => {
            *index = paths
                .iter()
                .map(|p| Entry {
                    path: p.clone(),
                    folder: *folder,
                    meta: None,
                })
                .collect();
        }
    }
    let start = q.page * ROWS;
    for entry in index {
        if stale() {
            return None;
        }
        if !q.filter.is_empty()
            && !entry.name().to_lowercase().contains(&q.filter)
            && !entry.header().to_lowercase().contains(&q.filter)
        {
            continue;
        }
        if (start..start + ROWS).contains(&page.count) {
            entry.header();
            page.rows.push(entry.clone());
        }
        page.count += 1;
    }
    Some(page)
}
struct Worker {
    sender: mpsc::SyncSender<Query>,
    results: mpsc::Receiver<(u64, Page)>,
    generation: Arc<AtomicU64>,
}
impl Worker {
    fn start() -> std::io::Result<Self> {
        let (sender, rx) = mpsc::sync_channel::<Query>(1);
        let (tx, results) = mpsc::sync_channel(1);
        let generation = Arc::new(AtomicU64::new(0));
        let current = generation.clone();
        std::thread::Builder::new()
            .name("scene-browser".into())
            .spawn(move || {
                let mut index = Vec::new();
                while let Ok(q) = rx.recv() {
                    if let Some(page) = scan(&q, &mut index, &current)
                        && tx.send((q.id, page)).is_err()
                    {
                        break;
                    }
                }
            })?;
        Ok(Self {
            sender,
            results,
            generation,
        })
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.generation.store(0, Ordering::Relaxed);
    }
}

pub(super) struct Browser {
    pub panel: WidgetId,
    note: WidgetId,
    pub search: TextBuffer,
    places: Places,
    dir: PathBuf,
    view: Command,
    worker: Option<Worker>,
    pending: Option<Query>,
    serial: u64,
    page: usize,
    result: Page,
    refresh: bool,
    selected: Option<usize>,
    pressed: ui::components::RowSelection<(u64, usize)>,
    last_click: Option<(usize, Instant)>,
    focus_row: Option<usize>,
}
impl Browser {
    pub fn mount(
        ui: &mut WidgetTree,
        parent: WidgetId,
        ids: &mut BTreeMap<Control, WidgetId>,
    ) -> Self {
        let panel = ui
            .add(
                parent,
                Widget::new("panel", "browser")
                    .class("scene-browser")
                    .style("visibility", "hidden"),
            )
            .unwrap();
        let nav = flow_row(ui, panel, "locations", 34.);
        let filter = flow_row(ui, panel, "scene-search", 34.);
        ui.add(
            filter,
            Widget::new("label", "search-label")
                .label("Find")
                .style("width", "40px"),
        )
        .unwrap();
        let note = ui
            .add(
                panel,
                Widget::new("label", "location").class("browser-location"),
            )
            .unwrap();
        let mut add = |cmd: Command, target, kind: &str| {
            let id = ui
                .add(
                    target,
                    Widget::new(kind, &format!("{cmd:?}")).class("browser-control"),
                )
                .unwrap();
            ids.insert(Browse(cmd), id);
        };
        for cmd in [Up, Samples, Recent, Favorites, Star, Folder, Native] {
            add(cmd, nav, "button");
        }
        add(Search, filter, "field");
        add(Prev, filter, "button");
        add(Next, filter, "button");
        for i in 0..ROWS {
            add(Item(i), panel, "button");
        }
        Self {
            panel,
            note,
            search: TextBuffer::new(false, 128),
            places: Default::default(),
            dir: samples(),
            view: Up,
            worker: None,
            pending: None,
            serial: 0,
            page: 0,
            result: Page::default(),
            refresh: true,
            selected: None,
            pressed: Default::default(),
            last_click: None,
            focus_row: None,
        }
    }
    pub fn prefs(&mut self, path: &Path) {
        if let Some(name) = path.file_name() {
            let mut file = name.to_owned();
            file.push(".browser");
            self.places = Places::read(path.with_file_name(file));
            self.dir = self.places.last.clone();
        }
    }
    pub fn remember(&mut self, path: &Path) {
        if let Ok(path) = std::path::absolute(path) {
            if let Some(dir) = path.parent() {
                self.dir = dir.to_owned();
                self.places.last = self.dir.clone();
            }
            self.places.recent.retain(|p| p != &path);
            self.places.recent.insert(0, path);
            self.places.recent.truncate(16);
            self.places.store();
        }
    }
    pub fn start(&mut self) {
        self.view = Up;
        self.search.reset("");
        self.query(0, true);
    }
    pub fn cancel(&mut self) {
        if let Some(w) = &self.worker {
            w.generation.store(0, Ordering::Relaxed);
        }
        self.pending = None;
    }
    fn query(&mut self, page: usize, refresh: bool) {
        self.serial += 1;
        self.selected = None;
        self.last_click = None;
        self.focus_row = None;
        self.page = page;
        self.refresh |= refresh;
        self.result = Page {
            note: "Reading...".into(),
            ..Default::default()
        };
        if self.worker.is_none() {
            self.worker = Worker::start().ok();
        }
        let Some(worker) = &self.worker else {
            self.result.note = "Browser unavailable. Use path entry.".into();
            return;
        };
        worker.generation.store(self.serial, Ordering::Relaxed);
        self.pending = Some(Query {
            id: self.serial,
            page,
            refresh: self.refresh,
            filter: self.search.text().trim().to_lowercase(),
            source: match self.view {
                Recent => Source::Places(self.places.recent.clone(), false),
                Favorites => Source::Places(self.places.favorites.clone(), true),
                _ => Source::Dir(self.dir.clone()),
            },
        });
    }
    pub fn item_press(&mut self, i: usize) {
        self.pressed.press(Some((self.serial, i)));
    }
    pub fn poll(&mut self, ui: &mut WidgetTree, ids: &BTreeMap<Control, WidgetId>) {
        if let Some(w) = &self.worker {
            if let Some(q) = self.pending.take()
                && let Err(e) = w.sender.try_send(q)
            {
                match e {
                    mpsc::TrySendError::Full(q) => self.pending = Some(q),
                    _ => self.result.note = "Browser worker unavailable".into(),
                }
            }
            if let Ok((id, page)) = w.results.try_recv()
                && id == self.serial
            {
                if let Some(path) = &page.dir {
                    self.refresh = false;
                    self.places.last = path.clone();
                    self.places.store();
                }
                self.result = page;
            }
        }
        let location = match self.view {
            Recent => "Recent scenes".into(),
            Favorites => "Favorite folders".into(),
            _ => self.dir.display().to_string(),
        };
        ui.set_label(
            self.note,
            &format!(
                "{}   {}/{}   {} results   {location}",
                self.result.note,
                self.page + 1,
                self.result.count.div_ceil(ROWS).max(1),
                self.result.count
            ),
        );
        for i in 0..ROWS {
            let id = ids[&Browse(Item(i))];
            let selected = self.selected == Some(i);
            if ui.widget(id).unwrap().selected != selected {
                ui.edit(id, |w| w.selected = selected);
            }
        }
    }
    /// New rows become focusable only after their disabled flags have been laid out.
    pub fn restore_focus(&mut self, ui: &mut WidgetTree, ids: &BTreeMap<Control, WidgetId>) {
        if !self.result.rows.is_empty()
            && let Some(i) = self.focus_row.take()
        {
            let id = ids[&Browse(Item(i.min(self.result.rows.len() - 1)))];
            ui.set_focus(Some(id), true);
            ui.scroll_into_view(id);
        }
    }
    pub fn initial_path(&self, current: Option<&Path>) -> PathBuf {
        let name = current
            .and_then(Path::file_name)
            .unwrap_or_else(|| std::ffi::OsStr::new("untitled.scene"));
        self.dir.join(name)
    }
    pub fn disabled(&self, c: Command) -> bool {
        match c {
            Item(i) => i >= self.result.rows.len(),
            Next => (self.page + 1) * ROWS >= self.result.count,
            Prev => self.page == 0,
            Native | Folder => !cfg!(windows),
            _ => false,
        }
    }
    pub fn label(&self, c: Command) -> String {
        match c {
            Item(i) => {
                return self
                    .result
                    .rows
                    .get(i)
                    .map_or_else(String::new, Entry::label);
            }
            Up => "Up",
            Samples => "Samples",
            Recent => "Recent",
            Favorites => "Favorites",
            Star if self.places.favorites.contains(&self.dir) => "- Star",
            Star => "+ Star",
            Folder => "Folder...",
            Native => "System...",
            Prev => "< Prev",
            Next => "Next >",
            Search => self.search.text(),
        }
        .into()
    }
}

impl Studio {
    pub(super) fn browsing(&self) -> bool {
        self.modal()
            && matches!(
                self.files.prompt,
                files::Prompt::OpenPath | files::Prompt::SavePath
            )
    }
    pub(super) fn browse_bounds(&self, small: UiRect) -> UiRect {
        if !self.browsing() {
            return small;
        }
        let [w, h] = self.size;
        let width = (w - 16.).min(850.);
        let height = (h - 16.).min(530.);
        rect((w - width) / 2., (h - height) / 2., width, height)
    }
    fn navigate(&mut self, dir: PathBuf) {
        let name = Path::new(self.path_field.text())
            .file_name()
            .unwrap_or_default();
        let path = dir.join(name);
        if !self.path_field.reset(&path.to_string_lossy()) {
            self.path_field.reset("");
        }
        self.browser.dir = dir;
        self.browser.start();
        self.ui.set_focus(Some(self.ids[&Browse(Search)]), true);
    }
    fn choose_native(&mut self, folder: bool, window: &mut WindowControl<'_>) {
        self.cancel_gesture();
        self.ui.cancel_capture();
        let open = self.files.prompt == files::Prompt::OpenPath;
        let kind = if folder {
            FileDialog::Directory
        } else if open {
            FileDialog::Open("scene")
        } else {
            FileDialog::SaveAs("scene")
        };
        let initial = if folder {
            self.browser.dir.clone()
        } else {
            self.browser.dir.join(
                Path::new(self.path_field.text())
                    .file_name()
                    .unwrap_or_default(),
            )
        };
        let result = window.choose_path(kind, &initial);
        self.ui.set_focus(Some(self.ids[&FilePath]), true);
        match result {
            Ok(None) => {
                self.log("dialog-cancel");
            }
            Ok(Some(path)) if folder => {
                self.navigate(path);
                self.log("dialog-folder");
            }
            Ok(Some(path)) if open => self.request(files::After::Load(path), window),
            Ok(Some(path)) => {
                // The picker confirms existing destinations. Keep create-only
                // publication for new names if another writer races the save.
                let overwrite = path.exists();
                if let Some(text) = path.to_str() {
                    self.path_field.reset(text);
                }
                self.write_scene(path, overwrite, window);
            }
            Err(e) => {
                self.ui
                    .set_label(self.question, &format!("Picker unavailable: {e}"));
                self.log("dialog-error");
            }
        }
    }
    pub(super) fn browse(&mut self, cmd: Command, key: bool, window: &mut WindowControl<'_>) {
        if !self.browsing() {
            return;
        }
        let b = &mut self.browser;
        match cmd {
            Up => {
                if let Some(parent) = b.dir.parent() {
                    let dir = parent.to_owned();
                    self.navigate(dir);
                }
            }
            Samples => self.navigate(samples()),
            Recent | Favorites => {
                b.view = cmd;
                b.search.reset("");
                b.query(0, true);
            }
            Star => {
                if b.places.favorites.contains(&b.dir) {
                    b.places.favorites.retain(|p| p != &b.dir);
                } else {
                    b.places.favorites.insert(0, b.dir.clone());
                    b.places.favorites.truncate(32);
                }
                b.places.store();
                if b.view == Favorites {
                    b.query(0, true);
                }
            }
            Folder | Native => self.choose_native(cmd == Folder, window),
            Search => {}
            Next => b.query(b.page + 1, false),
            Prev => b.query(b.page.saturating_sub(1), false),
            Item(i) => {
                if !b.pressed.activate((b.serial, i), key) {
                    return;
                }
                let Some(entry) = b.result.rows.get(i) else {
                    return;
                };
                let double = key
                    || b.last_click.is_some_and(|(j, time)| {
                        i == j && time.elapsed() < Duration::from_millis(520)
                    });
                b.last_click = Some((i, Instant::now()));
                b.selected = Some(i);
                let path = entry.path.clone();
                if entry.folder {
                    if double {
                        self.navigate(path);
                    }
                } else if let Some(text) = path.to_str()
                    && self.path_field.reset(text)
                {
                    if double {
                        self.file_action(Confirm, window);
                    }
                } else {
                    self.ui
                        .set_label(self.question, "Unsupported or too long path");
                }
            }
        }
    }
    pub(super) fn browser_input(&mut self, e: &InputEvent, window: &mut WindowControl<'_>) -> bool {
        if !self.browsing() {
            return false;
        }
        let focused = self.ui.focus();
        let b = &mut self.browser;
        let current = (0..ROWS).find(|&i| Some(self.ids[&Browse(Item(i))]) == focused);
        let searching = focused == Some(self.ids[&Browse(Search)]);
        if let InputEvent::Wheel(w) = e {
            if self.ui.scroll_limit(b.panel).is_some_and(|v| v[1] > 0.) {
                return false;
            }
            let delta = match w.delta {
                WheelDelta::Lines(v) | WheelDelta::Pixels(v) => v[1],
            };
            if delta < 0. && !b.disabled(Next) {
                b.query(b.page + 1, false);
            }
            if delta > 0. && b.page > 0 {
                b.query(b.page - 1, false);
            }
            return true;
        }
        if let InputEvent::Key {
            key,
            transition: KeyTransition::Pressed,
            ..
        } = e
        {
            if current.is_some() && *key == Key::Backspace {
                self.browse(Up, true, window);
                return true;
            }
            if matches!(key, Key::ArrowUp | Key::ArrowDown) || (*key == Key::Enter && searching) {
                if b.result.rows.is_empty() {
                    return true;
                }
                let next = match current {
                    Some(0) if *key == Key::ArrowUp && b.page > 0 => {
                        b.query(b.page - 1, false);
                        b.focus_row = Some(ROWS - 1);
                        return true;
                    }
                    Some(i) if *key == Key::ArrowUp => i.saturating_sub(1),
                    Some(i) if i + 1 == ROWS && !b.disabled(Next) => {
                        b.query(b.page + 1, false);
                        b.focus_row = Some(0);
                        return true;
                    }
                    Some(i) => (i + 1).min(b.result.rows.len() - 1),
                    None => 0,
                };
                self.ui.set_focus(Some(self.ids[&Browse(Item(next))]), true);
                self.ui.scroll_into_view(self.ids[&Browse(Item(next))]);
                return true;
            }
        }
        if searching {
            let before = b.search.text().to_owned();
            let handled = b.search.handle(e, window).unwrap_or(true);
            if before != b.search.text() {
                b.query(0, false);
            }
            return handled;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn isolated(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../target/studio-004/{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn unicode_browser_and_failed_io_are_transactional() {
        let root = isolated("places");
        let dir = root.join("Br\u{f8}nn");
        fs::create_dir(&dir).unwrap();
        let file = dir.join("Kj\u{f8}r.SCENE");
        let mut s = Scene::new();
        storage::save(&mut s, &file, false).unwrap();
        let original = fs::read(&file).unwrap();
        s.draft.name = "Draft".into();
        let state = s.state(s.selected);
        let selection = s.selection.clone();
        for dest in [
            file.clone(),
            dir.join("missing/no.scene"),
            file.join("inside.scene"),
        ] {
            assert!(storage::save(&mut s, &dest, false).is_err());
            assert_eq!(s.state(s.selected), state);
            assert_eq!(s.selection, selection);
            assert_eq!(s.history(), 0);
            assert!(s.dirty());
            assert_eq!(fs::read(&file).unwrap(), original);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let locked = fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&file)
                .unwrap();
            assert!(storage::save(&mut s, &file, true).is_err());
            assert!(storage::load(&mut s, &file).is_err());
            drop(locked);
            assert_eq!(fs::read(&file).unwrap(), original);
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
            assert!(s.dirty());
            assert_eq!(s.state(s.selected), state);
        }
        let mut places = Places::read(root.join("browser"));
        places.last = dir.clone();
        places.favorites.push(dir.clone());
        places.recent.push(file.clone());
        places.store();
        let restored = Places::read(places.file.clone());
        assert_eq!(restored.last, dir);
        assert_eq!(restored.favorites, std::slice::from_ref(&dir));
        assert_eq!(restored.recent, std::slice::from_ref(&file));
        assert!(metadata(&file).unwrap().contains("8 objects"));
        fs::rename(&dir, root.join("moved")).unwrap();
        let q = Query {
            id: 1,
            source: Source::Dir(dir),
            refresh: true,
            filter: String::new(),
            page: 0,
        };
        assert!(
            scan(&q, &mut vec![], &AtomicU64::new(1))
                .unwrap()
                .note
                .contains("read")
        );
        assert!(metadata(&file).is_none());
        assert!(storage::load(&mut s, &file).is_err());
        assert_eq!(s.state(s.selected), state);
        fs::write(&places.file, [0xff]).unwrap();
        assert!(Places::read(places.file).recent.is_empty());
        assert_eq!(utc_day(0), "1970-01-01");
        assert_eq!(utc_day(11016), "2000-02-29");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "real filesystem and asynchronous browser evidence"]
    fn large_directory_004() {
        let root = isolated("navigation");
        let seed = root.join("sample.scene");
        fs::copy(samples().join("rotor.scene"), &seed).unwrap();
        let bytes = fs::read(&seed).unwrap();
        for n in 0..5000 {
            fs::write(root.join(format!("fixture{n:04}.scene")), &bytes).unwrap();
        }
        fs::write(root.join("invalid.scene"), [0xff]).unwrap();
        fs::write(root.join("ignored.txt"), "no").unwrap();
        let mut studio = Studio::new(false, false, 1.);
        studio.size = [800., 600.];
        studio.arrange();
        studio.browser.dir = root.clone();
        studio.prompt(files::Prompt::OpenPath);
        let started = Instant::now();
        let count = studio.ui.order().len();
        for (page, filter, expected) in [
            (0, "", 5002),
            (699, "", 5002),
            (0, "fixture007", 10),
            (0, "rotor and passage", 5001),
            (0, "invalid", 1),
        ] {
            let start = Instant::now();
            studio.browser.search.reset(filter);
            studio.browser.query(page, false);
            let mut cycles = 0;
            let mut worst = 0;
            while studio.browser.result.note == "Reading..." {
                let tick = Instant::now();
                studio.update_labels();
                studio.layout_ui();
                worst = worst.max(tick.elapsed().as_nanos());
                cycles += 1;
                assert!(start.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(studio.browser.result.count, expected);
            assert_eq!(studio.ui.order().len(), count);
            assert!(studio.browser.result.rows.len() <= ROWS);
            println!(
                "directory,{page},{filter},{expected},{cycles},{worst},{count},{}",
                start.elapsed().as_nanos()
            );
        }
        studio.browser.item_press(0);
        studio.browser.query(0, false);
        assert!(
            !studio
                .browser
                .pressed
                .activate((studio.browser.serial, 0), false)
        );
        studio.cancel_file_action();
        assert_eq!(studio.scene.history(), 0);
        assert_eq!(studio.scene.active().world.completed_ticks(), 0);
        drop(studio);
        println!("directory_total_ns,{}", started.elapsed().as_nanos());
        fs::remove_dir_all(root).unwrap();
    }
}
