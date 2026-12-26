//! The system's Reduce Transparency and Increase Contrast, read after the
//! first window is up, as `reduce_motion_probe` reads Reduce Motion, and
//! again each time a Quill window becomes active: the person may be coming
//! back from the system's settings. Each read takes a number, and an answer
//! older than the one in force is dropped. The helper programs (`defaults`, `gsettings`) can hang on a wedged settings
//! daemon, so the question runs on the background executor with a time
//! limit; until it answers, glass counts the system as asking for no
//! reduction. `QUILL_REDUCE_TRANSPARENCY=1` and `QUILL_INCREASE_CONTRAST=1`
//! override it for tests and demos.
#![deny(clippy::indexing_slicing)]

use gpui_kit::component::Root;
use gpui_kit::*;
use std::sync::Arc;

/// What the system asks of glass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SystemGlass {
    pub(crate) reduce_transparency: bool,
    pub(crate) increase_contrast: bool,
}

type Read = Arc<dyn Fn() -> SystemGlass + Send + Sync>;

/// The reads under way and the newest answer in force.
struct Probe {
    read: Read,
    /// The number of the latest read asked for.
    asked: u64,
    /// The number of the read whose answer is in force.
    answered: u64,
}

impl Global for Probe {}

/// Start the probe; its answers go through the funnel (`super::set_system`).
/// Call it before the first window opens.
pub(crate) fn start(cx: &mut App) {
    start_with(env_override(), Arc::new(read_system), cx);
}

fn start_with(overridden: SystemGlass, read: Read, cx: &mut App) {
    // An override stands in for the system: it is never read.
    if overridden != SystemGlass::default() {
        super::set_system(overridden, cx);
        return;
    }
    cx.set_global(Probe {
        read,
        asked: 0,
        answered: 0,
    });
    // Every Quill window has a `Root`.
    cx.observe_new(|_: &mut Root, window, cx| {
        let Some(window) = window else {
            return;
        };
        cx.observe_window_activation(window, |_, window, cx| {
            if window.is_window_active() {
                ask(cx);
            }
        })
        .detach();
    })
    .detach();
    ask(cx);
}

/// Read the system off the interface thread.
fn ask(cx: &mut App) {
    let Some((ticket, read)) = next_read(cx) else {
        return;
    };
    cx.spawn(async move |cx| {
        let answer = cx.background_executor().spawn(async move { read() }).await;
        cx.update(|cx| answered(ticket, answer, cx));
    })
    .detach();
}

fn next_read(cx: &mut App) -> Option<(u64, Read)> {
    if !cx.has_global::<Probe>() {
        return None;
    }
    let probe = cx.global_mut::<Probe>();
    probe.asked += 1;
    Some((probe.asked, probe.read.clone()))
}

fn answered(ticket: u64, answer: SystemGlass, cx: &mut App) {
    if !cx.has_global::<Probe>() || ticket <= cx.global::<Probe>().answered {
        return;
    }
    cx.global_mut::<Probe>().answered = ticket;
    super::set_system(answer, cx);
}

fn env_flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|value| value == "1" || value.eq_ignore_ascii_case("true"))
}

fn env_override() -> SystemGlass {
    SystemGlass {
        reduce_transparency: env_flag("QUILL_REDUCE_TRANSPARENCY"),
        increase_contrast: env_flag("QUILL_INCREASE_CONTRAST"),
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn helper_says(program: &str, args: &[&str], on: &str) -> bool {
    quill::child_timeout::stdout_within(program, args, quill::child_timeout::DESKTOP_QUERY_LIMIT)
        .is_some_and(|out| out.trim() == on)
}

fn read_system() -> SystemGlass {
    #[cfg(target_os = "macos")]
    {
        let key = |name: &str| {
            helper_says(
                "defaults",
                &["read", "com.apple.universalaccess", name],
                "1",
            )
        };
        SystemGlass {
            reduce_transparency: key("reduceTransparency"),
            increase_contrast: key("increaseContrast"),
        }
    }
    #[cfg(target_os = "linux")]
    {
        // Linux has no standard Reduce Transparency; GNOME's high contrast
        // stands for Increase Contrast.
        SystemGlass {
            reduce_transparency: false,
            increase_contrast: helper_says(
                "gsettings",
                &["get", "org.gnome.desktop.a11y.interface", "high-contrast"],
                "true",
            ),
        }
    }
    #[cfg(windows)]
    {
        // Settings > Personalization > Colors > Transparency effects, and
        // a high-contrast theme (the HCF_HIGHCONTRASTON bit of Flags).
        let transparency = quill::winreg::get_dword(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
            "EnableTransparency",
        )
        .ok()
        .flatten();
        let contrast_flags = quill::winreg::get_string(
            // A registry path, not interface text.
            concat!("Control Panel", "\\Accessibility\\HighContrast"),
            "Flags",
        )
        .ok()
        .flatten()
        .and_then(|flags| flags.trim().parse::<u32>().ok());
        SystemGlass {
            reduce_transparency: transparency == Some(0),
            increase_contrast: contrast_flags.is_some_and(|flags| flags & 1 != 0),
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        SystemGlass::default()
    }
}

#[cfg(test)]
#[path = "probe_tests.rs"]
mod tests;
