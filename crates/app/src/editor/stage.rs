//! The picture above the timeline.

use std::{cell::RefCell, sync::Arc};

use eframe::{
    egui::{self, Pos2, Rect, TextStyle as Font, Vec2, pos2, text::LayoutJob, vec2},
    egui_wgpu::RenderState,
    wgpu,
};
use sekans_export::project::texts_at;
use sekans_project::{Crop, Project};
use sekans_render::{Compositor, FRAME_HEIGHT, FRAME_WIDTH, Image, RenderError};

use super::{
    pictures::{Picture, Pictures, Place},
    prepare::{Copy, Preparations},
    timeline::clip_name,
};
use crate::preview::paint;

/// Frames of the timeline whose pictures are read ahead (0.13 s).
const AHEAD: u64 = 8;

/// What is to be drawn.
pub struct View<'a> {
    pub project: &'a Project,
    /// Changes with the project.
    pub revision: u64,
    /// One of the video, so there is always a clip.
    pub frame: u64,
    pub preparations: &'a mut Preparations,
}

/// Where a text is seen while it is at rest, in pixels of the picture.
#[derive(Debug, Clone, PartialEq)]
pub struct TextPlace {
    pub id: u64,
    /// With its box.
    pub bounds: Rect,
    /// Not always the one in the project: no text is drawn beyond the edges.
    pub center: Pos2,
    /// All places where the center can be.
    pub reach: Rect,
}

impl TextPlace {
    /// `bounds` tells where the text is seen when its center is put somewhere.
    fn find(id: u64, center: [f32; 2], bounds: impl Fn([f32; 2]) -> Option<Rect>) -> Option<Self> {
        let size = [FRAME_WIDTH as f32, FRAME_HEIGHT as f32];
        // Nothing is in the way there.
        let middle = size.map(|side| side / 2.0);
        let offset = bounds(middle)?.min - Pos2::from(middle);
        let seen = |center| bounds(center).map(|bounds| (bounds.min - offset).round());
        Some(Self {
            id,
            bounds: bounds(center)?,
            center: seen(center)?,
            reach: Rect::from_min_max(seen([0.0; 2])?, seen(size)?),
        })
    }
}

/// Draws one frame of the video.
pub trait Stage {
    /// `area` is 9:16. Must not wait for anything: what is not ready yet is drawn later, after a
    /// repaint was asked for.
    fn paint(&mut self, ui: &mut egui::Ui, view: View, area: Rect);

    /// The texts in a frame of the timeline, from back to front.
    fn text_places(&mut self, project: &Project, frame: u64) -> Vec<TextPlace>;

    /// Another project follows, whose revisions start over.
    fn forget(&mut self) {}

    /// Ends all threads.
    fn finish(&mut self) {}
}

/// Name of the clip, and why it cannot be seen yet.
#[derive(Debug, PartialEq)]
struct Notice {
    name: String,
    state: String,
}

/// Finds the picture for every frame.
struct Projector {
    pictures: Pictures,
    /// Stays until the next one is there.
    shown: Option<Shown>,
}

struct Shown {
    place: Place,
    picture: Arc<Picture>,
    crop: Crop,
}

impl Projector {
    /// Never waits.
    fn turn_to(&mut self, view: &mut View) -> Option<Notice> {
        self.pictures.want(look_ahead(view));
        let at = view.project.clip_at(view.frame)?;
        let state = match view.preparations.copy(&at.clip.source) {
            Copy::Waiting => "Önizleme sırasını bekliyor.".to_owned(),
            Copy::Working(None) => PREPARING.to_owned(),
            Copy::Working(Some(share)) => {
                format!("Önizleme hazırlanıyor: %{}", (share * 100.0) as u32)
            }
            Copy::Failed(message) => message.to_owned(),
            Copy::Ready(copy) if !copy.has_pictures => "Bu dosyada görüntü yok.".to_owned(),
            Copy::Ready(copy) => {
                let place = Place {
                    copy: Arc::clone(copy),
                    frame: at.source_frame,
                };
                self.show(place, at.clip.crop, view.preparations);
                if self.shown.is_some() {
                    return None;
                }
                PREPARING.to_owned()
            }
        };
        self.shown = None;
        Some(Notice {
            name: clip_name(at.clip),
            state,
        })
    }

