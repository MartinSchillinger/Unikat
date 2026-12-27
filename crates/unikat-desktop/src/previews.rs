//! The pictures of the files a search found.
//!
//! They are loaded when a page shows them, a few at a time, and forgotten
//! again when others were shown since. What cannot be shown is said in place
//! of the picture: it does not affect the file.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme, Icon, Sizable};
use gpui_kit::{
    AnyElement, App, Context, Entity, IntoElement, ObjectFit, ParentElement, Pixels, RenderImage, SharedString, Size,
    Styled, StyledImage, Task, div, img,
};
use image::{Frame, RgbaImage};
use unikat_core::Error;
use unikat_core::compare::FileId;
use unikat_core::picture::{Picture, PictureSize};
use unikat_core::rules::FileKinds;

use crate::i18n::{t, t_args};
use crate::search_run::SearchRun;
use crate::{accounts, background};

/// How many pictures are loaded at the same time. Each large one can take
/// hundreds of megabytes until it is made smaller.
const AT_ONCE: usize = 3;

/// How many pictures wait at most. The user has scrolled past older ones.
const WAITING: usize = 60;

/// How long one may take. OneDrive can ask for breaks, and a network drive
/// that is gone would hold up all others.
const PATIENCE: Duration = Duration::from_secs(120);

/// How many pictures are kept, so that going back shows them at once.
fn kept(size: PictureSize) -> usize {
    match size {
        PictureSize::Small => 300,
        PictureSize::Large => 8,
    }
}

type Key = (FileId, PictureSize);

/// What is there to show of a file.
#[derive(Clone)]
pub enum Preview {
    Loading,
    Ready(Arc<RenderImage>),
    Failed {
        why: SharedString,
        /// Whether it can work the next time.
        again: bool,
    },
}

struct Known {
    preview: Preview,
    /// When it was shown last, by [`Previews::clock`].
    shown: u64,
}

pub struct Previews {
    run: Entity<SearchRun>,
    known: HashMap<Key, Known>,
    /// The last one is loaded first.
    waiting: Vec<Key>,
    loading: HashMap<Key, Task<()>>,
    clock: u64,
}

impl Previews {
    pub fn new(run: Entity<SearchRun>, cx: &mut Context<Self>) -> Self {
        cx.on_release(|this, cx| {
            for known in std::mem::take(&mut this.known).into_values() {
                forget(known.preview, cx);
            }
        })
        .detach();
        Self { run, known: HashMap::new(), waiting: Vec::new(), loading: HashMap::new(), clock: 0 }
    }

    /// The picture of a file for now. Starts to load it if it is not there.
    /// `None` if a file of this kind has none.
    pub fn show(&mut self, file: FileId, size: PictureSize, cx: &mut Context<Self>) -> Option<Preview> {
        self.clock += 1;
        let clock = self.clock;
        let preview = self.request(file, size, true, cx)?;
        if let Some(known) = self.known.get_mut(&(file, size)) {
            known.shown = clock;
        }
        Some(preview)
    }

    /// Loads a picture that will be needed soon, after all others.
    pub fn prepare(&mut self, file: FileId, size: PictureSize, cx: &mut Context<Self>) {
        self.request(file, size, false, cx);
    }

    /// Tries again to load a picture that failed.
    pub fn retry(&mut self, file: FileId, size: PictureSize, cx: &mut Context<Self>) {
        if self.known.get(&(file, size)).is_some_and(|known| matches!(known.preview, Preview::Failed { .. })) {
            self.known.remove(&(file, size));
            self.request(file, size, true, cx);
            cx.notify();
        }
    }

    fn request(&mut self, file: FileId, size: PictureSize, now: bool, cx: &mut Context<Self>) -> Option<Preview> {
        let key = (file, size);
        if let Some(known) = self.known.get(&key) {
            // It was only prepared so far, and now it is needed.
            if now && let Some(position) = self.waiting.iter().position(|waiting| *waiting == key) {
                let key = self.waiting.remove(position);
                self.waiting.push(key);
            }
            return Some(known.preview.clone());
        }
        let run = self.run.read(cx);
        if !is_picture(run.finished()?.comparison.file(file).1.name()) {
            return None;
        }
        self.known.insert(key, Known { preview: Preview::Loading, shown: self.clock });
        self.waiting.insert(if now { self.waiting.len() } else { 0 }, key);
        if self.waiting.len() > WAITING {
            // It is asked for again if it is shown again.
            let dropped = self.waiting.remove(0);
            self.known.remove(&dropped);
        }
        self.load(cx);
        Some(Preview::Loading)
    }

