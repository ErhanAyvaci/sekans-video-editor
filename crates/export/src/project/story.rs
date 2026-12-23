//! What a project tells beside its pictures: the lines of its script and its key frames.

use sekans_project::{Clip, Project, SoundKind};
use sekans_sim::FRAMES_PER_SECOND;

use super::export::{Games, game};
use crate::ScreenText;
use crate::script::{Line, write_script};

/// Frames per second.
const FPS: f64 = FRAMES_PER_SECOND as f64;

/// The content of the script file. `duration` is the length of the video in seconds.
pub(super) fn script(project: &Project, games: &Games, duration: f64) -> String {
    let mut lines: Vec<_> = captions(project, games)
        .into_iter()
        .map(|text| (Line::Shown, text))
        .collect();
    for line in project.script_lines() {
        let kind = if line.spoken {
            Line::Spoken
        } else {
            Line::Shown
        };
        let text = ScreenText {
            text: line.text.to_owned(),
            start: line.frames.start as f64 / FPS,
            end: line.frames.end as f64 / FPS,
        };
        lines.push((kind, text));
    }
    let has_voice = project
        .sound_spans()
        .any(|span| span.sound.kind == SoundKind::Voice && span.sound.volume > 0.0);
    let lines = lines.iter().map(|(kind, text)| (*kind, text));
    write_script(lines, has_voice, duration)
}

/// The texts inside the pictures of the games, at the times at which their clips show them.
fn captions(project: &Project, games: &Games) -> Vec<ScreenText> {
    let mut captions: Vec<ScreenText> = Vec::new();
    for (start, clip) in project.clip_starts() {
        for text in game(games, clip).map_or(&[][..], |game| &game.texts) {
            let from = moved(start, clip, text.start.max(f64::from(clip.start) / FPS));
            let to = moved(start, clip, text.end.min(f64::from(clip.end) / FPS));
            if from >= to {
                continue;
            }
            // A text that goes on after a cut stays one line. A fast clip may end within a frame.
            let old = captions
                .iter_mut()
                .find(|old| old.text == text.text && (old.end - from).abs() < 1.0 / FPS);
            if let Some(old) = old {
                old.end = to;
            } else {
                captions.push(ScreenText {
                    text: text.text.clone(),
                    start: from,
                    end: to,
                });
            }
        }
    }
    captions
}

/// Seconds at which the picture is encoded afresh: at every cut and where the games ask for it.
pub(super) fn keyframes(project: &Project, games: &Games) -> Vec<f64> {
    let mut times = Vec::new();
    for (start, clip) in project.clip_starts() {
        if start > 0 {
            // The first frame that is not earlier. Rounding must not make it the second one.
            times.push((start as f64 - 0.5) / FPS);
        }
        let shown = f64::from(clip.start) / FPS..f64::from(clip.end) / FPS;
        let burst = game(games, clip).map_or(&[][..], |game| &game.keyframes);
        let burst = burst.iter().filter(|time| shown.contains(*time));
        times.extend(burst.map(|time| moved(start, clip, *time)));
    }
    times.sort_by(f64::total_cmp);
    times
}

/// Turns seconds of a source into seconds of the video. `start` is the first frame of the clip.
fn moved(start: u64, clip: &Clip, seconds: f64) -> f64 {
    let speed = f64::from(clip.speed) / 100.0;
    start as f64 / FPS + (seconds - f64::from(clip.start) / FPS) / speed
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sekans_config::ProjectConfig;
    use sekans_project::{SoundLayer, Source, TextLayer};

    use super::*;
    use crate::draw::Rehearsal;

    fn text(text: &str, start: f64, end: f64) -> ScreenText {
        ScreenText {
            text: text.to_owned(),
            start,
            end,
        }
    }

    /// Ten seconds of a game whose result comes at 8 s.
    fn games(config: &Arc<ProjectConfig>) -> Games<'_> {
        let game = Rehearsal {
            events: Vec::new(),
            frames: 600,
            duration: 10.0,
            texts: vec![text("Başlık", 0.0, 10.0), text("Sonuç", 8.0, 10.0)],
            keyframes: vec![7.75, 8.4],
        };
        vec![(config, game)]
    }

    fn project(config: &Arc<ProjectConfig>) -> Project {
        let mut project = Project::new("");
        let game = Source::Simulation(Arc::clone(config));
        project.add_clip(0, game, 600).unwrap();
        project
    }

    #[test]
    fn the_texts_of_a_game_follow_its_clips() {
        let config = &Arc::new(ProjectConfig::default());
        let games = games(config);
        let mut project = project(config);
        // 2 s to 7 s, then 7 s to 9 s at half speed.
        project.trim_clip(1, 120, 540).unwrap();
        let second = project.split_clip(300).unwrap();
        project.set_clip_speed(second, 50).unwrap();
        assert_eq!(
            captions(&project, &games),
            [text("Başlık", 0.0, 9.0), text("Sonuç", 7.0, 9.0)]
        );
        project.trim_clip(1, 120, 300).unwrap();
        project.remove_clip(second).unwrap();
        assert_eq!(captions(&project, &games), [text("Başlık", 0.0, 3.0)]);

        let mut voice = SoundLayer::new(SoundKind::Voice, "a.wav", 60, 30);
        project.add_sound(voice.clone()).unwrap();
        let without = script(&project, &games, 3.0);
        assert!(without.ends_with("Konuşma: Metni girilmemiş\n"));
        voice.transcript = "Merhaba".to_owned();
        project.add_sound(voice).unwrap();
        project.add_text(TextLayer::new("Yazı", 60, 600)).unwrap();
        let expected = "\
Video süresi: 00:03.0
[00:00.0 - 00:03.0] (Ekran yazısı) Başlık
[00:00.5 - 00:01.5] Konuşma: Merhaba
[00:01.0 - 00:03.0] (Ekran yazısı) Yazı
";
        assert_eq!(script(&project, &games, 3.0), expected);
    }

    #[test]
    fn key_frames_lie_at_cuts_and_after_bursts() {
        let config = &Arc::new(ProjectConfig::default());
        let games = games(config);
        let mut project = project(config);
        assert_eq!(keyframes(&project, &games), [7.75, 8.4]);
        let second = project.split_clip(480).unwrap();
        project.set_clip_speed(second, 200).unwrap();
        let times = keyframes(&project, &games);
        assert_eq!(times.len(), 3);
        for (time, expected) in times.iter().zip([7.75, 479.5 / 60.0, 8.2]) {
            assert!((time - expected).abs() < 1e-9, "{times:?}");
        }
    }
}
