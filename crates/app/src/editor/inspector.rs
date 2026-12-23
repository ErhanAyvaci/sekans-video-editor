//! The settings of what is selected on the timeline.

use std::ops::RangeInclusive;

use eframe::egui::{self, DragValue, Id, RichText, TextEdit};
use sekans_project::{
    Animation, AnimationKind, Clip, Item, Point, SoundKind, SoundLayer, Source, TextLayer,
    TextStyle, limits,
};
use sekans_render::SafeArea;

use super::{
    desk::Desk,
    shelf::NAME_CHARS,
    time,
    timeline::{clip_name, file_name},
};
use crate::{
    panel::unit::Unit,
    theme,
    widgets::{self, Label, NUMBER_WIDTH, Number, follow_focus, segments},
};

/// Extra space above the name of a part.
const PART_GAP: f32 = 8.0;
/// Longest animation or fade that can be set, in frames.
const LONGEST: u64 = 600;
/// What an animation gets when it is chosen, in frames.
const NEW_ANIMATION: u32 = 20;

const SHORTCUTS: [(&str, &str); 8] = [
    ("Boşluk", "Oynatır veya durdurur"),
    ("S", "İmlecin altındaki klibi böler"),
    ("Delete", "Seçili öğeyi siler"),
    ("Ctrl + Z", "Geri alır"),
    ("Ctrl + Y", "Yineler"),
    ("← →", "Bir kare geri, bir kare ileri"),
    ("Home, End", "Başa, sona gider"),
    ("Ctrl + tekerlek", "Çizelgeyi yakınlaştırır"),
];

/// Shown with every piece of music.
pub const COPYRIGHT: &str = "Başkasının müziğini izinsiz kullanırsan video kaldırılabilir veya sesi \
                         kapatılabilir. Telifsiz ya da izinli müzik seç.";

#[derive(Default)]
pub struct Inspector {
    /// The text that is being typed. It may be empty for a moment, which a project does not allow.
    draft: String,
}

/// The text field with the name of the project.
pub fn name_field() -> Id {
    Id::unique("project name")
}

impl Inspector {
    /// `saved_name` is the name of the project in the list of all projects, once it is there.
    pub fn show(&mut self, ui: &mut egui::Ui, desk: &mut Desk, saved_name: Option<&str>) {
        match desk.selected() {
            Item::Project => self.project(ui, desk, saved_name),
            Item::Clip(id) => {
                if let Some(clip) = desk.project().clip(id).cloned() {
                    clip_settings(ui, desk, &clip);
                }
            }
            Item::Text(id) => {
                if let Some(text) = desk.project().text(id).cloned() {
                    self.text(ui, desk, &text);
                }
            }
            Item::Sound(id) => {
                if let Some(sound) = desk.project().sound(id).cloned() {
                    self.sound(ui, desk, &sound);
                }
            }
        }
    }

    fn project(&mut self, ui: &mut egui::Ui, desk: &mut Desk, saved_name: Option<&str>) {
        ui.heading("Proje");
        let label = Label {
            name: "Projenin adı",
            help: "Yalnızca sen görürsün; videoda yazmaz.",
        };
        let stored = desk.project().name.clone();
        let id = name_field();
        if self.write(ui, desk, id, label, &stored, NAME_CHARS, false) {
            let name = self.draft.clone();
            desk.drag("project name", |project| {
                project.name = name;
                Ok(())
            });
        }
        // The file has another name if this one is empty or taken.
        if let Some(saved) = saved_name.filter(|saved| *saved != stored.trim())
            && !ui.memory(|memory| memory.has_focus(id))
        {
            note(ui, format!("“{saved}” adıyla kaydedildi."));
        }
        part(ui, "Kısa yollar");
        egui::Grid::new("shortcuts")
            .num_columns(2)
            .spacing([16.0, 5.0])
            .min_row_height(0.0)
            .show(ui, |ui| {
                for (keys, meaning) in SHORTCUTS {
                    ui.label(RichText::new(keys).small());
                    ui.label(RichText::new(meaning).weak().small());
                    ui.end_row();
                }
            });
        ui.add_space(PART_GAP);
        let hint = "Bir öğeye tıklayınca ayarları burada açılır. Öğeleri sürükleyerek taşır, \
                    kenarlarından çekerek kısaltır veya uzatırsın.";
        ui.label(RichText::new(hint).weak().small());
    }

