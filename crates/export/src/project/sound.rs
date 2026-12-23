use sekans_audio::{Frame, Player, SAMPLE_RATE};
use sekans_config::ProjectConfig;
use sekans_sim::{EventKind, FRAMES_PER_SECOND, TimedEvent};

use crate::draw::{check, simulation};
use crate::media::{SAMPLES_PER_FRAME, SoundSource};
use crate::{CancelToken, ExportError};

/// The sound of a part of a game: from source frame `from` on, `frames` frames of the timeline,
/// with exactly [`SAMPLES_PER_FRAME`] samples for each. Behind the end of the game it is silent.
///
/// At another speed (in percent) the events move to their new times and are played again, so the
/// pitch stays. At 100 it is the same part of the sound that
/// [`export_video`](crate::export_video) makes, sample by sample.
pub fn simulation_sound(
    config: &ProjectConfig,
    from: u32,
    frames: u64,
    speed: u32,
    cancel: &CancelToken,
) -> Result<Vec<Frame>, ExportError> {
    /// The end of the game is heard from 0.4 s before it.
    const MARGIN: u64 = FRAMES_PER_SECOND as u64;
    check_speed(speed)?;
    let end = u64::from(from) + (frames * u64::from(speed)).div_ceil(100) + MARGIN;
    let mut simulation = simulation(config)?;
    let mut events = Vec::new();
    while !simulation.is_finished() && simulation.frame() < end {
        check(cancel)?;
        simulation.advance_frame(&mut events);
    }
    let duration = simulation.is_finished().then(|| simulation.video_time());
    play(config, &events, duration, (from, frames, speed), cancel)
}

fn check_speed(speed: u32) -> Result<(), ExportError> {
    if SoundSource::SPEEDS.contains(&speed) {
        Ok(())
    } else {
        Err(ExportError::Speed(speed))
    }
}

/// Plays the events of a game. `duration` is its length in seconds, if it ends near the part.
fn play(
    config: &ProjectConfig,
    events: &[TimedEvent],
    duration: Option<f64>,
    (from, frames, speed): (u32, u64, u32),
    cancel: &CancelToken,
) -> Result<Vec<Frame>, ExportError> {
    let stretched = |seconds: f64| {
        if speed == 100 {
            seconds
        } else {
            seconds * 100.0 / f64::from(speed)
        }
    };
    let player = || {
        let mut player = Player::new(&config.sound);
        if let Some(duration) = duration {
            player.end_at(stretched(duration));
        }
        player
    };
    // The finale ends all sound after its normal length, in slow motion even before the burst. So
    // the burst gets a player of its own there.
    let apart = |event: &TimedEvent| speed < 100 && event.event.kind == EventKind::Burst;
    let mut players = vec![(player(), false)];
    if events.iter().any(apart) {
        players.push((player(), true));
    }

    let per_frame = SAMPLES_PER_FRAME as u64;
    let skipped = (u64::from(from) * per_frame * 100).div_ceil(u64::from(speed));
    let first = skipped + Player::LATENCY as u64;
    let mut sound = Vec::with_capacity((frames * per_frame) as usize);
    let mut events = events.iter().peekable();
    for n in 0..first + frames * per_frame {
        if n % 4096 == 0 {
            check(cancel)?;
        }
        while let Some(event) = events.next_if(|event| {
            let time = stretched(event.video_time) * f64::from(SAMPLE_RATE);
            time.round() as u64 <= n
        }) {
            let moved = TimedEvent {
                video_time: stretched(event.video_time),
                ..*event
            };
            let goal = event.event.kind == EventKind::Goal;
            for (player, burst_only) in &mut players {
                if goal || apart(event) == *burst_only {
                    player.push(&moved);
                }
            }
        }
        let mut sample = [0.0; 2];
        for (player, _) in &mut players {
            let [left, right] = player.next_frame();
            sample = [sample[0] + left, sample[1] + right];
        }
        if n >= first {
            sound.push(sample);
        }
    }
    Ok(sound)
}

