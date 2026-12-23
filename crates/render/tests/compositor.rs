//! Composes frames of the editor on the real graphics device and checks their pixels.

mod samples;

use std::io::Write;

use sekans_config::Look;
use sekans_render::{
    Animation, AnimationKind, Compositor, Effects, FRAME_BYTES, FRAME_HEIGHT, FRAME_WIDTH,
    FrameReader, FrameRenderer, Gpu, Image, Picture, Rect, RenderError, Text, TextStyle, wgpu,
};

const FRAME: [u32; 2] = [FRAME_WIDTH, FRAME_HEIGHT];

/// Returns `None` when the machine has no graphics adapter; any other failure is a real error.
fn open(test: &str) -> Option<(Compositor, Gpu)> {
    let gpu = match Gpu::headless() {
        Ok(gpu) => gpu,
        Err(RenderError::NoAdapter(error)) => {
            let _ = writeln!(
                std::io::stderr(),
                "SKIPPED {test}: no GPU adapter ({error})"
            );
            return None;
        }
        Err(error) => panic!("{error}"),
    };
    let compositor = Compositor::new(gpu.device.clone(), gpu.queue.clone()).unwrap();
    Some((compositor, gpu))
}

fn frame(compositor: &mut Compositor, picture: Option<Picture>, texts: &[Text]) -> Vec<u8> {
    compositor.render(picture, texts).unwrap();
    let pixels = compositor.read_rgba().unwrap();
    assert_eq!(pixels.len(), FRAME_BYTES);
    assert!(pixels.chunks(4).all(|pixel| pixel[3] == 255));
    pixels
}

fn image([width, height]: [u32; 2], color: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let [r, g, b] = color(x, y);
            pixels.extend([r, g, b, 255]);
        }
    }
    pixels
}

fn picture(pixels: &[u8], [width, height]: [u32; 2]) -> Picture<'_> {
    Picture {
        image: Image::Rgba {
            pixels,
            width,
            height,
        },
        center: [0.5; 2],
        zoom: 1.0,
    }
}

fn at(pixels: &[u8], x: u32, y: u32) -> [u8; 3] {
    let start = ((y * FRAME_WIDTH + x) * 4) as usize;
    pixels[start..start + 3].try_into().unwrap()
}

const LOOKS: [(TextStyle, bool); 6] = [
    (TextStyle::Neon, false),
    (TextStyle::Outlined, false),
    (TextStyle::Plain, false),
    (TextStyle::Neon, true),
    (TextStyle::Outlined, true),
    (TextStyle::Plain, true),
];

fn text(text: &str) -> Text<'_> {
    Text {
        text,
        center: [540.0, 960.0],
        size: 80.0,
        style: TextStyle::Outlined,
        boxed: false,
        enter: Animation::default(),
        exit: Animation::default(),
        frame: 0,
        length: 60,
    }
}

/// Box around all pixels that differ.
fn changed(before: &[u8], after: &[u8]) -> Option<Rect> {
    let mut found: Option<Rect> = None;
    for (index, (a, b)) in before.chunks(4).zip(after.chunks(4)).enumerate() {
        if a != b {
            let index = index as u32;
            let (x, y) = ((index % FRAME_WIDTH) as f32, (index / FRAME_WIDTH) as f32);
            let old = found.unwrap_or(Rect {
                left: x,
                top: y,
                right: x + 1.0,
                bottom: y + 1.0,
            });
            found = Some(Rect {
                left: old.left.min(x),
                top: old.top.min(y),
                right: old.right.max(x + 1.0),
                bottom: old.bottom.max(y + 1.0),
            });
        }
    }
    found
}

/// Mean difference of all channels.
fn difference(a: &[u8], b: &[u8]) -> f64 {
    let sum: u64 = a
        .iter()
        .zip(b)
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    sum as f64 / a.len() as f64
}

#[test]
fn a_picture_of_the_frame_size_is_copied_exactly() {
    let Some((mut compositor, _)) = open("a_picture_of_the_frame_size_is_copied_exactly") else {
        return;
    };
    // Every value of every channel next to very different ones.
    let source = image(FRAME, |x, y| [x as u8, y as u8, (x * 7 + y * 13) as u8]);
    assert!(frame(&mut compositor, Some(picture(&source, FRAME)), &[]) == source);

    // Texts change nothing next to them.
    let boxed = Text {
        style: TextStyle::Plain,
        boxed: true,
        ..text("Yazı")
    };
    let with_text = frame(&mut compositor, Some(picture(&source, FRAME)), &[boxed]);
    let bounds = compositor.text_bounds(&boxed).unwrap();
    assert_eq!(changed(&source, &with_text), Some(bounds));

    let black = image(FRAME, |_, _| [0; 3]);
    assert!(frame(&mut compositor, None, &[]) == black);
}