    fn show(&mut self, place: Place, crop: Crop, preparations: &mut Preparations) {
        if let Some(shown) = &mut self.shown
            && shown.place == place
        {
            shown.crop = crop;
            return;
        }
        match self.pictures.get(&place) {
            Some(Ok(picture)) => {
                let shown = Shown {
                    place,
                    picture,
                    crop,
                };
                if let Some(old) = self.shown.replace(shown) {
                    self.pictures.give_back(old.picture);
                }
            }
            Some(Err(message)) => {
                self.shown = None;
                preparations.complain(&place.copy, &message);
            }
            // Too late: the last one stays.
            None => {}
        }
    }
}

const PREPARING: &str = "Önizleme hazırlanıyor.";

fn look_ahead(view: &View) -> Vec<Place> {
    let mut places: Vec<Place> = Vec::new();
    for frame in view.frame..view.frame + AHEAD {
        if let Some(at) = view.project.clip_at(frame)
            && let Copy::Ready(copy) = view.preparations.copy(&at.clip.source)
            && copy.has_pictures
        {
            let place = Place {
                copy: Arc::clone(copy),
                frame: at.source_frame,
            };
            if !places.contains(&place) {
                places.push(place);
            }
        }
    }
    places
}

/// Shows the video as it will be, on the graphics device of the window.
pub struct LiveStage {
    projector: Projector,
    compositor: Compositor,
    /// Belongs to the frame of the compositor.
    texture: egui::TextureId,
    /// What the compositor has drawn: revision, frame and picture.
    drawn: Option<(u64, u64, Option<Place>)>,
    has_failed: bool,
}

impl LiveStage {
    pub fn new(state: &RenderState, ctx: egui::Context) -> Result<Self, RenderError> {
        let compositor = Compositor::new(state.device.clone(), state.queue.clone())?;
        let texture = state.renderer.write().register_native_texture(
            &state.device,
            compositor.display_view(),
            wgpu::FilterMode::Linear,
        );
        Ok(Self::with(compositor, texture, move || {
            ctx.request_repaint();
        }))
    }

    pub fn with(
        compositor: Compositor,
        texture: egui::TextureId,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self {
            projector: Projector {
                pictures: Pictures::new(wake),
                shown: None,
            },
            compositor,
            texture,
            drawn: None,
            has_failed: false,
        }
    }

    /// Path and number of the picture that is on the screen.
    #[cfg(test)]
    pub fn shown(&self) -> Option<(&std::path::Path, u32)> {
        let shown = self.projector.shown.as_ref()?;
        Some((&shown.place.copy.path, shown.place.frame))
    }

    /// The whole picture as it was drawn last.
    #[cfg(test)]
    pub fn pixels(&self) -> Vec<u8> {
        self.compositor.read_rgba().unwrap()
    }

    /// Draws only if something is different from the last time.
    fn compose(&mut self, view: &View) {
        let shown = self.projector.shown.as_ref();
        let place = shown.map(|shown| shown.place.clone());
        let wanted = Some((view.revision, view.frame, place));
        if self.drawn == wanted {
            return;
        }
        self.drawn = wanted;
        let picture = shown.map(|shown| sekans_render::Picture {
            image: Image::Rgba {
                pixels: &shown.picture.pixels,
                width: shown.picture.width,
                height: shown.picture.height,
            },
            center: [shown.crop.center.x, shown.crop.center.y],
            zoom: shown.crop.zoom,
        });
        let texts = texts_at(view.project, view.frame);
        self.has_failed = self.compositor.render(picture, &texts).is_err();
    }

    /// The height, as a share of the frame, at which the notice covers no text.
    fn free_height(&mut self, view: &View, size: Vec2, scale: f32) -> f32 {
        let texts = texts_at(view.project, view.frame);
        let bounds: Vec<_> = texts
            .iter()
            .filter_map(|text| self.compositor.text_bounds(text))
            .collect();
        let is_free = |share: &f32| {
            let half = (size.y / 2.0 + MARGIN) / scale;
            let middle = share * FRAME_HEIGHT as f32;
            let covers = |bounds: &sekans_render::Rect| {
                bounds.top < middle + half && bounds.bottom > middle - half
            };
            !bounds.iter().any(covers)
        };
        [0.5, 0.35, 0.65, 0.2, 0.8]
            .into_iter()
            .find(is_free)
            .unwrap_or(0.5)
    }
}

impl Stage for LiveStage {
    fn paint(&mut self, ui: &mut egui::Ui, mut view: View, area: Rect) {
        let mut notice = self.projector.turn_to(&mut view);
        self.compose(&view);
        paint(ui, self.texture, area);
        if self.has_failed {
            notice = Some(Notice {
                name: "Önizleme çizilemedi".to_owned(),
                state: "Ekran kartı bu görüntüyü işleyemedi; üretilecek video bundan etkilenmez."
                    .to_owned(),
            });
        }
        if let Some(notice) = notice {
            let galley = layout(ui, &notice, area);
            let scale = area.width() / FRAME_WIDTH as f32;
            let height = self.free_height(&view, galley.size(), scale);
            show(ui, galley, area, height);
        }
    }