#[cfg(test)]
pub(super) mod tests {
    use sekans_audio::{Score, mix};
    use sekans_config::{
        ArmConfig, BallMultiplierConfig, BurstCondition, GameConfig, SpawnRule, styles,
    };

    use super::*;
    use crate::draw::rehearse;

    /// Bursts after a few seconds.
    pub fn config() -> ProjectConfig {
        ProjectConfig {
            seed: 5,
            mode: GameConfig::BallMultiplier(BallMultiplierConfig {
                goal: 12,
                max_balls: 12,
                spawn_rule: SpawnRule::PlusThree,
                ball_cooldown: 0.25,
                burst_condition: BurstCondition::GoalReached,
                ball_radius: 20.0,
                arms: ArmConfig::new(styles::ALL[0], 20.0),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn part(from: u32, frames: u64, speed: u32) -> Vec<Frame> {
        let sound = simulation_sound(&config(), from, frames, speed, &CancelToken::new()).unwrap();
        assert_eq!(sound.len() as u64, frames * 800);
        sound
    }

    #[test]
    fn at_normal_speed_it_is_the_sound_of_the_video() {
        let run = rehearse(&config(), &CancelToken::new(), |_| {}).unwrap();
        let score = Score::from_events(&run.events, run.duration);
        let whole = mix(&config().sound, &score).unwrap();
        assert!(part(0, run.frames, 100) == whole);
        for from in [1, 77, run.frames - 50] {
            let frames = 60.min(run.frames - from);
            let first = from as usize * 800;
            let wanted = &whole[first..first + frames as usize * 800];
            assert!(part(from as u32, frames, 100) == wanted, "{from}");
        }
        // Also when the part goes beyond the end.
        let last = part(run.frames as u32 - 1, 3, 100);
        assert!(last[..800] == whole[whole.len() - 800..]);
        assert!(last[1600..].iter().all(|sample| *sample == [0.0; 2]));
    }

    #[test]
    fn events_are_heard_at_their_new_times() {
        let run = rehearse(&config(), &CancelToken::new(), |_| {}).unwrap();
        let first = run
            .events
            .iter()
            .find(|e| e.event.intensity > 0.05)
            .unwrap();
        let burst = run.events.iter().find(|e| e.event.kind == EventKind::Burst);
        let burst = burst.unwrap().video_time;
        for speed in [25, 50, 150, 400] {
            let factor = 100.0 / f64::from(speed);
            let from = 10;
            let frames = ((run.frames - 10) as f64 * factor).ceil() as u64;
            let sound = part(from, frames, speed);
            let at = |time: f64| ((time - f64::from(from) / 60.0) * factor * 48_000.0) as usize;
            let onset = sound.iter().position(|s| s[0].abs() > 2e-3).unwrap();
            let late = onset as i64 - at(first.video_time) as i64;
            assert!((-48..400).contains(&late), "%{speed}: {late}");

            let level = |from: usize| {
                let part = &sound[from..from + 2400];
                part.iter().map(|s| s[0].abs()).fold(0.0, f32::max)
            };
            let burst = at(burst);
            assert!(level(burst) > 0.05, "%{speed}: {}", level(burst));
            // At 400 the chord of the finale still rings loudly.
            let louder = level(burst) > level(burst - 2600);
            assert!(speed == 400 || louder, "%{speed}");
        }
    }

    #[test]
    fn a_wrong_speed_and_a_cancelled_token_are_errors() {
        let cancel = CancelToken::new();
        let wrong = simulation_sound(&config(), 0, 10, 0, &cancel);
        assert!(matches!(wrong, Err(ExportError::Speed(0))));
        cancel.cancel();
        let cancelled = simulation_sound(&config(), 0, 10, 100, &cancel);
        assert!(matches!(cancelled, Err(ExportError::Cancelled)));
    }
}