    fn text(&mut self, ui: &mut egui::Ui, desk: &mut Desk, text: &TextLayer) {
        title(ui, desk, "Yazı", "Yazıyı sil");
        let label = Label {
            name: "Metin",
            help: "Videoda görünecek yazı. Enter yeni satıra geçer.",
        };
        let key = |what: &str| format!("text {} {what}", text.id);
        let id = Id::unique("text").with(text.id);
        let mut new = text.clone();
        let mut changed = None;
        let most = limits::TEXT_MAX_CHARS;
        if self.write(ui, desk, id, label, &text.text, most, true) {
            if self.draft.trim().is_empty() {
                desk.forget_problem();
            } else {
                new.text.clone_from(&self.draft);
                changed = Some("content");
            }
        }
        if self.draft.trim().is_empty() {
            let hint = "Yazı boş olamaz. Bir şey yazmazsan eskisi geri gelir.";
            let color = ui.visuals().error_fg_color;
            ui.label(RichText::new(hint).color(color).small());
        }

        let styles = [
            (TextStyle::Neon, "Neon"),
            (TextStyle::Outlined, "Kenarlıklı"),
            (TextStyle::Plain, "Sade"),
        ];
        if let Some(style) = choose(ui, "Biçim", Some(text.style), &styles) {
            new.style = style;
            changed = Some("style");
        }
        let about = match text.style {
            TextStyle::Neon => "Oyunun başlığı gibi parlar.",
            TextStyle::Outlined => "Kalın ve koyu kenarlı; her görüntüde okunur.",
            TextStyle::Plain if text.boxed => "Düz beyaz; kutuyla her görüntüde okunur.",
            TextStyle::Plain => "Yalnızca hafif gölgeli; açık renkli görüntüde zor okunur.",
        };
        note(ui, about);
        let boxed = theme::switch(ui, &mut new.boxed, "Kutu");
        follow_focus(ui, &boxed);
        let help = "Yazının arkasına koyu, yarı saydam bir kutu koyar.";
        if boxed.on_hover_text(help).changed() {
            changed = Some("boxed");
        }
        let size = row(
            "Boy",
            "Harflerin büyüklüğü (videonun eni 1080 px).",
            Unit::Pixels,
        );
        if let Some(value) = number(ui, size, text.size, limits::TEXT_SIZE) {
            new.size = value;
            changed = Some("size");
        }

        part(ui, "Yer");
        // As far inside as the buttons of the video apps leave free.
        let safe = SafeArea::STANDARD;
        let places = [
            (safe.top as f32 + 120.0, "Üst"),
            (960.0, "Orta"),
            (1920.0 - safe.bottom as f32 - 120.0, "Alt"),
        ];
        let place = places.iter().map(|(y, _)| *y).find(|y| *y == text.center.y);
        if let Some(y) = choose(ui, "Hazır yerler", place, &places) {
            new.center = Point { x: 540.0, y };
            changed = Some("place");
        }
        let across = row(
            "Yatay",
            "Yazının ortası soldan ne kadar içeride.",
            Unit::Pixels,
        );
        if let Some(x) = number(ui, across, text.center.x, limits::TEXT_X) {
            new.center.x = x;
            changed = Some("x");
        }
        let down = row(
            "Dikey",
            "Yazının ortası yukarıdan ne kadar aşağıda.",
            Unit::Pixels,
        );
        if let Some(y) = number(ui, down, text.center.y, limits::TEXT_Y) {
            new.center.y = y;
            changed = Some("y");
        }

        part(ui, "Zaman");
        let start = "Yazının videoda göründüğü an";
        if let Some(start) = time_row(ui, "Başlangıç", start, text.start, 0..=u64::from(u32::MAX))
        {
            new.start = start;
            changed = Some("start");
        }
        let length = "Yazının ne kadar göründüğü";
        if let Some(length) = time_row(ui, "Süre", length, text.length, 1..=u64::from(u32::MAX)) {
            new.length = length;
            changed = Some("length");
        }

        part(ui, "Giriş ve çıkış");
        if let Some(enter) = animation(ui, "Giriş", text.enter) {
            new.enter = enter;
            changed = Some("enter");
        }
        if let Some(exit) = animation(ui, "Çıkış", text.exit) {
            new.exit = exit;
            changed = Some("exit");
        }
        if let Some(what) = changed {
            desk.drag(&key(what), |project| project.replace_text(new));
        }
    }