#[test]
fn wide_and_high_pictures_are_cropped_around_their_center() {
    let Some((mut compositor, _)) = open("wide_and_high_pictures_are_cropped") else {
        return;
    };
    // The frame shows 1080 of 3000 columns and nothing is resized.
    let size = [3000, 1920];
    let wide = image(size, |x, y| [(x / 12) as u8, (y / 8) as u8, x as u8]);
    let source = |x: u32, y: u32| {
        let start = ((y * size[0] + x) * 4) as usize;
        <[u8; 3]>::try_from(&wide[start..start + 3]).unwrap()
    };
    for (center, left) in [(0.5, 960), (0.0, 0), (-4.0, 0), (1.0, 1920), (0.4, 660)] {
        let picture = Picture {
            center: [center, 0.9],
            ..picture(&wide, size)
        };
        let pixels = frame(&mut compositor, Some(picture), &[]);
        for (x, y) in [(0, 0), (1079, 0), (540, 960), (0, 1919), (1079, 1919)] {
            assert_eq!(
                at(&pixels, x, y),
                source(left + x, y),
                "{center}: ({x}, {y})"
            );
        }
    }

    // Four colored quarters: each corner fills the frame when it is enlarged.
    let quarters = |x: u32, y: u32, [w, h]: [u32; 2]| match (x < w / 2, y < h / 2) {
        (true, true) => [200, 0, 0],
        (false, true) => [0, 200, 0],
        (true, false) => [0, 0, 200],
        (false, false) => [200, 200, 0],
    };
    for size in [[270, 480], [540, 960], [3840, 2160], [400, 3000]] {
        let pixels = image(size, |x, y| quarters(x, y, size));
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let picture = Picture {
                center: [x, y],
                zoom: 4.0,
                ..picture(&pixels, size)
            };
            let color = quarters(
                (x * size[0] as f32) as u32,
                (y * size[1] as f32) as u32,
                size,
            );
            let result = frame(&mut compositor, Some(picture), &[]);
            assert!(
                result.chunks(4).all(|pixel| pixel[..3] == color),
                "{size:?} ({x}, {y})"
            );
        }
    }
}

#[test]
fn shrinking_averages_and_never_flickers() {
    let Some((mut compositor, _)) = open("shrinking_averages_and_never_flickers") else {
        return;
    };
    // Lines of single pixels turn into the gray with half the light of white.
    let size = [2160, 3840];
    for direction in 0..3 {
        let lines = image(size, |x, y| {
            let odd = [x, y, x + y][direction] % 2 == 1;
            if odd { [255; 3] } else { [0; 3] }
        });
        let result = frame(&mut compositor, Some(picture(&lines, size)), &[]);
        for (x, y) in [(300, 300), (301, 300), (540, 961), (900, 1700)] {
            assert!(
                at(&result, x, y)[0].abs_diff(188) <= 3,
                "{direction}: {:?}",
                at(&result, x, y)
            );
        }
    }

    // A thin line keeps its light wherever it lies, so nothing flickers when it moves.
    let size = [3240, 5760];
    let mut lights = Vec::new();
    for shift in 0..6 {
        let line = image(
            size,
            |x, _| if x == 1500 + shift { [255; 3] } else { [0; 3] },
        );
        let result = frame(&mut compositor, Some(picture(&line, size)), &[]);
        let row = (490..512).map(|x| {
            let value = f64::from(at(&result, x, 960)[0]) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        });
        lights.push(row.sum::<f64>());
    }
    for light in &lights {
        assert!((light - 1.0 / 3.0).abs() < 0.06, "{lights:?}");
    }
}

