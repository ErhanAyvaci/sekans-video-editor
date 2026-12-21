/// Character of the notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timbre {
    /// Wooden bar with a soft mallet: warm and short.
    Marimba,
    /// Glass bell: bright, shimmering, long.
    Glass,
    /// Soft synthesizer pluck: wide and electronic.
    NeonPluck,
    /// Metal tongue on a wooden box: round and intimate.
    Kalimba,
}

impl Timbre {
    pub const ALL: [Self; 4] = [Self::Marimba, Self::Glass, Self::NeonPluck, Self::Kalimba];
}

/// One vibration mode of the sounding body.
pub(crate) struct Partial {
    /// Frequency relative to the note.
    pub ratio: f32,
    pub level: f32,
    /// Seconds until the partial has fallen by 60 dB, for a C4 note.
    pub t60: f32,
}

/// Everything that distinguishes one timbre from another.
pub(crate) struct Recipe {
    pub partials: &'static [Partial],
    /// Length of the fade-in in seconds.
    pub attack: f32,
    /// Level, decay time in seconds and cut-off frequency of the strike noise.
    pub noise: (f32, f32, f32),
    /// Frequency difference between left and right in cents; gives width and slow beating.
    pub detune: f32,
    /// Share of the sound that goes to the reverb.
    pub reverb: f32,
    /// Matches the loudness of the timbres to each other.
    pub gain: f32,
}

const fn partial(ratio: f32, level: f32, t60: f32) -> Partial {
    Partial { ratio, level, t60 }
}

impl Timbre {
    pub(crate) fn recipe(self) -> &'static Recipe {
        match self {
            Self::Marimba => &MARIMBA,
            Self::Glass => &GLASS,
            Self::NeonPluck => &NEON_PLUCK,
            Self::Kalimba => &KALIMBA,
        }
    }
}

// Marimba bars are carved so that the second mode is two octaves up.
static MARIMBA: Recipe = Recipe {
    partials: &[
        partial(1.0, 1.0, 1.1),
        partial(3.98, 0.26, 0.32),
        partial(9.6, 0.09, 0.11),
        partial(16.9, 0.03, 0.05),
    ],
    attack: 0.002,
    noise: (0.30, 0.018, 1400.0),
    detune: 1.5,
    reverb: 0.16,
    gain: 0.64,
};

// Modes of a small free glass bar; the weak 2.0 keeps the pitch clear.
static GLASS: Recipe = Recipe {
    partials: &[
        partial(1.0, 1.0, 2.2),
        partial(2.003, 0.16, 1.4),
        partial(2.756, 0.30, 1.1),
        partial(5.404, 0.14, 0.55),
        partial(8.933, 0.05, 0.25),
    ],
    attack: 0.0025,
    noise: (0.07, 0.010, 4500.0),
    detune: 4.0,
    reverb: 0.26,
    gain: 0.44,
};

// A slightly stiff string. High partials fade first, like a closing filter.
static NEON_PLUCK: Recipe = Recipe {
    partials: &[
        partial(0.5, 0.20, 0.7),
        partial(1.0, 1.0, 0.95),
        partial(2.004, 0.50, 0.60),
        partial(3.012, 0.32, 0.42),
        partial(4.028, 0.20, 0.30),
        partial(5.055, 0.13, 0.22),
        partial(6.095, 0.08, 0.17),
        partial(7.150, 0.05, 0.13),
    ],
    attack: 0.004,
    noise: (0.05, 0.012, 3000.0),
    detune: 9.0,
    reverb: 0.24,
    gain: 0.64,
};

static KALIMBA: Recipe = Recipe {
    partials: &[
        partial(1.0, 1.0, 1.5),
        partial(2.01, 0.10, 0.6),
        partial(5.92, 0.13, 0.20),
        partial(10.6, 0.04, 0.09),
    ],
    attack: 0.003,
    noise: (0.22, 0.012, 900.0),
    detune: 2.5,
    reverb: 0.18,
    gain: 0.56,
};
