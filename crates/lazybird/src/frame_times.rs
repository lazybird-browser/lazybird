//! With `LAZYBIRD_FRAME_TIMES=1`, logs how long the copied frames of the pages take to reach the screen. Pages in a
//! remote layer have no copied frames, so on macOS this needs `LAZYBIRD_COPY_FRAMES=1` too.
//!
//! Each frame passes these stages, in this order:
//! - `copy`: the engine's thread copies the pixels out of the Compositor's memory.
//! - `wait`: the frame waits for the window to paint it.
//! - `paint`: GPUI makes a texture for the frame, and on Linux copies the pixels again for the upload.
//! - `draw`: GPUI paints the rest of the window, uploads the pixels, submits the window to the GPU and presents it. This
//!   can include a wait for the display, but not the GPU's own work.

use std::{
    collections::HashMap,
    fmt,
    sync::LazyLock,
    time::{Duration, Instant},
};

use gpui::App;
use parking_lot::Mutex;

use crate::engine::TabId;

const REPORT_INTERVAL: Duration = Duration::from_secs(5);
/// A page that shows no new frame for this long stands still. The time does not count toward the frame rate.
const PAUSE: Duration = Duration::from_millis(500);

static FRAME_TIMES: LazyLock<Option<Mutex<FrameTimes>>> = LazyLock::new(|| {
    std::env::var("LAZYBIRD_FRAME_TIMES")
        .is_ok_and(|value| !value.is_empty() && value != "0")
        .then(Mutex::default)
});

/// `None` when nobody measures the frames.
pub fn now() -> Option<Instant> {
    FRAME_TIMES.as_ref().map(|_| Instant::now())
}

/// Call this while the frame's slot is locked, so that the window cannot take the frame first.
pub fn copied(tab: TabId, width: u32, height: u32, copy_started: Option<Instant>) {
    if let (Some(times), Some(started)) = (&*FRAME_TIMES, copy_started) {
        times.lock().copied(
            tab,
            CopiedFrame {
                size: (width, height),
                started,
                finished: Instant::now(),
            },
        );
    }
}

/// The window paints the tab's newest frame from now on.
pub fn accepted_by_window(tab: TabId) {
    if let Some(times) = &*FRAME_TIMES {
        times.lock().accepted_by_window(tab);
    }
}

/// Call this right after the page's frame is painted. A window also paints a frame again, which does not count.
pub fn painted(tab: TabId, paint_started: Option<Instant>, cx: &App) {
    let (Some(times), Some(started)) = (&*FRAME_TIMES, paint_started) else {
        return;
    };
    let finished = Instant::now();
    let Some(frame) = times.lock().take_accepted(tab) else {
        return;
    };
    // GPUI paints, draws and presents a window in one go on this thread. So the task runs once all of it is done.
    cx.spawn(async move |_| {
        let report = times.lock().presented(PresentedFrame {
            copied: frame,
            paint_started: started,
            paint_finished: finished,
            presented: Instant::now(),
        });
        if let Some(report) = report {
            log::info!("{report}");
        }
    })
    .detach();
}

#[derive(Clone, Copy)]
struct CopiedFrame {
    size: (u32, u32),
    started: Instant,
    finished: Instant,
}

struct PresentedFrame {
    copied: CopiedFrame,
    paint_started: Instant,
    paint_finished: Instant,
    presented: Instant,
}

#[derive(Default)]
struct FrameTimes {
    waiting: HashMap<TabId, CopiedFrame>,
    accepted: HashMap<TabId, CopiedFrame>,
    presented: Vec<PresentedFrame>,
    /// The frames that a newer frame replaced before the window painted them.
    skipped: usize,
}

impl FrameTimes {
    fn copied(&mut self, tab: TabId, frame: CopiedFrame) {
        if self.waiting.insert(tab, frame).is_some() {
            self.skipped += 1;
        }
    }

    fn accepted_by_window(&mut self, tab: TabId) {
        if let Some(frame) = self.waiting.remove(&tab)
            && self.accepted.insert(tab, frame).is_some()
        {
            self.skipped += 1;
        }
    }

    fn take_accepted(&mut self, tab: TabId) -> Option<CopiedFrame> {
        self.accepted.remove(&tab)
    }

    /// Returns a report when the frames before this one make one.
    fn presented(&mut self, frame: PresentedFrame) -> Option<Report> {
        let ends_report = match (self.presented.first(), self.presented.last()) {
            (Some(first), Some(last)) => {
                frame.presented - last.presented >= PAUSE
                    || frame.presented - first.presented >= REPORT_INTERVAL
                    || frame.copied.size != last.copied.size
            }
            _ => false,
        };
        let report = ends_report.then(|| {
            Report::new(
                &std::mem::take(&mut self.presented),
                std::mem::take(&mut self.skipped),
            )
        });
        self.presented.push(frame);
        // A frame or two, as of a blinking cursor, say nothing about the frame rate.
        report.filter(|report| report.frames > 2)
    }
}

