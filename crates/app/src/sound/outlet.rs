//! The connection of the interface to the speakers, whatever plays there.

use std::time::Instant;

use super::{
    device::{Device, Report, SystemSpeakers},
    engine::{Link, Voice},
};

pub struct Outlet<V: Voice> {
    /// `None` when it has to be silent, or when not even the thread could be started.
    device: Option<Device<V>>,
    link: Option<Link<V>>,
    is_missing: bool,
    /// What the device was told last.
    is_wanted: bool,
}

impl<V: Voice> Outlet<V> {
    /// `epoch` is the start of the clock for all times. `wake` is called when speakers appear or
    /// disappear.
    pub fn start(is_muted: bool, epoch: Instant, wake: impl Fn() + Send + 'static) -> Self {
        let start = || Device::start(SystemSpeakers { epoch }, wake).ok();
        let device = if is_muted { None } else { start() };
        Self {
            is_missing: device.is_none(),
            ..Self::with(device)
        }
    }

    pub fn with(device: Option<Device<V>>) -> Self {
        Self {
            device,
            link: None,
            is_missing: false,
            is_wanted: false,
        }
    }

    /// Whether nothing will ever be heard.
    pub fn is_closed(&self) -> bool {
        self.device.is_none()
    }

    /// Whether there is nothing to hear it with.
    pub fn is_missing(&self) -> bool {
        self.is_missing
    }

    #[cfg(test)]
    pub fn is_wanted(&self) -> bool {
        self.is_wanted
    }

    /// Opens the speakers, or releases them after a while.
    pub fn want(&mut self, is_wanted: bool) {
        if let Some(device) = &self.device
            && is_wanted != self.is_wanted
        {
            device.want(is_wanted);
            self.is_wanted = is_wanted;
        }
    }

    /// Takes in what happened to the speakers. `true` when nothing plays there any more.
    pub fn refresh(&mut self) -> bool {
        let mut is_changed = false;
        while let Some(report) = self.device.as_ref().and_then(Device::report) {
            is_changed = true;
            self.link = None;
            match report {
                Report::Connected(link) => {
                    self.link = Some(link);
                    self.is_missing = false;
                }
                Report::Closed => {}
                Report::Missing => self.is_missing = true,
            }
        }
        is_changed
    }

    pub fn link(&mut self) -> Option<&mut Link<V>> {
        self.link.as_mut()
    }

    pub fn disconnect(&mut self) {
        self.link = None;
    }
}