    /// Starts to load what waits, as far as there is room.
    fn load(&mut self, cx: &mut Context<Self>) {
        while self.loading.len() < AT_ONCE
            && let Some(key) = self.waiting.pop()
        {
            let run = self.run.read(cx);
            let Some(finished) = run.finished() else { return };
            let (side, entry) = finished.comparison.file(key.0);
            let Some(storage) = finished.search.storage(side).cloned() else { continue };
            let entry = entry.clone();
            let work = background::run(async move {
                let timeout = || Error::from(std::io::Error::from(std::io::ErrorKind::TimedOut));
                let picture = tokio::time::timeout(PATIENCE, storage.picture(&entry, key.1)).await;
                Ok(Arc::new(render_image(picture.map_err(|_| timeout())??)))
            });
            let task = cx.spawn(async move |this, cx| {
                let result = work.await;
                this.update(cx, |this, cx| this.loaded(key, result, cx)).ok(); // nobody looks at it any more
            });
            self.loading.insert(key, task);
        }
    }

    fn loaded(&mut self, key: Key, result: unikat_core::Result<Arc<RenderImage>>, cx: &mut Context<Self>) {
        self.loading.remove(&key);
        let preview = match result {
            Ok(image) => Preview::Ready(image),
            Err(error) => failed(&error, cx),
        };
        if let Some(known) = self.known.get_mut(&key) {
            known.preview = preview;
        }
        self.make_room(key.1, cx);
        self.load(cx);
        cx.notify();
    }

    /// Forgets the pictures that were not shown for the longest time.
    fn make_room(&mut self, size: PictureSize, cx: &mut App) {
        let done =
            self.known.iter().filter(|((_, of), known)| *of == size && !matches!(known.preview, Preview::Loading));
        let mut done: Vec<_> = done.map(|(key, known)| (known.shown, *key)).collect();
        let too_many = done.len().saturating_sub(kept(size));
        done.sort_by_key(|(shown, _)| *shown);
        for (_, key) in done.into_iter().take(too_many) {
            if let Some(known) = self.known.remove(&key) {
                forget(known.preview, cx);
            }
        }
    }
}

/// Frees what the graphics card keeps of a picture.
fn forget(preview: Preview, cx: &mut App) {
    if let Preview::Ready(image) = preview {
        cx.drop_image(image, None);
    }
}

/// Whether a file of this name is worth a try. OneDrive has pictures of videos
/// too.
pub fn is_picture(name: &str) -> bool {
    FileKinds::ImagesAndVideos.include(name)
}

fn failed(error: &Error, cx: &App) -> Preview {
    let (why, again) = match error {
        Error::NoPicture(_) => (t(cx, "preview-none"), false),
        Error::Changed(_) | Error::Gone(_) => (t(cx, "preview-changed"), false),
        error => (t_args(cx, "preview-failed", &[("details", &accounts::describe(error, cx))]), true),
    };
    Preview::Failed { why, again }
}

/// GPUI has blue first and red last.
fn render_image(picture: Picture) -> RenderImage {
    let Picture { width, height, mut pixels } = picture;
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let image = RgbaImage::from_raw(width, height, pixels).unwrap_or_default();
    RenderImage::new([Frame::new(image)])
}

/// A small picture for a list, or a sign for the kind of file where there is
/// none. The list has to name the file, so this says nothing to screen
/// readers.
pub fn thumbnail(preview: Option<&Preview>, name: &str, size: Size<Pixels>, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let frame = div()
        .flex_none()
        .w(size.width)
        .h(size.height)
        .rounded(theme.radius)
        .overflow_hidden()
        .bg(theme.secondary)
        .flex()
        .items_center()
        .justify_center();
    match preview {
        Some(Preview::Ready(image)) => {
            frame.child(img(image.clone()).size_full().rounded(theme.radius).object_fit(ObjectFit::Cover))
        }
        _ => frame.child(sign(name).small().text_color(theme.muted_foreground)),
    }
    .into_any_element()
}

/// Stands for a file that cannot be shown.
pub fn sign(name: &str) -> Icon {
    Icon::new(if is_picture(name) { IconName::Image } else { IconName::FileText })
}