struct Report {
    size: (u32, u32),
    frames: usize,
    skipped: usize,
    duration: Duration,
    stages: [(&'static str, Spread); 5],
}

impl Report {
    /// `frames` must not be empty.
    fn new(frames: &[PresentedFrame], skipped: usize) -> Self {
        let spread = |time: fn(&PresentedFrame) -> Duration| {
            Spread::new(frames.iter().map(time).collect::<Vec<_>>())
        };
        Self {
            size: frames[0].copied.size,
            frames: frames.len(),
            skipped,
            duration: frames[frames.len() - 1].presented - frames[0].presented,
            stages: [
                (
                    "copy",
                    spread(|frame| frame.copied.finished - frame.copied.started),
                ),
                (
                    "wait",
                    spread(|frame| frame.paint_started - frame.copied.finished),
                ),
                (
                    "paint",
                    spread(|frame| frame.paint_finished - frame.paint_started),
                ),
                (
                    "draw",
                    spread(|frame| frame.presented - frame.paint_finished),
                ),
                (
                    "total",
                    spread(|frame| frame.presented - frame.copied.started),
                ),
            ],
        }
    }

    fn frames_per_second(&self) -> f64 {
        // The first frame only starts the clock.
        (self.frames - 1) as f64 / self.duration.as_secs_f64()
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Page frames of {}x{}: {:.1} a second for {:.1} s, {} skipped. Median/95%/longest in ms:",
            self.size.0,
            self.size.1,
            self.frames_per_second(),
            self.duration.as_secs_f64(),
            self.skipped
        )?;
        for (index, (stage, spread)) in self.stages.iter().enumerate() {
            let separator = if index == 0 { "" } else { "," };
            write!(f, "{separator} {stage} {spread}")?;
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq)]
struct Spread {
    median: Duration,
    percentile_95: Duration,
    longest: Duration,
}

impl Spread {
    /// `durations` must not be empty.
    fn new(mut durations: Vec<Duration>) -> Self {
        durations.sort_unstable();
        let at_percent = |percent: usize| durations[(durations.len() * percent).div_ceil(100) - 1];
        Self {
            median: at_percent(50),
            percentile_95: at_percent(95),
            longest: at_percent(100),
        }
    }
}

impl fmt::Display for Spread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let milliseconds = |duration: Duration| duration.as_secs_f64() * 1000.;
        write!(
            f,
            "{:.1}/{:.1}/{:.1}",
            milliseconds(self.median),
            milliseconds(self.percentile_95),
            milliseconds(self.longest)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAB: TabId = 1;

    fn milliseconds(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    fn copied_at(started: Instant) -> CopiedFrame {
        CopiedFrame {
            size: (800, 600),
            started,
            finished: started + milliseconds(1),
        }
    }

    /// A frame that takes 1 ms to copy, waits 2 ms, and takes 3 ms to paint and 4 ms to draw.
    fn presented_from(started: Instant) -> PresentedFrame {
        PresentedFrame {
            copied: copied_at(started),
            paint_started: started + milliseconds(3),
            paint_finished: started + milliseconds(6),
            presented: started + milliseconds(10),
        }
    }

    #[test]
    fn a_frame_counts_only_the_first_time_it_is_painted() {
        let mut times = FrameTimes::default();
        times.copied(TAB, copied_at(Instant::now()));
        assert!(times.take_accepted(TAB).is_none());
        times.accepted_by_window(TAB);
        assert!(times.take_accepted(TAB).is_some());
        assert!(times.take_accepted(TAB).is_none());
    }

    #[test]
    fn a_frame_that_a_newer_one_replaces_is_skipped() {
        let start = Instant::now();
        let mut times = FrameTimes::default();
        times.copied(TAB, copied_at(start));
        times.copied(TAB, copied_at(start + milliseconds(10)));
        assert_eq!(times.skipped, 1);
        times.accepted_by_window(TAB);
        times.copied(TAB, copied_at(start + milliseconds(20)));
        assert_eq!(times.skipped, 1);
        times.accepted_by_window(TAB);
        assert_eq!(times.skipped, 2);
        let newest = times.take_accepted(TAB).unwrap();
        assert_eq!(newest.started, start + milliseconds(20));
    }

    #[test]
    fn reports_the_rate_and_the_stages_every_five_seconds() {
        let start = Instant::now();
        let mut times = FrameTimes {
            skipped: 7,
            ..Default::default()
        };
        let reports: Vec<_> = (0..=250)
            .filter_map(|frame| times.presented(presented_from(start + milliseconds(frame * 20))))
            .collect();
        assert_eq!(reports.len(), 1);
        assert_eq!(
            reports[0].to_string(),
            "Page frames of 800x600: 50.0 a second for 5.0 s, 7 skipped. Median/95%/longest in ms: \
             copy 1.0/1.0/1.0, wait 2.0/2.0/2.0, paint 3.0/3.0/3.0, draw 4.0/4.0/4.0, total 10.0/10.0/10.0"
        );
        assert_eq!(times.skipped, 0);
    }

    #[test]
    fn a_pause_does_not_lower_the_rate() {
        let start = Instant::now();
        let mut times = FrameTimes::default();
        for frame in 0..=50 {
            assert!(
                times
                    .presented(presented_from(start + milliseconds(frame * 20)))
                    .is_none()
            );
        }
        let report = times
            .presented(presented_from(start + Duration::from_secs(60)))
            .unwrap();
        assert_eq!(report.frames, 51);
        assert_eq!(report.frames_per_second(), 50.);
    }

    #[test]
    fn a_new_size_starts_a_new_report() {
        let start = Instant::now();
        let mut times = FrameTimes::default();
        for frame in 0..3 {
            times.presented(presented_from(start + milliseconds(frame * 20)));
        }
        let mut resized = presented_from(start + milliseconds(60));
        resized.copied.size = (1600, 1200);
        assert_eq!(times.presented(resized).unwrap().size, (800, 600));
    }

    #[test]
    fn spread_takes_the_percentiles_of_unsorted_times() {
        let spread = Spread::new((1..=100).rev().map(milliseconds).collect());
        assert_eq!(
            spread,
            Spread {
                median: milliseconds(50),
                percentile_95: milliseconds(95),
                longest: milliseconds(100),
            }
        );
    }
}
