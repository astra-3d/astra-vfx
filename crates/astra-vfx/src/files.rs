//! Opening and saving, the question before something is lost, and what is kept for the next
//! time.

use crate::document::{Document, read, write};
use crate::look;
use astra::layout::{Align, Extent, SizeHint};
use astra::reactive::untrack;
use astra::render::Border;
use astra::ui::{
    ArrangeCx, Element, Event, EventCx, MeasureCx, PaintCx, Propagation, Role, Widget, WidgetId,
};
use astra::widgets::{Button, Dialog, Flex, TextCache};
use astra::{Color, FileDialogMode, FileDialogRequest, NamedKey, Point, Rect};
use std::cell::RefCell;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;
use vfx_model::Effect;

/// How many files the menu remembers.
const RECENT: usize = 10;
/// A copy is written once nothing has changed for this long.
const QUIET: Duration = Duration::from_millis(700);
/// Windows that can keep a copy at the same time.
const WINDOWS: u8 = 16;

fn request(mode: FileDialogMode, title: &str) -> FileDialogRequest {
    FileDialogRequest {
        title: title.into(),
        mode,
        filters: vec![("Astra VFX".into(), vec!["avfx".into()])],
        ..Default::default()
    }
}

pub fn open(cx: &mut EventCx<'_>, document: Document) {
    before_leaving(cx, document, move |cx| {
        if let Some(path) = cx.pick_path(&request(FileDialogMode::Open, "Open an effect")) {
            load(cx, document, &path);
        }
    });
}
pub fn open_recent(cx: &mut EventCx<'_>, document: Document, path: PathBuf) {
    before_leaving(cx, document, move |cx| load(cx, document, &path));
}
fn load(cx: &mut EventCx<'_>, document: Document, path: &Path) {
    match read(path) {
        Ok(effect) => {
            document.replace(effect, Some(path.into()));
            if let Some(keeper) = document.keeper() {
                keeper.opened(path);
            }
        }
        Err(e) => Dialog::error(cx, &e),
    }
}
/// Puts an effect without a file into the window.
pub fn start(cx: &mut EventCx<'_>, document: Document, effect: fn() -> Effect) {
    before_leaving(cx, document, move |_| document.replace(effect(), None));
}
/// Saves, and says whether it did.
pub fn save(cx: &mut EventCx<'_>, document: Document) -> bool {
    match untrack(|| document.file()) {
        Some(path) => save_to(cx, document, &path),
        None => save_as(cx, document),
    }
}
pub fn save_as(cx: &mut EventCx<'_>, document: Document) -> bool {
    let ask = request(FileDialogMode::Save, "Save the effect");
    match cx.pick_path(&ask) {
        Some(mut path) => {
            // Not every system adds it, and without it the file could not be opened again.
            if path.extension().is_none() {
                path.set_extension("avfx");
            }
            save_to(cx, document, &path)
        }
        None => false,
    }
}
fn save_to(cx: &mut EventCx<'_>, document: Document, path: &Path) -> bool {
    match document.save(path) {
        Ok(()) => {
            if let Some(keeper) = document.keeper() {
                keeper.opened(path);
            }
            true
        }
        Err(e) => {
            Dialog::error(cx, &e);
            false
        }
    }
}

