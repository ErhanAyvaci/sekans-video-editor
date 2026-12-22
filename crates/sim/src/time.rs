/// Frame rate of the video and of the preview.
pub const FRAMES_PER_SECOND: u32 = 60;

/// Second of the finale at which slow motion ends and the balls burst outwards, in video time like
/// [`Finale::elapsed`](crate::Finale::elapsed). Only if the finale
/// [bursts](crate::Finale::bursts).
pub const FINALE_BURST_AT: f32 = 1.0;

/// Second of the finale from which the result text is shown, in video time.
pub const FINALE_RESULT_AT: f32 = 1.5;

/// Length of the finale in seconds of video time. The video ends with it.
pub const FINALE_DURATION: f32 = 3.0;

/// How fast simulated time passes compared to video time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    /// Both pass equally fast.
    Normal,
    /// Simulated time passes at a quarter of the normal speed.
    SlowMotion,
}

/// Physics steps per simulated second.
///
/// Only rates that give a whole number of steps per video frame at every [`Speed`] exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepRate {
    /// 240 steps per second.
    Hz240,
    /// 480 steps per second.
    Hz480,
    /// 960 steps per second.
    Hz960,
    /// 1920 steps per second.
    Hz1920,
}

impl StepRate {
    /// All rates, slowest first.
    pub const ALL: [Self; 4] = [Self::Hz240, Self::Hz480, Self::Hz960, Self::Hz1920];

    /// Steps per simulated second.
    pub const fn hz(self) -> u32 {
        match self {
            Self::Hz240 => 240,
            Self::Hz480 => 480,
            Self::Hz960 => 960,
            Self::Hz1920 => 1920,
        }
    }

    /// Simulated seconds per step.
    pub const fn dt(self) -> f32 {
        1.0 / self.hz() as f32
    }

    /// Physics steps in one video frame.
    pub const fn steps_per_frame(self, speed: Speed) -> u32 {
        let normal = self.hz() / FRAMES_PER_SECOND;
        match speed {
            Speed::Normal => normal,
            Speed::SlowMotion => normal / 4,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rate_fits_the_frame_rate_without_remainder() {
        for rate in StepRate::ALL {
            let normal = rate.steps_per_frame(Speed::Normal);
            let slow = rate.steps_per_frame(Speed::SlowMotion);
            assert_eq!(normal * FRAMES_PER_SECOND, rate.hz());
            assert_eq!(slow * 4, normal);
            assert!(slow >= 1);
        }
    }

    #[test]
    fn the_finale_changes_on_whole_frames() {
        for second in [FINALE_BURST_AT, FINALE_RESULT_AT, FINALE_DURATION] {
            assert_eq!((second * FRAMES_PER_SECOND as f32).fract(), 0.0);
        }
    }
}