    fn text_places(&mut self, project: &Project, frame: u64) -> Vec<TextPlace> {
        let layers = project.texts_at(frame).map(|(layer, _)| layer);
        let texts = texts_at(project, frame);
        let compositor = RefCell::new(&mut self.compositor);
        layers
            .zip(&texts)
            .filter_map(|(layer, text)| {
                TextPlace::find(layer.id, text.center, |center| {
                    let text = sekans_render::Text { center, ..*text };
                    let bounds = compositor.borrow_mut().text_bounds(&text)?;
                    Some(Rect::from_min_max(
                        pos2(bounds.left, bounds.top),
                        pos2(bounds.right, bounds.bottom),
                    ))
                })
            })
            .collect()
    }

    fn forget(&mut self) {
        self.drawn = None;
    }

    fn finish(&mut self) {
        self.projector.pictures.finish();
    }
}

/// Space around a notice.
const MARGIN: f32 = 12.0;
/// In a small window the notice is wider than the picture, but not than this.
const LEAST_WIDTH: f32 = 240.0;

fn layout(ui: &egui::Ui, notice: &Notice, area: Rect) -> Arc<egui::Galley> {
    let widest = ui.max_rect().width().min(LEAST_WIDTH);
    let mut job = LayoutJob::default();
    job.wrap.max_width = area.width().max(widest) - 2.0 * MARGIN;
    job.halign = egui::Align::Center;
    let visuals = ui.visuals();
    for (text, color) in [
        (format!("{}\n", notice.name), visuals.text_color()),
        (notice.state.clone(), visuals.weak_text_color()),
    ] {
        let font = Font::Small.resolve(ui.style());
        job.append(&text, 0.0, egui::TextFormat::simple(font, color));
    }
    ui.painter().layout_job(job)
}

fn show(ui: &mut egui::Ui, text: Arc<egui::Galley>, area: Rect, height: f32) {
    let half = (text.size().y / 2.0).min(area.height() / 2.0);
    let middle = area.top() + height * area.height();
    let middle = middle.clamp(area.top() + half, area.bottom() - half);
    let middle = pos2(area.center().x, middle);
    let size = vec2(text.size().x.max(area.width()), text.size().y);
    // Also read by screen readers.
    ui.put(Rect::from_center_size(middle, size), egui::Label::new(text));
}

/// Tells only what would be seen, for tests without a graphics card.
#[cfg(test)]
pub struct Placeholder {
    projector: Projector,
}

#[cfg(test)]
impl Placeholder {
    pub fn new() -> Self {
        Self {
            projector: Projector {
                pictures: super::pictures::tests::numbers(),
                shown: None,
            },
        }
    }
}

#[cfg(test)]
impl Stage for Placeholder {
    fn paint(&mut self, ui: &mut egui::Ui, mut view: View, area: Rect) {
        let notice = self.projector.turn_to(&mut view);
        let shown = self.projector.shown.as_ref();
        let notice = notice.unwrap_or_else(|| Notice {
            name: shown.map_or_else(String::new, |shown| {
                shown.place.copy.path.display().to_string()
            }),
            state: shown.map_or_else(String::new, |shown| {
                super::pictures::tests::number(&shown.picture).to_string()
            }),
        });
        let text = layout(ui, &notice, area);
        show(ui, text, area, 0.5);
    }

    /// Every letter is half as wide as it is high.
    fn text_places(&mut self, project: &Project, frame: u64) -> Vec<TextPlace> {
        const SPACE: f32 = 48.0;
        let place = |text: &sekans_project::TextLayer| {
            let letters = text.text.lines().map(|line| line.chars().count()).max()?;
            let size = vec2(letters as f32 / 2.0, text.text.lines().count() as f32) * text.size;
            let least = (size / 2.0 + Vec2::splat(SPACE)).to_pos2();
            let most = pos2(FRAME_WIDTH as f32, FRAME_HEIGHT as f32) - least.to_vec2();
            TextPlace::find(text.id, [text.center.x, text.center.y], |center| {
                let center = Pos2::from(center).min(most).max(least);
                Some(Rect::from_center_size(center, size))
            })
        };
        let texts = project.texts_at(frame);
        texts.filter_map(|(text, _)| place(text)).collect()
    }
}