#[test]
fn enlarging_is_smooth_and_keeps_plain_areas() {
    let Some((mut compositor, gpu)) = open("enlarging_is_smooth_and_keeps_plain_areas") else {
        return;
    };
    let size = [270, 480];
    let gray = image(size, |_, _| [77, 140, 201]);
    let result = frame(&mut compositor, Some(picture(&gray, size)), &[]);
    assert!(result.chunks(4).all(|pixel| pixel == [77, 140, 201, 255]));

    // A ramp stays a ramp without steps of four pixels.
    let ramp = image(size, |x, _| [(x * 255 / 269) as u8; 3]);
    let result = frame(&mut compositor, Some(picture(&ramp, size)), &[]);
    let row: Vec<u8> = (0..FRAME_WIDTH).map(|x| at(&result, x, 960)[0]).collect();
    assert!(
        row.windows(2)
            .all(|pair| pair[1] >= pair[0] && pair[1] - pair[0] <= 2)
    );

    // Hardly any difference between a picture as it is and one a little larger.
    let (snapshot, effects) = samples::burst(3, 300, 18.0);
    let mut renderer = FrameRenderer::new(gpu.device, gpu.queue).unwrap();
    renderer.render(&snapshot, &effects, Look::Normal);
    let game = renderer.read_rgba().unwrap();
    let nearly = Picture {
        zoom: 1.0005,
        ..picture(&game, FRAME)
    };
    let result = frame(&mut compositor, Some(nearly), &[]);
    assert!(
        difference(&game, &result) < 1.0,
        "{}",
        difference(&game, &result)
    );
}

#[test]
fn a_frame_on_the_graphics_device_is_a_picture_too() {
    let Some((mut compositor, gpu)) = open("a_frame_on_the_graphics_device_is_a_picture_too")
    else {
        return;
    };
    let mut renderer = FrameRenderer::new(gpu.device, gpu.queue).unwrap();
    let mut reader = FrameReader::new(&compositor);
    let mut expected = Vec::new();
    let mut received = Vec::new();
    for number in 1..6 {
        renderer.render(
            &samples::arena(number * 30, 18.0, 6),
            &Effects::new(1),
            Look::Neon,
        );
        let game = Picture {
            image: Image::Frame(&renderer),
            center: [0.5; 2],
            zoom: 1.0,
        };
        assert!(frame(&mut compositor, Some(game), &[]) == renderer.read_rgba().unwrap());

        let label = number.to_string();
        let (texts, zoomed) = ([text(&label)], Picture { zoom: 1.7, ..game });
        let on_device = frame(&mut compositor, Some(zoomed), &texts);
        received.extend(reader.push(&compositor).unwrap().map(<[u8]>::to_vec));
        let copy = renderer.read_rgba().unwrap();
        let copied = Picture {
            zoom: 1.7,
            ..picture(&copy, FRAME)
        };
        assert!(frame(&mut compositor, Some(copied), &texts) == on_device);
        expected.push(on_device);
    }
    while let Some(pixels) = reader.pop().unwrap() {
        received.push(pixels.to_vec());
    }
    assert!(received == expected);
}

#[test]
fn impossible_pictures_are_errors_and_change_nothing() {
    let Some((mut compositor, gpu)) = open("impossible_pictures_are_errors") else {
        return;
    };
    let before = frame(&mut compositor, None, &[text("Önce")]);
    let limit = gpu.device.limits().max_texture_dimension_2d;
    let long = vec![9; (limit as usize + 1) * 4];
    for (pixels, size) in [
        (&long[..], [limit + 1, 1]),
        (&long, [1, limit + 1]),
        (&[], [0, 0]),
        (&[], [u32::MAX, u32::MAX]),
        (&long[..15], [2, 2]),
        (&long[..17], [2, 2]),
    ] {
        let error = compositor
            .render(Some(picture(pixels, size)), &[])
            .unwrap_err();
        println!("{error}");
        assert!(compositor.read_rgba().unwrap() == before);
    }
    // The longest one that is allowed, and the smallest.
    let ends = |x: u32, _| {
        if x < limit / 2 {
            [255, 0, 0]
        } else {
            [0, 0, 255]
        }
    };
    let longest = image([limit, 1], ends);
    let left = Picture {
        center: [0.0; 2],
        ..picture(&longest, [limit, 1])
    };
    let result = frame(&mut compositor, Some(left), &[]);
    assert_eq!(at(&result, 1079, 5), [255, 0, 0]);
    let dot = [12, 34, 56, 255];
    let result = frame(&mut compositor, Some(picture(&dot, [1, 1])), &[]);
    assert!(result.chunks(4).all(|pixel| pixel == dot));
}

