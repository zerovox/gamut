//! The monitors on Windows: not asked anything yet, so every one is taken to
//! be in SDR mode, as where a compositor says nothing.

use winit::monitor::MonitorHandle;

use super::Monitors;

pub fn key_of(monitor: &MonitorHandle) -> Option<String> {
    monitor.name()
}

pub fn reserved(_monitor: &MonitorHandle) -> [f64; 4] {
    [0.0; 4]
}

pub fn watch(_notify: impl Fn() + Send + 'static) -> Option<Monitors> {
    None
}
