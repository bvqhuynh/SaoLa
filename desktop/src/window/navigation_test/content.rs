use std::path::Path;

use winit::event::{MouseScrollDelta, TouchPhase};

use super::*;

// Allow asynchronous SVG rasterization to settle. Keep failures until the
// end so a bad chart cannot hide unrelated video, TLS or navigation failures.
#[derive(Default)]
pub(super) struct ContentChecks {
    until: Option<Instant>,
    playback_deadline: Option<Instant>,
    failures: Vec<String>,
}

impl ContentChecks {
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.until.or(self.playback_deadline)
    }

    fn settled(&mut self, ok: bool, describe: impl FnOnce() -> String) -> bool {
        if !ok {
            let until = self
                .until
                .get_or_insert_with(|| Instant::now() + Duration::from_millis(750));
            if Instant::now() < *until {
                return false;
            }
            let failure = describe();
            eprintln!("SVG mismatch: {failure}");
            self.failures.push(failure);
        }
        self.until = None;
        true
    }

    pub(super) fn finish(mut self) -> AppResult<()> {
        if self.failures.is_empty() {
            Ok(())
        } else {
            self.failures.dedup();
            Err(format!(
                "Content compatibility failures: {}",
                self.failures.join(", ")
            )
            .into())
        }
    }
}

#[derive(Debug)]
pub(super) enum Update {
    Initial,
    Dom,
    Styles,
    Seek,
    OtherTab,
    Resume,
    End {
        resumed: Instant,
        blue_seen: bool,
        ended: bool,
    },
}

impl Update {
    pub(super) fn advance(
        &mut self,
        session: &mut Session,
        screenshot: Option<&Path>,
        checks: &mut ContentChecks,
    ) -> AppResult<bool> {
        let title = session.active().state().title.clone().unwrap_or_default();
        if title.ends_with("failed") {
            return Err(title.into());
        }
        if matches!(self, Self::OtherTab) {
            if session.active().state().load_state() == LoadState::Idle {
                let id = session.active().state().id;
                session.execute(Command::CloseTab(id));
                *self = Self::Resume;
            }
            return Ok(false);
        }
        let expected_title = match self {
            Self::Initial => "Initial colors",
            Self::Dom => "DOM changed",
            Self::Styles => "Styles changed",
            Self::Seek | Self::Resume => "Seek complete",
            Self::End { .. } => "Playback complete",
            Self::OtherTab => unreachable!(),
        };
        if let Some(until) = checks.playback_deadline
            && Instant::now() >= until
        {
            if let Some(path) = screenshot {
                save_window(session, &path.with_extension("playback-timeout.png"))?;
            }
            checks.failures.push(format!(
                "Missing playback completion or blue final frame, last title {title:?}"
            ));
            checks.playback_deadline = None;
            checks.until = None;
            return Ok(true);
        }
        if !matches!(self, Self::End { .. }) && title != expected_title {
            return Ok(false);
        }
        let scale = session.active().view.hidpi_scale_factor().get();
        let px = |n: f32| (n * scale).round() as i32;
        let height = session.page_surface.size().height as i32;
        let row = |y| {
            let y = height - px(y);
            session
                .page_surface
                .read_to_image(DeviceIntRect::new(
                    DeviceIntPoint::new(0, y),
                    DeviceIntPoint::new(px(400.0), y + 1),
                ))
                .ok_or("update fixture readback failed")
        };
        // Wait for the painted result, not just the JavaScript notification.
        let colors = row(20.0)?;
        let mut mismatches = Vec::new();
        for i in 0..10 {
            let red = matches!(self, Self::Initial) || (matches!(self, Self::Dom) && i == 5);
            let expected = if red { [255, 0, 0] } else { [0, 128, 0] };
            if colors.get_pixel(px((40 * i + 20) as f32) as u32, 0).0[..3] != expected {
                if i >= 7 {
                    return Ok(false);
                }
                mismatches.push(i);
            }
        }
        let video = row(190.0)?;
        let [r, g, b, _] = video.get_pixel(px(12.0) as u32, 0).0;
        let ready = match self {
            Self::Initial | Self::Dom | Self::Styles => r > 170 && g < 60 && b < 60,
            Self::Seek | Self::Resume => g > 170 && r < 60 && b < 60,
            Self::End {
                resumed,
                blue_seen,
                ended,
            } => {
                let blue = b > 170 && r < 60 && g < 60;
                if blue && !*blue_seen {
                    println!("First blue frame after resume at {:?}", resumed.elapsed());
                    *blue_seen = true;
                    if let Some(path) = screenshot {
                        save_window(session, &path.with_extension("blue.png"))?;
                    }
                }
                if title == expected_title && !*ended {
                    println!(
                        "Playback ended at {:?}, pixel {r}/{g}/{b}, blue seen {blue_seen}",
                        resumed.elapsed()
                    );
                    *ended = true;
                }
                *ended && blue
            }
            Self::OtherTab => unreachable!(),
        };
        if !ready {
            return Ok(false);
        }
        // After the stylesheet step these samples are static. A previous
        // mismatch must not delay the user gesture or the final frame check.
        if matches!(self, Self::Seek | Self::Resume | Self::End { .. }) {
            if !mismatches.is_empty() {
                checks
                    .failures
                    .push(format!("post-update SVG samples {mismatches:?}"));
            }
        } else if !checks.settled(mismatches.is_empty(), || {
            format!("{self:?} samples {mismatches:?}")
        }) {
            return Ok(false);
        }
        *self = match self {
            Self::Initial => Self::Dom,
            Self::Dom => Self::Styles,
            Self::Styles => Self::Seek,
            Self::Seek => {
                if let Some(path) = screenshot {
                    save_window(session, &path.with_extension("seek.png"))?;
                }
                session.execute(Command::NewTab);
                *self = Self::OtherTab;
                return Ok(false);
            }
            Self::Resume => {
                checks.playback_deadline = Some(Instant::now() + Duration::from_secs(12));
                Self::End {
                    resumed: Instant::now(),
                    blue_seen: false,
                    ended: false,
                }
            }
            Self::End { .. } => {
                checks.playback_deadline = None;
                return Ok(true);
            }
            Self::OtherTab => unreachable!(),
        };
        page_click(session, DevicePoint::new(140.0, 60.0));
        Ok(false)
    }
}