type Act = Rc<RefCell<Option<Box<dyn FnOnce(&mut EventCx<'_>)>>>>;
/// Does something that takes the effect away, after asking if it is not saved.
pub fn before_leaving(
    cx: &mut EventCx<'_>,
    document: Document,
    act: impl FnOnce(&mut EventCx<'_>) + 'static,
) {
    if !untrack(|| document.is_changed()) {
        return act(cx);
    }
    let owner = cx.id();
    let act: Act = Rc::new(RefCell::new(Some(Box::new(act))));
    let go = move |cx: &mut EventCx<'_>, act: &Act| {
        close(cx, owner);
        let act = act.borrow_mut().take();
        if let Some(act) = act {
            act(cx);
        }
    };
    let (first, second) = (Rc::clone(&act), act);
    let buttons = [
        Button::with_context("Don't save", move |cx| go(cx, &first)).into(),
        Button::with_context("Cancel", move |cx| close(cx, owner)).into(),
        Button::with_context("Save", move |cx| {
            if save(cx, document) {
                go(cx, &second);
            }
        })
        .primary()
        .into(),
    ];
    let row = Flex::row()
        .spacing(8.)
        .cross_align(Align::Center)
        .with(buttons);
    let name = untrack(|| document.title());
    let ask = Ask {
        owner,
        title: format!("Save the changes to {name}?"),
        texts: Default::default(),
        area: Rect::ZERO,
    };
    cx.open_layer(Element::new(ask).child(row));
}
fn close(cx: &mut EventCx<'_>, owner: WidgetId) {
    cx.close_own_layer();
    cx.set_focus(Some(owner));
}

/// A question over the whole window.
struct Ask {
    owner: WidgetId,
    title: String,
    texts: [TextCache; 2],
    area: Rect,
}
impl Widget for Ask {
    fn mounted(&mut self, cx: &mut EventCx<'_>) {
        cx.request_focus();
    }
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::expanding(0., 0.))
    }
    fn arrange(&mut self, cx: &mut ArrangeCx<'_>) {
        let r = cx.rect();
        let (wide, high) = (460_f32.min(r.width()), 150.);
        let corner = Point::new(r.center().x - wide / 2., r.center().y - high / 2.);
        self.area = Rect::from_xywh(corner.x.round(), corner.y.round(), wide, high);
        let size = cx.child_hints()[0].preferred();
        let (x, y) = (self.area.max.x - 20., self.area.max.y - 18.);
        cx.place_child(0, Rect::new(x - size.width, y - size.height, x, y));
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let r = cx.rect();
        cx.list().fill_rect(r, Color::BLACK.with_alpha(0.5));
        cx.list().fill_rounded_rect(self.area, 8., look::BAR);
        let edge = Border::new(1., look::WIRE);
        cx.list().stroke_rounded_rect(self.area, 8., edge);
        let about = "What is not saved would be lost.";
        let lines = [
            (self.title.as_str(), look::title(1.), look::TITLE),
            (about, look::text(1.), look::LABEL),
        ];
        let mut y = self.area.y() + 22.;
        for (cache, (text, style, ink)) in self.texts.iter_mut().zip(lines) {
            let wide = self.area.width() - 40.;
            let text = cache.get_elided(cx.fonts(), text, &style, wide);
            cx.list()
                .text(Point::new(self.area.x() + 20., y), &text, ink);
            y += 28.;
        }
    }
    fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) -> Propagation {
        if let Event::Key(k) = event
            && k.pressed
            && k.key.is(NamedKey::Escape)
        {
            close(cx, self.owner);
        }
        // Nothing below hears anything while it is open.
        Propagation::Stop
    }
    fn accepts_focus(&self) -> bool {
        true
    }
    fn role(&self) -> Role {
        Role::Dialog
    }
    fn label(&self) -> Option<String> {
        Some(self.title.clone())
    }
}

