//! Keeps Windows from falling asleep while videos are made. The screen may still turn off.

/// Tells the system only when something changes. Dropping it lets the computer sleep again.
pub struct Awake {
    is_on: bool,
    tell: Box<dyn FnMut(bool)>,
}

impl Awake {
    /// Windows remembers the wish of the thread that called, so it always has to be the same one.
    pub fn system() -> Self {
        Self::with(tell_system)
    }

    pub fn with(tell: impl FnMut(bool) + 'static) -> Self {
        Self {
            is_on: false,
            tell: Box::new(tell),
        }
    }

    pub fn keep(&mut self, is_on: bool) {
        if self.is_on != is_on {
            self.is_on = is_on;
            (self.tell)(is_on);
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        self.keep(false);
    }
}

#[cfg(windows)]
#[allow(unsafe_code, reason = "only Windows itself can be asked to stay awake")]
fn tell_system(is_on: bool) {
    use windows_sys::Win32::System::Power::{
        ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
    };
    let wish = if is_on {
        ES_CONTINUOUS | ES_SYSTEM_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    // SAFETY: takes flags and nothing else. If Windows refuses, the videos are made all the same.
    unsafe { SetThreadExecutionState(wish) };
}

#[cfg(not(windows))]
fn tell_system(_is_on: bool) {}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use super::*;

    #[test]
    fn the_system_only_hears_about_changes_and_is_released_at_the_end() {
        let told = Rc::new(RefCell::new(Vec::new()));
        let list = told.clone();
        let mut awake = Awake::with(move |is_on| list.borrow_mut().push(is_on));
        for is_on in [false, true, true, false, false, true] {
            awake.keep(is_on);
        }
        assert_eq!(*told.borrow(), [true, false, true]);
        drop(awake);
        assert_eq!(*told.borrow(), [true, false, true, false]);
    }
}