#[derive(Debug, Default)]
pub(super) struct Probe {
    last_paint: usize,
    switched_to_candles: bool,
    started: Option<Instant>,
    motion: Motion,
    wheel_sent: bool,
}

#[derive(Debug, Default)]
struct Motion {
    saw_green: bool,
    saw_blue: bool,
    last_frame: Option<i32>,
    frames: usize,
    previous: Option<Instant>,
    longest_gap: Duration,
}

impl Motion {
    fn observe(&mut self, started: Instant, stripe: Option<usize>, scale: f32, color: [u8; 4]) {
        if let Some(x) = stripe {
            // The 1280px video is displayed at 240 CSS pixels. The stripe
            // starts at source x=64 and advances by 24px each frame.
            let source_x = x as f32 * 1280.0 / (scale * 240.0);
            let frame = ((source_x - 64.0) / 24.0).round() as i32;
            if (0..45).contains(&frame) && self.last_frame.is_none_or(|prev| frame > prev) {
                let now = Instant::now();
                if let Some(previous) = self.previous.replace(now) {
                    self.longest_gap = self.longest_gap.max(now - previous);
                } else {
                    println!("First observed frame {frame} after {:?}", now - started);
                }
                self.last_frame = Some(frame);
                self.frames += 1;
            }
        }
        let [r, g, b, _] = color;
        self.saw_green |= g > 170 && r < 60 && b < 60;
        self.saw_blue |= self.saw_green && b > 170 && r < 60 && g < 60;
    }
}