#[test]
fn every_style_is_readable_on_light_and_dark() {
    let Some((mut compositor, _)) = open("every_style_is_readable_on_light_and_dark") else {
        return;
    };
    let content = "ĞÜŞİÖÇ ğüşıöç";
    let luminance = |[r, g, b]: [u8; 3]| {
        let linear = |value: u8| (f32::from(value) / 255.0).powf(2.2);
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    };
    let contrast = |a: f32, b: f32| (a.max(b) + 0.05) / (a.min(b) + 0.05);
    let mut frames: Vec<Vec<u8>> = Vec::new();
    for background in [[245; 3], [12, 14, 20]] {
        let source = image(FRAME, |_, _| background);
        for (style, boxed) in LOOKS {
            let text = Text {
                style,
                boxed,
                ..text(content)
            };
            let result = frame(&mut compositor, Some(picture(&source, FRAME)), &[text]);
            let bounds = compositor.text_bounds(&text).unwrap();
            // Nothing sharp outside of the bounds, only soft light and shadow.
            let changed = changed(&source, &result).unwrap();
            assert!(changed.left <= bounds.left + 2.0 && changed.right >= bounds.right - 2.0);
            assert!(changed.top <= bounds.top + 2.0 && changed.bottom >= bounds.bottom - 2.0);

            // The letters against the darkest pixels that touch them.
            let row = (bounds.left as u32..bounds.right as u32).map(|x| at(&result, x, 960));
            let (mut light, mut dark) = (0.0_f32, 1.0_f32);
            for value in row.map(luminance) {
                light = light.max(value);
                dark = dark.min(value);
            }
            let least = match (style, background[0] > 100 && !boxed) {
                (TextStyle::Plain, true) => 1.5,
                (TextStyle::Neon, true) => 3.0,
                _ => 4.5,
            };
            let actual = contrast(light, dark);
            assert!(
                actual >= least,
                "{style:?} {boxed} on {background:?}: {actual}"
            );
            assert!(!frames.contains(&result));
            frames.push(result);
        }
    }
}

#[test]
fn texts_come_and_go_by_their_frame_number() {
    let Some((mut compositor, _)) = open("texts_come_and_go_by_their_frame_number") else {
        return;
    };
    let background = image(FRAME, |_, _| [60, 80, 110]);
    let source = picture(&background, FRAME);
    for (style, boxed) in [
        (TextStyle::Neon, false),
        (TextStyle::Neon, true),
        (TextStyle::Plain, true),
    ] {
        let still = text("Hazır mısın?");
        let still = Text {
            style,
            boxed,
            ..still
        };
        let at_rest = frame(&mut compositor, Some(source), &[still]);
        let bounds = compositor.text_bounds(&still).unwrap();
        for kind in [
            AnimationKind::Fade,
            AnimationKind::Slide,
            AnimationKind::Pop,
        ] {
            let animation = Animation { kind, frames: 12 };
            let mut at_frame = |frame_number| {
                let text = Text {
                    enter: animation,
                    exit: animation,
                    frame: frame_number,
                    ..still
                };
                assert_eq!(compositor.text_bounds(&text), Some(bounds));
                frame(&mut compositor, Some(source), &[text])
            };
            let whole = difference(&background, &at_rest);
            let shown = |pixels: &[u8]| difference(&background, pixels) / whole;
            let (first, early, last) = (at_frame(0), at_frame(3), at_frame(59));
            assert!(
                (0.01..0.6).contains(&shown(&first)),
                "{kind:?} {}",
                shown(&first)
            );
            assert!(shown(&early) > shown(&first), "{kind:?}");
            assert!(
                (0.001..0.1).contains(&shown(&last)),
                "{kind:?} {}",
                shown(&last)
            );
            assert!(at_frame(12) == at_rest && at_frame(47) == at_rest);
            assert!(at_frame(11) != at_rest && at_frame(48) != at_rest);
            assert!(at_frame(60) == background);

            // A moving text looks like the resting one as it arrives.
            assert!(difference(&at_frame(11), &at_rest) < 0.4, "{kind:?}");
            let box_of = |pixels: &[u8]| changed(&background, pixels).unwrap();
            match kind {
                AnimationKind::Slide => assert!(box_of(&first).top > box_of(&at_rest).top + 20.0),
                AnimationKind::Pop => assert!(box_of(&first).left > box_of(&at_rest).left + 20.0),
                _ => {}
            }
        }
    }
}