    fn sound(&mut self, ui: &mut egui::Ui, desk: &mut Desk, sound: &SoundLayer) {
        let kind = match sound.kind {
            SoundKind::Music => "Müzik",
            SoundKind::Voice => "Konuşma",
        };
        title(ui, desk, kind, "Sesi sil");
        note(ui, file_name(&sound.path));
        if sound.kind == SoundKind::Music {
            note(ui, COPYRIGHT);
        }
        let mut new = sound.clone();
        let mut changed = None;
        let volume = row("Düzey", "%100 dosyanın kendi sesidir.", Unit::Percent);
        if let Some(value) = number(ui, volume, sound.volume, limits::VOLUME) {
            new.volume = value;
            changed = Some("volume");
        }
        let start = "Sesin videoda başladığı an";
        if let Some(start) = time_row(ui, "Başlangıç", start, sound.start, 0..=u64::from(u32::MAX))
        {
            new.start = start;
            changed = Some("start");
        }
        let fade = "Sesin sessizlikten tam düzeye çıkma süresi";
        if let Some(frames) = time_row(ui, "Yükselme", fade, sound.fade_in.into(), 0..=LONGEST) {
            new.fade_in = frames as u32;
            changed = Some("fade in");
        }
        let fade = "Sesin sonunda sessizliğe inme süresi";
        if let Some(frames) = time_row(ui, "Kısılma", fade, sound.fade_out.into(), 0..=LONGEST) {
            new.fade_out = frames as u32;
            changed = Some("fade out");
        }
        if sound.kind == SoundKind::Voice {
            ui.add_space(PART_GAP);
            let label = Label {
                name: "Konuşulan metin",
                help: "Replik dosyasına yazılır; videoda görünmez.",
            };
            let id = Id::unique("transcript").with(sound.id);
            let most = limits::TRANSCRIPT_MAX_CHARS;
            if self.write(ui, desk, id, label, &sound.transcript, most, true) {
                new.transcript.clone_from(&self.draft);
                changed = Some("transcript");
            }
            note(ui, label.help);
        }
        if let Some(what) = changed {
            let key = format!("sound {} {what}", sound.id);
            desk.drag(&key, |project| project.replace_sound(new));
        }
    }

    /// A text field for `stored` that writes into the draft. Returns whether it was changed.
    #[expect(
        clippy::too_many_arguments,
        reason = "all of it differs from field to field"
    )]
    fn write(
        &mut self,
        ui: &mut egui::Ui,
        desk: &mut Desk,
        id: Id,
        label: Label,
        stored: &str,
        most: usize,
        has_lines: bool,
    ) -> bool {
        if !ui.memory(|memory| memory.has_focus(id)) && self.draft != stored {
            stored.clone_into(&mut self.draft);
            desk.forget_problem();
        }
        let length = self.draft.chars().count();
        let name = ui
            .horizontal(|ui| {
                let name = widgets::name(ui, label);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let count = RichText::new(format!("{length}/{most} karakter")).small();
                    ui.label(if length >= most {
                        count.color(ui.visuals().warn_fg_color)
                    } else {
                        count.weak()
                    });
                });
                name
            })
            .inner;
        let field = if has_lines {
            TextEdit::multiline(&mut self.draft).desired_rows(2)
        } else {
            TextEdit::singleline(&mut self.draft)
        };
        let field = field.id(id).char_limit(most).desired_width(f32::INFINITY);
        let field = ui.add(field).labelled_by(name.id).on_hover_text(label.help);
        follow_focus(ui, &field);
        field.changed()
    }
}