impl Probe {
    pub(super) fn advance(
        &mut self,
        session: &mut Session,
        screenshot: Option<&Path>,
        checks: &mut ContentChecks,
    ) -> AppResult<bool> {
        let title = session.active().state().title.clone().unwrap_or_default();
        if title.ends_with("failed") {
            return Err(title.into());
        }
        if title == "Playback ended" {
            if !self.wheel_sent {
                println!(
                    "{}: {} advancing frames out of 45, longest interval {:?}",
                    session.active().state().url,
                    self.motion.frames,
                    self.motion.longest_gap
                );
                assert!(
                    self.motion.frames >= 30 && self.motion.saw_green && self.motion.saw_blue,
                    "missing video frames: {self:?}"
                );
                self.wheel_sent = true;
                scroll_page(session);
            }
            return Ok(false);
        }
        if title == "Animation complete" {
            let height = session.page_surface.size().height as i32;
            let marker = session
                .page_surface
                .read_to_image(DeviceIntRect::new(
                    DeviceIntPoint::new(3, height - 4),
                    DeviceIntPoint::new(4, height - 3),
                ))
                .ok_or("animation readback failed")?;
            let [r, g, b, _] = marker.get_pixel(0, 0).0;
            return Ok(r > 150 && g < 60 && b > 160);
        }
        if title != "Content ready"
            || (self.last_paint == session.page_paints && checks.deadline().is_none())
        {
            return Ok(false);
        }
        self.last_paint = session.page_paints;
        let scale =
            session.active().view.hidpi_scale_factor().get() * session.active().view.page_zoom();
        let px = |n: f32| (n * scale).round() as i32;
        let size = session.page_surface.size2d().to_i32();
        // Sample one row through the moving stripe. Repeated paints of the
        // same decoded frame must not count as forward video progress.
        let y = size.height - px(114.0);
        let row = session
            .page_surface
            .read_to_image(DeviceIntRect::new(
                DeviceIntPoint::new(0, y),
                DeviceIntPoint::new(px(240.0), y + 1),
            ))
            .ok_or("video frame readback failed")?;
        let color = row.get_pixel(px(4.0) as u32, 0).0;
        if let Some(started) = self.started {
            let stripe = row
                .pixels()
                .position(|pixel| pixel.0[..3].iter().all(|c| *c > 220));
            self.motion.observe(started, stripe, scale, color);
            return Ok(false);
        }
        let [r, g, b, _] = color;
        if r < 170 || g > 60 || b > 60 || !text_and_image_ready(session, scale)? {
            return Ok(false);
        }
        let chart = chart_ready(session, scale)?;
        let quotes = quotes_ready(session, scale, self.switched_to_candles)?;
        if !checks.settled(chart && quotes, || {
            format!(
                "zoom {} chart={chart}, candles={} quotes={quotes}",
                session.active().view.page_zoom(),
                self.switched_to_candles
            )
        }) {
            return Ok(false);
        }
        if !self.switched_to_candles {
            self.switched_to_candles = true;
            page_click(session, DevicePoint::new(295.0, 255.0));
            return Ok(false);
        }
        if session.active().view.page_zoom() < 1.2 {
            session.active().view.set_page_zoom(1.25);
            return Ok(false);
        }
        if let Some(path) = screenshot {
            save_window(session, &path.with_extension("content.png"))?;
        }
        check_redraws(session)?;
        self.started = Some(Instant::now());
        page_click(session, DevicePoint::new(125.0, 187.5));
        Ok(false)
    }
}

fn quotes_ready(session: &Session, scale: f32, candles: bool) -> AppResult<bool> {
    let px = |n: f32| (n * scale).round() as i32;
    let size = session.page_surface.size2d().to_i32();
    if size.width < px(340.0) || size.height < px(230.0) {
        return Err("quote chart exceeds the test viewport".into());
    }
    let chart = session
        .page_surface
        .read_to_image(DeviceIntRect::new(
            DeviceIntPoint::new(px(250.0), size.height - px(230.0)),
            DeviceIntPoint::new(px(340.0), size.height - px(170.0)),
        ))
        .ok_or("quote chart readback failed")?;
    let matches = |x, y, expected: [u8; 3]| {
        let actual = chart.get_pixel(px(x) as u32, px(y) as u32).0;
        actual
            .into_iter()
            .zip(expected)
            .all(|(a, b)| a.abs_diff(b) <= 12)
    };
    if !candles {
        return Ok(matches(45.0, 30.0, [18, 100, 206]));
    }
    // Sample each body away from the wick, then the wick above the body.
    let colors = [[22, 128, 87], [196, 60, 68], [104, 123, 140]];
    Ok(colors.into_iter().enumerate().all(|(index, color)| {
        let x = index as f32 * 30.0;
        matches(x + 10.0, 30.0, color) && matches(x + 15.0, 10.0, color)
    }))
}