#[test]
fn equal_input_gives_equal_pixels_whatever_came_before() {
    let Some((mut compositor, _)) = open("equal_input_gives_equal_pixels_whatever_came_before")
    else {
        return;
    };
    let source = image([1920, 1080], |x, y| [x as u8, y as u8, 99]);
    let source = picture(&source, [1920, 1080]);
    let pop = Animation {
        kind: AnimationKind::Pop,
        frames: 20,
    };
    let texts = [
        text("Alttaki yazı"),
        Text {
            center: [560.0, 1000.0],
            style: TextStyle::Plain,
            boxed: true,
            enter: pop,
            frame: 6,
            ..text("Ortadaki")
        },
        Text {
            center: [600.0, 1040.0],
            style: TextStyle::Neon,
            ..text("Üstteki")
        },
    ];
    let first = frame(&mut compositor, Some(source), &texts);
    assert!(frame(&mut compositor, Some(source), &texts) == first);

    // Hundreds of large letters: more than the glyph texture holds, even within one frame.
    let letters = "ABCÇDEFGĞHIİJKLMNOÖPRSŞTUÜVYZabcçdefgğhıijklmnoöprsştuüvyz0123456789";
    let many: Vec<Text> = (0..5)
        .map(|index| Text {
            size: 100.0 + 7.0 * index as f32,
            style: LOOKS[index].0,
            boxed: LOOKS[index].1,
            ..text(letters)
        })
        .collect();
    let crowded = frame(&mut compositor, Some(source), &many);
    assert!(frame(&mut compositor, Some(source), &many) == crowded);
    assert!(frame(&mut compositor, Some(source), &texts) == first);

    let Some((mut other, _)) = open("equal_input_gives_equal_pixels_whatever_came_before") else {
        return;
    };
    assert!(frame(&mut other, Some(source), &many) == crowded);
    assert!(frame(&mut other, Some(source), &texts) == first);

    // Every text of the crowded frame is complete: alone, the last one has the same letters.
    let on_black = |compositor: &mut Compositor, texts: &[Text]| frame(compositor, None, texts);
    let alone = on_black(&mut other, &many[4..]);
    let Some((mut fresh, _)) = open("equal_input_gives_equal_pixels_whatever_came_before") else {
        return;
    };
    assert!(on_black(&mut fresh, &many[4..]) == alone);
}

#[test]
fn huge_letters_that_do_not_fit_at_once_are_all_drawn() {
    let Some((mut compositor, _)) = open("huge_letters_that_do_not_fit_at_once_are_all_drawn")
    else {
        return;
    };
    let huge = |content, y| Text {
        size: 400.0,
        style: TextStyle::Neon,
        center: [540.0, y],
        ..text(content)
    };
    let texts = [huge("AB\nCD", 600.0), huge("EFG", 1500.0)];
    let together = frame(&mut compositor, None, &texts);
    for text in texts {
        let bounds = compositor.text_bounds(&text).unwrap();
        // Each third of each line holds bright letters.
        let columns = (bounds.right - bounds.left) / 2.0;
        for column in 0..2 {
            let from = (bounds.left + column as f32 * columns) as u32;
            let bright = (bounds.top as u32..bounds.bottom as u32)
                .flat_map(|y| (from..from + columns as u32).map(move |x| (x, y)))
                .filter(|&(x, y)| at(&together, x, y)[0] > 240)
                .count();
            assert!(bright > 10_000, "{}: {bright}", text.text);
        }
    }
    assert!(frame(&mut compositor, None, &texts) == together);
}

#[test]
fn odd_texts_and_numbers_never_panic() {
    let Some((mut compositor, gpu)) = open("odd_texts_and_numbers_never_panic") else {
        return;
    };
    let black = frame(&mut compositor, None, &[]);
    for content in ["", "\n\n", "   ", "🎱🎉👨‍👩‍👧", "\u{0}\u{7}\u{200B}"] {
        assert!(frame(&mut compositor, None, &[text(content)]) == black);
        assert_eq!(compositor.text_bounds(&text(content)), None);
    }
    let long = "Çok uzun bir yazı ".repeat(2000);
    let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0, 1e30];
    let slide = Animation {
        kind: AnimationKind::Slide,
        frames: u32::MAX,
    };
    for value in bad {
        let picture = Picture {
            center: [value; 2],
            zoom: value,
            ..picture(&black, FRAME)
        };
        let texts = [
            text(&long),
            Text {
                size: value,
                ..text("Merhaba 🎱")
            },
            Text {
                center: [value; 2],
                enter: slide,
                exit: slide,
                frame: 3,
                ..text("Dünya")
            },
            Text {
                length: 0,
                ..text("hiç")
            },
        ];
        let result = frame(&mut compositor, Some(picture), &texts);
        assert!(result != black, "{value}");
        for text in &texts {
            if let Some(bounds) = compositor.text_bounds(text) {
                assert!(bounds.left >= 0.0 && bounds.right <= FRAME_WIDTH as f32);
                assert!(bounds.top >= 0.0 && bounds.bottom <= FRAME_HEIGHT as f32);
            }
        }
    }
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
}