fn clip_settings(ui: &mut egui::Ui, desk: &mut Desk, clip: &Clip) {
    let id = clip.id;
    let is_game = matches!(clip.source, Source::Simulation(_));
    let kind = if is_game { "Oyun klibi" } else { "Video klibi" };
    title(ui, desk, kind, "Klibi sil");
    note(
        ui,
        format!(
            "{} · çizelgede {} sürüyor",
            clip_name(clip),
            time::format(clip.length())
        ),
    );

    if is_game {
        let replay = ui
            .button("Final tekrarı ekle")
            .on_hover_text("Oyunun son 3 saniyesini yarı hızda bir kez daha gösterir.");
        follow_focus(ui, &replay);
        if replay.clicked() {
            desk.add_replay();
        }
    }

    part(ui, "Hız");
    let speeds = [
        (25, "0,25x"),
        (50, "0,5x"),
        (100, "1x"),
        (200, "2x"),
        (400, "4x"),
    ];
    if let Some(speed) = segments(
        ui,
        ui.available_width(),
        Some("Hız"),
        Some(clip.speed),
        &speeds,
    ) {
        desk.edit(|project| project.set_clip_speed(id, speed));
    }
    let what = Number {
        is_logarithmic: true,
        ..row(
            "Başka hız",
            "1x normal hızdır; küçük sayı yavaşlatır.",
            Unit::Times,
        )
    };
    let shares = share(*limits::SPEED.start())..=share(*limits::SPEED.end());
    if let Some(speed) = widgets::number(ui, what, share(clip.speed), shares) {
        let speed = (speed * 100.0).round() as u32;
        desk.drag(&format!("clip {id} speed"), |p| p.set_clip_speed(id, speed));
    }

    part(ui, "Kullanılan bölüm");
    let (first, last) = (u64::from(clip.start), u64::from(clip.end));
    let help = "Klibin, oyunun veya dosyanın neresinden başladığı";
    if let Some(start) = time_row(ui, "Başlangıç", help, first, 0..=last - 1) {
        let key = format!("clip {id} start");
        desk.drag(&key, |p| p.trim_clip(id, start as u32, clip.end));
    }
    let help = "Klibin, oyunun veya dosyanın neresinde bittiği";
    let ends = first + 1..=u64::from(clip.source_frames);
    if let Some(end) = time_row(ui, "Bitiş", help, last, ends) {
        let key = format!("clip {id} end");
        desk.drag(&key, |p| p.trim_clip(id, clip.start, end as u32));
    }

    part(ui, "Ses");
    let volume = row("Düzey", "%100 klibin kendi sesidir.", Unit::Percent);
    if let Some(volume) = number(ui, volume, clip.volume, limits::VOLUME) {
        let key = format!("clip {id} volume");
        desk.drag(&key, |p| p.set_clip_volume(id, volume));
    }
    let mut is_muted = clip.muted;
    let mute = theme::switch(ui, &mut is_muted, "Sustur");
    follow_focus(ui, &mute);
    if mute.on_hover_text("Bu klibin sesini kapatır.").changed() {
        desk.edit(|project| project.set_clip_muted(id, is_muted));
    }

    part(ui, "Kırpma");
    let mut crop = clip.crop;
    let mut changed = None;
    let zoom = row(
        "Yakınlaştırma",
        "1x görüntünün sığan en büyük hâlidir.",
        Unit::Times,
    );
    if let Some(value) = number(ui, zoom, crop.zoom, limits::ZOOM) {
        (crop.zoom, changed) = (value, Some("zoom"));
    }
    let across = row(
        "Yatay orta",
        "Görünen bölümün ortası; %50 tam ortadır.",
        Unit::Percent,
    );
    if let Some(x) = number(ui, across, crop.center.x, limits::CROP_CENTER) {
        (crop.center.x, changed) = (x, Some("x"));
    }
    let down = row(
        "Dikey orta",
        "Görünen bölümün ortası; %50 tam ortadır.",
        Unit::Percent,
    );
    if let Some(y) = number(ui, down, crop.center.y, limits::CROP_CENTER) {
        (crop.center.y, changed) = (y, Some("y"));
    }
    if let Some(what) = changed {
        let key = format!("clip {id} crop {what}");
        desk.drag(&key, |project| project.set_clip_crop(id, crop));
    }

    part(ui, "Sıra");
    ui.horizontal_wrapped(|ui| {
        for (name, places) in [("Sola taşı", -1), ("Sağa taşı", 1)] {
            let button = ui
                .add_enabled(desk.can_move_clip(places), egui::Button::new(name))
                .on_hover_text("Klibin sırasını değiştirir. Çizelgede sürükleyerek de olur.")
                .on_disabled_hover_text("Bu yanda başka klip yok.");
            follow_focus(ui, &button);
            if button.clicked() {
                desk.move_clip(places);
            }
        }
    });
}