fn check_redraws(session: &mut Session) -> AppResult<()> {
    // Drain a frame that may have arrived after the zoomed readback.
    session.redraw()?;
    let before = session.page_paints;
    let start = Instant::now();
    for _ in 0..12 {
        session.redraw()?;
    }
    println!(
        "Content: 12 window redraws, {} page paints in {:?}",
        session.page_paints - before,
        start.elapsed()
    );
    assert_eq!(session.page_paints, before);
    // Several notifications before the next presentation need one paint.
    let view = session.active().view.clone();
    for _ in 0..3 {
        view.delegate().notify_new_frame_ready(view.clone());
    }
    session.redraw()?;
    session.redraw()?;
    assert_eq!(session.page_paints, before + 1);
    Ok(())
}

fn scroll_page(session: &mut Session) {
    let view = &session.tabs[session.selected].view;
    let position = session.input.window_position(DevicePoint::new(50.0, 50.0));
    let device_id = DeviceId::dummy();
    session.input.window_event(
        view,
        &WindowEvent::CursorMoved {
            device_id,
            position,
        },
        false,
    );
    session.input.window_event(
        view,
        &WindowEvent::MouseWheel {
            device_id,
            delta: MouseScrollDelta::LineDelta(0.0, -1.0),
            phase: TouchPhase::Moved,
        },
        false,
    );
}

fn text_and_image_ready(session: &Session, scale: f32) -> AppResult<bool> {
    let px = |n: f32| (n * scale).round() as i32;
    let size = session.page_surface.size2d().to_i32();
    let image = session
        .page_surface
        .read_to_image(DeviceIntRect::new(
            DeviceIntPoint::new(0, size.height - px(96.0)),
            DeviceIntPoint::new(size.width, size.height),
        ))
        .ok_or("text and image readback failed")?;
    // Zoom changes before the resized frame becomes available.
    let sample = |x| image.get_pixel(x, px(80.0) as u32).0;
    let width = image.width();
    let [r, g, b, _] = sample(width / 8);
    let [r2, g2, b2, _] = sample(width * 3 / 8);
    if r > 20 || g < 90 || b < 160 || r2 < 200 || g2 < 150 || b2 > 100 {
        return Ok(false);
    }
    let ink = |y: i32| {
        (0..px(180.0))
            .filter(|&x| image.get_pixel(x as u32, y as u32).0[0] < 100)
            .count()
    };
    for line in [0.0, 32.0] {
        assert!((px(line)..px(line + 32.0)).map(ink).sum::<usize>() > 80);
    }
    assert_eq!(sample(width * 3 / 4), [255; 4]);
    Ok(true)
}

fn chart_ready(session: &Session, scale: f32) -> AppResult<bool> {
    let px = |n: f32| (n * scale).round() as i32;
    let size = session.page_surface.size2d().to_i32();
    // Rasterization must keep the stylesheet's stroke, shaded interval and
    // transparent area below the open path. The SVG may arrive after the PNG.
    let chart = session
        .page_surface
        .read_to_image(DeviceIntRect::new(
            DeviceIntPoint::new(px(260.0), size.height - px(160.0)),
            DeviceIntPoint::new(px(380.0), size.height - px(100.0)),
        ))
        .ok_or("SVG chart readback failed")?;
    let pixel = |x, y| chart.get_pixel(px(x) as u32, px(y) as u32).0;
    let [r, g, b, _] = pixel(34.0, 30.0);
    let [br, bg, bb, _] = pixel(60.0, 42.0);
    let [start_r, start_g, _, _] = pixel(4.0, 6.0);
    let [end_r, end_g, _, _] = pixel(36.0, 6.0);
    Ok(r < 50
        && g > 75
        && b > 170
        && (205..235).contains(&br)
        && bg > br
        && bb > bg
        && start_r > 190
        && start_g < 95
        && end_r > 230
        && end_g > 200
        && pixel(34.0, 42.0) == [255; 4])
}