/// What a window hands over: the file it came from, and the effect.
type Unsaved = Option<(Option<PathBuf>, Effect)>;
/// Keeps a copy of what is not saved, because a window can be closed at any time, and the
/// list of files that were open.
pub struct Keeper {
    folder: PathBuf,
    send: RefCell<Option<Sender<Unsaved>>>,
    work: RefCell<Option<JoinHandle<()>>>,
    /// Held for as long as the window lives, so that no other one takes the same copy. The
    /// system lets go of it even after a crash.
    _lock: File,
}
impl Keeper {
    /// Finds a free place in a folder, and what was left there the last time.
    pub fn new(folder: PathBuf) -> Option<(Self, Unsaved)> {
        std::fs::create_dir_all(&folder).ok()?;
        let free = (0..WINDOWS).find_map(|i| {
            let lock = File::create(folder.join(format!("window-{i}.lock"))).ok()?;
            lock.try_lock().ok()?;
            Some((lock, folder.join(format!("unsaved-{i}.txt"))))
        });
        let (lock, copy) = free?;
        let left = recovered(&copy);
        let (send, receive) = channel();
        let work = std::thread::Builder::new().name("keeper".into());
        let work = work.spawn(move || keep(&receive, &copy)).ok()?;
        let keeper = Self {
            folder,
            send: RefCell::new(Some(send)),
            work: RefCell::new(Some(work)),
            _lock: lock,
        };
        Some((keeper, left))
    }
    pub fn keep(&self, what: Unsaved) {
        if let Some(send) = &*self.send.borrow() {
            let _ = send.send(what);
        }
    }
    /// Waits until the last copy is written. Nothing is kept afterwards.
    pub fn finish(&self) {
        self.send.borrow_mut().take();
        if let Some(work) = self.work.borrow_mut().take() {
            let _ = work.join();
        }
    }
    /// Puts what was left over into a file of its own, which the list then has.
    pub fn put_aside(&self, effect: &Effect) -> bool {
        let since = std::time::SystemTime::UNIX_EPOCH.elapsed();
        let seconds = since.unwrap_or_default().as_secs();
        let path = self.folder.join(format!("Kept {seconds}.avfx"));
        let written = write(&path, effect.to_json().as_bytes()).is_ok();
        if written {
            self.opened(&path);
        }
        written
    }
    fn list(&self) -> PathBuf {
        self.folder.join("recent.txt")
    }
    /// The files that were open, the last one first.
    pub fn recent(&self) -> Vec<PathBuf> {
        let text = std::fs::read_to_string(self.list()).unwrap_or_default();
        let lines = text.lines().filter(|l| !l.is_empty()).take(RECENT);
        lines.map(PathBuf::from).collect()
    }
    fn opened(&self, path: &Path) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
        let mut all = self.recent();
        all.retain(|p| *p != path);
        all.insert(0, path);
        all.truncate(RECENT);
        let lines = all.iter().filter_map(|p| p.to_str());
        let lines = lines.filter(|l| !l.contains('\n'));
        let text = lines.collect::<Vec<_>>().join("\n");
        // Without the list everything else works, so nobody has to be told.
        let _ = write(&self.list(), text.as_bytes());
    }
}
impl Drop for Keeper {
    fn drop(&mut self) {
        self.finish();
    }
}
/// Writes the newest of what comes once it gets quiet, so that dragging costs nothing.
fn keep(receive: &Receiver<Unsaved>, copy: &Path) {
    while let Ok(mut newest) = receive.recv() {
        let mut goes_on = true;
        while goes_on {
            match receive.recv_timeout(QUIET) {
                Ok(newer) => newest = newer,
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => goes_on = false,
            }
        }
        let _ = match newest {
            None => std::fs::remove_file(copy).map_err(|e| e.to_string()),
            Some((file, effect)) => {
                let file = file.as_ref().and_then(|f| f.to_str());
                let file = file.filter(|f| !f.contains('\n')).unwrap_or_default();
                write(copy, format!("{file}\n{}", effect.to_json()).as_bytes())
            }
        };
    }
}
fn recovered(copy: &Path) -> Unsaved {
    // Our own file, but others can write there too. The model checks everything.
    let small = std::fs::metadata(copy).is_ok_and(|m| m.len() < 17 << 20);
    let text = small
        .then(|| std::fs::read_to_string(copy).ok())
        .flatten()?;
    let (file, effect) = text.split_once('\n')?;
    let file = (!file.is_empty()).then(|| PathBuf::from(file));
    Some((file, Effect::from_json(effect).ok()?))
}
/// The folder for what the program keeps, where each system wants it.
pub fn folder() -> Option<PathBuf> {
    let from = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let folder = if cfg!(target_os = "windows") {
        from("LOCALAPPDATA")?
    } else if cfg!(target_os = "macos") {
        from("HOME")?.join("Library/Application Support")
    } else {
        from("XDG_STATE_HOME").or_else(|| Some(from("HOME")?.join(".local/state")))?
    };
    folder.is_absolute().then(|| folder.join("Astra VFX"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Edit;
    use vfx_model::Kind;

    /// New asks first, and each answer does what it says.
    #[test]
    fn nothing_is_thrown_away_without_asking() {
        use crate::look::{fonts, theme};
        use astra::ui::{InputEvent, Ui};
        use astra::{Key, Modifiers, PointerButton, Size};
        let document = Document::new(Effect::new("Mine"), None);
        let mut ui = Ui::with_theme(fonts(), theme(), crate::window::root(document));
        ui.set_size(Size::new(1200., 800.));
        ui.frame(Duration::ZERO);
        let add = || {
            document.apply(Edit::Add {
                kind: Kind::Gas,
                at: Point::ZERO,
                wire: None,
            });
        };
        let command = Modifiers {
            logo: cfg!(target_os = "macos"),
            ctrl: !cfg!(target_os = "macos"),
            ..Modifiers::default()
        };
        let new = |ui: &mut Ui| {
            ui.handle_input(InputEvent::Modifiers(command));
            ui.handle_input(InputEvent::Key {
                key: Key::Character("n".into()),
                pressed: true,
                repeat: false,
                text: None,
            });
            ui.handle_input(InputEvent::Modifiers(Modifiers::default()));
            ui.frame(Duration::from_millis(16));
        };
        let answer = |ui: &mut Ui, name: &str| {
            let tree = ui.access_tree();
            let mut all = tree.nodes.iter();
            let found = all.find(|n| n.label.as_deref() == Some(name));
            let at = found.map(|n| n.rect.center());
            if let Some(at) = at {
                ui.handle_input(InputEvent::PointerMove(at));
                for pressed in [true, false] {
                    let button = PointerButton::Primary;
                    ui.handle_input(InputEvent::PointerButton { button, pressed });
                }
                ui.frame(Duration::from_millis(32));
            }
            at.is_some()
        };
        add();
        new(&mut ui);
        assert_eq!(document.effect().nodes().len(), 1);
        assert!(answer(&mut ui, "Cancel"));
        assert_eq!(document.effect().nodes().len(), 1);
        assert!(!answer(&mut ui, "Cancel"), "it is closed");
        new(&mut ui);
        assert!(answer(&mut ui, "Don't save"));
        assert!(document.effect().nodes().is_empty() && !document.is_changed());
        // Without changes there is nothing to ask.
        new(&mut ui);
        assert!(!answer(&mut ui, "Cancel"));
    }

    #[test]
    fn what_is_not_saved_is_there_the_next_time() {
        let folder = std::env::temp_dir().join(format!("astra-vfx-keep-{}", std::process::id()));
        let (keeper, left) = Keeper::new(folder.clone()).unwrap();
        assert!(left.is_none());
        // Another window has a place of its own.
        let (other, left) = Keeper::new(folder.clone()).unwrap();
        assert!(left.is_none());
        drop(other);
        let file = PathBuf::from("/some/where.avfx");
        let d = Document::new(Effect::new("Test"), Some(file.clone()));
        d.keep(Rc::new(keeper));
        d.apply(Edit::Add {
            kind: Kind::Gas,
            at: Point::ZERO,
            wire: None,
        });
        // The window closes, whatever closed it.
        d.keeper().unwrap().finish();
        let copy = folder.join("unsaved-0.txt");
        assert_eq!(recovered(&copy), Some((Some(file), (*d.effect()).clone())));

        // After saving there is nothing to keep.
        let d = Document::new(Effect::new("Test"), None);
        // The first window still holds its place.
        let keeper = Keeper::new(folder.clone()).unwrap().0;
        let [a, b] = ["a.avfx", "b.avfx"].map(|n| folder.join(n));
        d.keep(Rc::new(keeper));
        d.unsaved();
        d.save(&a).unwrap();
        let keeper = d.keeper().unwrap();
        for file in [&a, &b, &a] {
            keeper.opened(file);
        }
        assert_eq!(keeper.recent(), [a, b]);
        assert!(keeper.put_aside(&d.effect()));
        assert_eq!(keeper.recent().len(), 3);
        keeper.finish();
        assert!(!folder.join("unsaved-1.txt").exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