fn part(ui: &mut egui::Ui, name: &str) {
    ui.add_space(PART_GAP);
    ui.label(theme::section(name));
}

fn note(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).weak().small());
}

/// What is selected, with the button that deletes it.
fn title(ui: &mut egui::Ui, desk: &mut Desk, kind: &str, delete: &str) {
    ui.horizontal(|ui| {
        ui.heading(kind);
        let right = egui::Layout::right_to_left(egui::Align::Center);
        ui.with_layout(right, |ui| {
            let button = ui
                .button(delete)
                .on_hover_text("Çizelgeden kaldırır (Delete). “Geri al” ile dönülebilir.");
            follow_focus(ui, &button);
            if button.clicked() {
                desk.delete_selected();
            }
        });
    });
}

fn row(name: &'static str, help: &'static str, unit: Unit) -> Number {
    Number {
        label: Label { name, help },
        unit,
        is_logarithmic: false,
    }
}

fn number(ui: &mut egui::Ui, what: Number, stored: f32, range: RangeInclusive<f32>) -> Option<f32> {
    let ends = f64::from(*range.start())..=f64::from(*range.end());
    // Rounding to f32 must not step over the end.
    widgets::number(ui, what, stored.into(), ends)
        .map(|new| (new as f32).clamp(*range.start(), *range.end()))
}

fn share(percent: u32) -> f64 {
    f64::from(percent) / 100.0
}

/// A name with a few options next to it.
fn choose<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    name: &'static str,
    chosen: Option<T>,
    options: &[(T, &str)],
) -> Option<T> {
    ui.label(name);
    segments(ui, ui.available_width(), Some(name), chosen, options)
}

/// A name with a box for a time. Returns the new number of frames.
fn time_row(
    ui: &mut egui::Ui,
    name: &'static str,
    help: &str,
    frames: u64,
    range: RangeInclusive<u64>,
) -> Option<u64> {
    let mut shown = frames as f64;
    ui.horizontal(|ui| {
        let label = Label { name, help: "" };
        let name = widgets::name_column(ui, label);
        // On the right, like the numbers next to the sliders.
        ui.add_space(ui.available_width() - NUMBER_WIDTH);
        let field = DragValue::new(&mut shown)
            .min_size(egui::vec2(NUMBER_WIDTH, theme::CONTROL_HEIGHT))
            .range(*range.start() as f64..=*range.end() as f64)
            .clamp_existing_to_range(false)
            .max_decimals(0)
            .custom_formatter(|frames, _| time::format(frames.round() as u64))
            .custom_parser(|text| time::parse(text).map(|frames| frames as f64))
            .update_while_editing(false);
        let help = format!("{help}: dakika:saniye,kare. Bir saniye 60 karedir.");
        let field = ui.add(field).labelled_by(name.id).on_hover_text(help);
        follow_focus(ui, &field);
    });
    let new = (shown.round() as u64).clamp(*range.start(), *range.end());
    (shown != frames as f64 && new != frames).then_some(new)
}

fn animation(ui: &mut egui::Ui, name: &'static str, animation: Animation) -> Option<Animation> {
    let kinds = [
        (AnimationKind::None, "Yok"),
        (AnimationKind::Fade, "Solarak"),
        (AnimationKind::Slide, "Kayarak"),
        (AnimationKind::Pop, "Zıplayarak"),
    ];
    let mut new = animation;
    if let Some(kind) = choose(ui, name, Some(animation.kind), &kinds) {
        new.kind = kind;
        if new.frames == 0 && kind != AnimationKind::None {
            new.frames = NEW_ANIMATION;
        }
    }
    if animation.kind != AnimationKind::None {
        let help = "Hareketin ne kadar sürdüğü";
        // Two rows with the same name need different places in the memory of egui.
        let frames = ui.push_id(name, |ui| {
            time_row(ui, "Süresi", help, animation.frames.into(), 1..=LONGEST)
        });
        if let Some(frames) = frames.inner {
            new.frames = frames as u32;
        }
    }
    (new != animation).then_some(new)
}
