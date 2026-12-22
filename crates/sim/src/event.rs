/// Something that happened in one physics step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimEvent {
    /// Number of physics steps done, including the one that caused the event.
    pub tick: u64,
    /// What happened.
    pub kind: EventKind,
    /// Where it happened, in video pixels.
    pub position: [f32; 2],
    /// Strength, 0.0..=1.0.
    pub intensity: f32,
    /// Number the counter shows after the event.
    pub count: u32,
}

/// What happened. New games may add kinds, so other crates need a `_` arm that ignores them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EventKind {
    /// A ball hit the outer circle.
    WallHit,
    /// A ball hit a blade or the hub.
    BladeHit,
    /// Two balls hit each other.
    BallHit,
    /// One ball was added.
    Spawn,
    /// A ball was caught between two arms and is about to become three.
    Squeeze,
    /// The counter reached this round number.
    Milestone(u32),
    /// The goal was reached. A [`Finale`](Self::Finale) follows in the same step.
    Goal,
    /// The finale started, with or without the goal.
    Finale,
    /// The balls burst outwards, [`FINALE_BURST_AT`](crate::FINALE_BURST_AT) into the finale. Does
    /// not happen in a calm finale, see [`Finale::bursts`](crate::Finale::bursts).
    Burst,
}

/// An event together with its place in the video.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimedEvent {
    /// Seconds since the start of the video. Slow motion is already accounted for.
    pub video_time: f64,
    /// The event itself.
    pub event: SimEvent,
}
