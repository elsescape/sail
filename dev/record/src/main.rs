//! Plays a script of keys against Sail and records what it draws, for the README.
//!
//! `record <script> <out>` opens Sail's workspace in a window, runs the steps of
//! the script, and writes the screenshots and the demo it asks for to `<out>`.
//! GPUI draws every frame into an image, so nothing needs to capture the screen.
//!
//! Steps, one a line (`#` starts a comment):
//!
//! - `context <name>`: the cluster of the tab, before any other step
//! - `wait <ms>`
//! - `key <keys…>`: keystrokes as GPUI writes them, like `j`, `cmd-p` or `escape`
//! - `type <text>`: the rest of the line, one key a character
//! - `shot <name>`: `<out>/<name>.png`
//! - `record on|off`: what is recorded goes into `<out>/demo.mp4`
//! - `zoom <x> <y> <w> <h> <ms>`: move the camera onto that part of the window, in points
//! - `unzoom <ms>`: show the whole window again
//! - `teaser <from> <to>`: also make `<out>/teaser.gif` of that part of the demo, in seconds

use std::{
    cell::{Cell, RefCell},
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    AnyWindowHandle, App, AppContext, AsyncApp, Bounds, Keystroke, WindowBounds, WindowOptions, px,
    size,
};
use image::{GrayImage, Luma, Rgb, RgbImage, Rgba, RgbaImage, imageops};
use sail::ui::{self, Workspace};

/// The window, in points.
const WINDOW: (f32, f32) = (1440.0, 880.0);
const FPS: f64 = 25.0;
/// The width of the demo and of the screenshots, in pixels.
const VIDEO_WIDTH: u32 = 1920;
const SHOT_WIDTH: u32 = 2400;
const TEASER_WIDTH: u32 = 800;
/// Few enough frames for a GIF of a few megabytes.
const TEASER_FPS: u32 = 10;
/// Between keys of `key` and `type`.
/// The buttons of the title bar, in points: where across, and their color.
const LIGHTS: [(f64, [u8; 3]); 3] = [
    (19.0, [0xff, 0x5f, 0x57]),
    (41.0, [0xfe, 0xbc, 0x2e]),
    (63.0, [0x28, 0xc8, 0x40]),
];
const LIGHT_Y: f64 = 19.0;
const LIGHT_RADIUS: f64 = 6.0;
const KEY_PAUSE: Duration = Duration::from_millis(110);
const TYPE_PAUSE: Duration = Duration::from_millis(45);

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let [script, out] = args.as_slice() else {
        eprintln!("usage: record <script> <out>");
        std::process::exit(2);
    };
    let out = PathBuf::from(out);
    let work = out.join(".record");
    fs::create_dir_all(&work).unwrap();
    let steps: Vec<Step> = fs::read_to_string(script)
        .unwrap()
        .lines()
        .filter_map(Step::parse)
        .collect();
    let contexts: Vec<String> = steps
        .iter()
        .filter_map(|step| match step {
            Step::Context(name) => Some(name.clone()),
            _ => None,
        })
        .collect();

    gpui_platform::application()
        .with_assets(sail::assets::Assets)
        .run(move |cx: &mut App| {
            sail::settings::init(cx);
            ui::bind_keys(cx);
            let bounds = Bounds::centered(None, size(px(WINDOW.0), px(WINDOW.1)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(ui::titlebar()),
                app_owns_titlebar_drag: true,
                ..Default::default()
            };
            let window = cx.open_window(options, |window, cx| {
                cx.new(|cx| Workspace::new(contexts, window, cx))
            });
            cx.activate(true);
            cx.spawn(async move |cx| {
                let window = window.await.unwrap();
                let recording = play(window.into(), steps, &work, cx).await;
                cx.update(|cx| cx.quit());
                finish(recording, &work, &out);
            })
            .detach();
        });
}

enum Step {
    Context(String),
    Wait(u64),
    Key(Vec<String>),
    Type(String),
    Shot(String),
    Record(bool),
    Zoom([f64; 4], u64),
    Unzoom(u64),
    Teaser(f64, f64),
}

impl Step {
    fn parse(line: &str) -> Option<Self> {
        let line = line.split('#').next().unwrap_or("").trim();
        let (name, rest) = line.split_once(' ').unwrap_or((line, ""));
        let numbers = || -> Vec<f64> {
            rest.split_whitespace()
                .map(|it| it.parse().expect(line))
                .collect()
        };
        Some(match name {
            "" => return None,
            "context" => Self::Context(rest.trim().into()),
            "wait" => Self::Wait(rest.trim().parse().expect(line)),
            "key" => Self::Key(rest.split_whitespace().map(Into::into).collect()),
            // Only the one space after the step belongs to it.
            "type" => Self::Type(rest.into()),
            "shot" => Self::Shot(rest.trim().into()),
            "record" => Self::Record(rest.trim() == "on"),
            "zoom" => {
                let n = numbers();
                Self::Zoom([n[0], n[1], n[2], n[3]], n[4] as u64)
            }
            "unzoom" => Self::Unzoom(rest.trim().parse().expect(line)),
            "teaser" => {
                let n = numbers();
                Self::Teaser(n[0], n[1])
            }
            _ => panic!("unknown step: {line}"),
        })
    }
}

/// A move of the camera, in seconds of the demo and in points of the window.
struct Move {
    at: f64,
    duration: f64,
    to: Option<[f64; 4]>,
}

#[derive(Default)]
struct Recording {
    /// The size of a frame, in pixels, once there has been one.
    frame: Option<(u32, u32)>,
    seconds: f64,
    moves: Vec<Move>,
    shots: Vec<String>,
    teaser: Option<(f64, f64)>,
}

async fn play(
    window: AnyWindowHandle,
    steps: Vec<Step>,
    work: &Path,
    cx: &mut AsyncApp,
) -> Recording {
    let on = Rc::new(Cell::new(false));
    let recording = Rc::new(RefCell::new(Recording::default()));
    // When recording started, and the time recorded before it.
    let clock = Rc::new(Cell::new((None::<Instant>, 0.0)));
    let encoder: Rc<RefCell<Option<Child>>> = Rc::default();
    let elapsed = {
        let clock = clock.clone();
        move || {
            let (since, before) = clock.get();
            before + since.map_or(0.0, |it| it.elapsed().as_secs_f64())
        }
    };

    // Draws a frame whenever one is due, and hands it to ffmpeg.
    let video = work.join("window.mp4");
    let frames = cx.spawn({
        let (on, recording, encoder, elapsed) = (
            on.clone(),
            recording.clone(),
            encoder.clone(),
            elapsed.clone(),
        );
        async move |cx| {
            let mut written = 0u64;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(10))
                    .await;
                if !on.get() {
                    continue;
                }
                let due = (elapsed() * FPS) as u64 + 1;
                if due <= written {
                    continue;
                }
                let Ok(Ok(image)) = window.update(cx, |_, window, cx| render(window, cx)) else {
                    continue;
                };
                recording.borrow_mut().frame = Some(image.dimensions());
                let mut encoder = encoder.borrow_mut();
                let encoder = encoder.get_or_insert_with(|| spawn_encoder(&image, &video));
                let stdin = encoder.stdin.as_mut().unwrap();
                // Repeats a frame that took long, to keep to the clock.
                while written < due {
                    stdin.write_all(image.as_raw()).unwrap();
                    written += 1;
                }
            }
        }
    });

    for step in steps {
        window
            .update(cx, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
            .ok();
        match step {
            Step::Context(_) => {}
            Step::Wait(ms) => cx.background_executor().timer(millis(ms)).await,
            Step::Key(keys) => {
                for key in keys {
                    let keystroke = Keystroke::parse(key.leak()).unwrap();
                    window
                        .update(cx, |_, window, cx| window.dispatch_keystroke(keystroke, cx))
                        .unwrap();
                    cx.background_executor().timer(KEY_PAUSE).await;
                }
            }
            Step::Type(text) => {
                for char in text.chars() {
                    let key = if char == ' ' {
                        "space".to_string()
                    } else {
                        char.to_string()
                    };
                    let mut keystroke = Keystroke::parse(key.leak()).unwrap();
                    keystroke.key_char = Some(char.to_string());
                    window
                        .update(cx, |_, window, cx| window.dispatch_keystroke(keystroke, cx))
                        .unwrap();
                    cx.background_executor().timer(TYPE_PAUSE).await;
                }
            }
            Step::Shot(name) => {
                let image = window
                    .update(cx, |_, window, cx| render(window, cx))
                    .unwrap()
                    .unwrap();
                image.save(work.join(format!("{name}.png"))).unwrap();
                let mut recording = recording.borrow_mut();
                recording.frame.get_or_insert(image.dimensions());
                recording.shots.push(name);
            }
            Step::Record(record) => {
                let (since, before) = clock.get();
                clock.set(match (record, since) {
                    (true, None) => (Some(Instant::now()), before),
                    (false, Some(since)) => (None, before + since.elapsed().as_secs_f64()),
                    _ => (since, before),
                });
                on.set(record);
            }
            Step::Zoom(rect, ms) => recording.borrow_mut().moves.push(Move {
                at: elapsed(),
                duration: ms as f64 / 1000.0,
                to: Some(rect),
            }),
            Step::Unzoom(ms) => recording.borrow_mut().moves.push(Move {
                at: elapsed(),
                duration: ms as f64 / 1000.0,
                to: None,
            }),
            Step::Teaser(from, to) => recording.borrow_mut().teaser = Some((from, to)),
        }
    }

    on.set(false);
    drop(frames);
    if let Some(mut encoder) = encoder.borrow_mut().take() {
        drop(encoder.stdin.take());
        encoder.wait().unwrap();
    }
    let mut recording = recording.take();
    recording.seconds = elapsed();
    recording
}

fn millis(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn render(window: &mut gpui::Window, cx: &mut App) -> gpui::Result<RgbaImage> {
    window.refresh();
    window.draw(cx).clear(cx);
    let image = window.render_to_image()?;
    let size = image.size();
    let mut pixels = image.into_bytes();
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, pixels)
        .ok_or_else(|| gpui::private::anyhow::anyhow!("the frame is not the size it says"))
}

fn spawn_encoder(image: &RgbaImage, video: &Path) -> Child {
    let (width, height) = image.dimensions();
    Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
        ])
        .args(["-s", &format!("{width}x{height}"), "-r", &FPS.to_string()])
        .args([
            "-i",
            "-",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-qp",
            "0",
        ])
        .args(["-pix_fmt", "yuv444p"])
        .arg(video)
        .stdin(Stdio::piped())
        .spawn()
        .expect("ffmpeg is needed to record")
}

/// Where the window goes on the backdrop.
struct Stage {
    width: u32,
    height: u32,
    pad: u32,
    /// Pixels a point.
    scale: f64,
}

impl Stage {
    fn new((width, height): (u32, u32)) -> Self {
        let pad = even(width as f64 * 0.07);
        Self {
            width: width + 2 * pad,
            height: height + 2 * pad,
            pad,
            scale: width as f64 / WINDOW.0 as f64,
        }
    }

    /// The part of the stage that shows a part of the window, as wide as the stage is.
    fn camera(&self, rect: Option<[f64; 4]>) -> [f64; 4] {
        let (width, height) = (self.width as f64, self.height as f64);
        let Some([x, y, w, h]) = rect else {
            return [0.0, 0.0, width, height];
        };
        let aspect = width / height;
        let (w, h) = (w * self.scale, h * self.scale);
        let center_x = self.pad as f64 + x * self.scale + w / 2.0;
        let center_y = self.pad as f64 + y * self.scale + h / 2.0;
        let w = w.max(h * aspect).min(width);
        let h = w / aspect;
        let x = (center_x - w / 2.0).clamp(0.0, width - w);
        let y = (center_y - h / 2.0).clamp(0.0, height - h);
        [x, y, w, h]
    }
}

fn even(value: f64) -> u32 {
    (value / 2.0).round() as u32 * 2
}

/// Writes the backdrop with the window's shadow, and the window's rounded corners.
fn backdrop(stage: &Stage, (width, height): (u32, u32), work: &Path) {
    let (sw, sh) = (stage.width as f64, stage.height as f64);
    let radius = 10.0 * stage.scale;
    let pad = stage.pad as f64;

    let glow = |x: f64, y: f64, cx: f64, cy: f64, r: f64| {
        let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() / r;
        (-d * d).exp()
    };
    let mut backdrop = RgbImage::from_fn(stage.width, stage.height, |x, y| {
        let (x, y) = (x as f64, y as f64);
        let t = (x / sw * 0.55 + y / sh * 0.45).clamp(0.0, 1.0);
        let base = mix([20.0, 14.0, 42.0], [4.0, 30.0, 44.0], t);
        let violet = glow(x, y, sw * 0.22, sh * 0.05, sw * 0.45) * 0.55;
        let teal = glow(x, y, sw * 0.9, sh * 0.95, sw * 0.4) * 0.4;
        let color = add(
            add(base, scale([96.0, 72.0, 255.0], violet)),
            scale([20.0, 184.0, 166.0], teal),
        );
        Rgb(color.map(|c| c.round().clamp(0.0, 255.0) as u8))
    });

    // The shadow, blurred small and drawn large, which is much faster.
    let shrink = 8.0;
    let small = GrayImage::from_fn((sw / shrink) as u32, (sh / shrink) as u32, |x, y| {
        let (x, y) = (x as f64 * shrink, y as f64 * shrink - 18.0 * stage.scale);
        let inside = rounded(x - pad, y - pad, width as f64, height as f64, radius);
        Luma([(inside * 255.0) as u8])
    });
    let small = imageops::fast_blur(&small, (28.0 * stage.scale / shrink) as f32);
    let shadow = imageops::resize(
        &small,
        stage.width,
        stage.height,
        imageops::FilterType::Triangle,
    );

    for (x, y, pixel) in backdrop.enumerate_pixels_mut() {
        let dark = shadow.get_pixel(x, y)[0] as f64 / 255.0 * 0.7;
        let (fx, fy) = (x as f64 - pad, y as f64 - pad);
        // A thin light edge just outside the window.
        let edge = rounded(
            fx + 1.5,
            fy + 1.5,
            width as f64 + 3.0,
            height as f64 + 3.0,
            radius + 1.5,
        );
        let color = pixel.0.map(|c| c as f64 * (1.0 - dark));
        let color = mix(color, [255.0; 3], edge * 0.16);
        pixel.0 = color.map(|c| c.round() as u8);
    }
    backdrop.save(work.join("backdrop.png")).unwrap();

    let mask = GrayImage::from_fn(width, height, |x, y| {
        let inside = rounded(
            x as f64 + 0.5,
            y as f64 + 0.5,
            width as f64,
            height as f64,
            radius,
        );
        Luma([(inside * 255.0).round() as u8])
    });
    mask.save(work.join("mask.png")).unwrap();

    // The window's own buttons, which GPUI does not draw.
    let lights = RgbaImage::from_fn(width, height, |x, y| {
        let (x, y) = (x as f64 + 0.5, y as f64 + 0.5);
        for (center, color) in LIGHTS {
            let distance =
                ((x - center * stage.scale).powi(2) + (y - LIGHT_Y * stage.scale).powi(2)).sqrt();
            let alpha = (LIGHT_RADIUS * stage.scale + 0.5 - distance).clamp(0.0, 1.0);
            if alpha > 0.0 {
                return Rgba([color[0], color[1], color[2], (alpha * 255.0) as u8]);
            }
        }
        Rgba([0, 0, 0, 0])
    });
    lights.save(work.join("lights.png")).unwrap();
}

/// How much of a pixel is inside a rectangle with rounded corners at the origin.
fn rounded(x: f64, y: f64, width: f64, height: f64, radius: f64) -> f64 {
    let dx = (radius - x).max(x - (width - radius)).max(0.0);
    let dy = (radius - y).max(y - (height - radius)).max(0.0);
    let outside = if dx > 0.0 && dy > 0.0 {
        (dx * dx + dy * dy).sqrt() - radius
    } else {
        (-x).max(x - width).max(-y).max(y - height)
    };
    (0.5 - outside).clamp(0.0, 1.0)
}

fn mix(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| a[i] + b[i])
}

fn scale(a: [f64; 3], by: f64) -> [f64; 3] {
    a.map(|c| c * by)
}

/// Puts the window on the backdrop, for the screenshots and the demo.
fn finish(recording: Recording, work: &Path, out: &Path) {
    let Some(frame) = recording.frame else {
        return;
    };
    let stage = Stage::new(frame);
    backdrop(&stage, frame, work);
    let pad = stage.pad;
    let staged = format!(
        "[1:v]format=gray[mask];[0:v]format=rgba[window];[window][3:v]overlay=format=auto[lit];\
         [lit][mask]alphamerge[shaped];[2:v][shaped]overlay={pad}:{pad}:format=auto"
    );

    for name in &recording.shots {
        let shot = out.join(format!("{name}.png"));
        ffmpeg(&[
            "-i".into(),
            work.join(format!("{name}.png")).display().to_string(),
            "-i".into(),
            work.join("mask.png").display().to_string(),
            "-i".into(),
            work.join("backdrop.png").display().to_string(),
            "-i".into(),
            work.join("lights.png").display().to_string(),
            "-filter_complex".into(),
            format!("{staged},scale={SHOT_WIDTH}:-2:flags=lanczos"),
            "-frames:v".into(),
            "1".into(),
            shot.display().to_string(),
        ]);
        println!("{}", shot.display());
    }

    let video = work.join("window.mp4");
    if !video.exists() {
        return;
    }
    let commands = work.join("camera.cmd");
    fs::write(&commands, camera(&stage, &recording)).unwrap();
    let demo = out.join("demo.mp4");
    let height = even(VIDEO_WIDTH as f64 * stage.height as f64 / stage.width as f64);
    ffmpeg(&[
        "-i".into(),
        video.display().to_string(),
        "-loop".into(),
        "1".into(),
        "-i".into(),
        work.join("mask.png").display().to_string(),
        "-loop".into(),
        "1".into(),
        "-i".into(),
        work.join("backdrop.png").display().to_string(),
        "-loop".into(),
        "1".into(),
        "-i".into(),
        work.join("lights.png").display().to_string(),
        "-t".into(),
        format!("{:.3}", recording.seconds),
        "-filter_complex".into(),
        format!(
            "{staged},sendcmd=f='{}',crop=w={}:h={}:x=0:y=0:exact=1,\
             scale={VIDEO_WIDTH}:{height}:flags=lanczos,format=yuv420p",
            commands.display(),
            stage.width,
            stage.height,
        ),
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "slow".into(),
        "-crf".into(),
        "20".into(),
        "-movflags".into(),
        "+faststart".into(),
        demo.display().to_string(),
    ]);
    println!("{}", demo.display());

    if let Some((from, to)) = recording.teaser {
        let teaser = out.join("teaser.gif");
        ffmpeg(&[
            "-ss".into(),
            from.to_string(),
            "-to".into(),
            to.to_string(),
            "-i".into(),
            demo.display().to_string(),
            "-filter_complex".into(),
            format!(
                "fps={TEASER_FPS},scale={TEASER_WIDTH}:-2:flags=lanczos,split[a][b];\
                 [a]palettegen=max_colors=128:stats_mode=diff[p];\
                 [b][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle"
            ),
            teaser.display().to_string(),
        ]);
        println!("{}", teaser.display());
    }
}

/// Commands for ffmpeg's crop filter that move the camera, a frame at a time.
fn camera(stage: &Stage, recording: &Recording) -> String {
    let mut commands = String::new();
    let mut from = stage.camera(None);
    let mut moves = recording.moves.iter().peekable();
    let mut current: Option<(&Move, [f64; 4])> = None;
    let mut last = None;
    let frames = (recording.seconds * FPS).ceil() as u64;
    for frame in 0..=frames {
        let t = frame as f64 / FPS;
        while let Some(next) = moves.next_if(|it| it.at <= t) {
            // A move starts from wherever the one before has got to.
            if let Some((step, start)) = current {
                from = at(start, stage.camera(step.to), progress(step, t));
            }
            current = Some((next, from));
        }
        let rect = match current {
            Some((step, start)) => at(start, stage.camera(step.to), progress(step, t)),
            None => from,
        };
        let [x, y, w, h] = rect;
        let rect = [
            x.round() as i64,
            y.round() as i64,
            even(w) as i64,
            even(h) as i64,
        ];
        if last != Some(rect) {
            let [x, y, w, h] = rect;
            commands += &format!("{t:.3} crop w {w}, crop h {h}, crop x {x}, crop y {y};\n");
            last = Some(rect);
        }
    }
    commands
}

fn progress(step: &Move, t: f64) -> f64 {
    if step.duration <= 0.0 {
        return 1.0;
    }
    let p = ((t - step.at) / step.duration).clamp(0.0, 1.0);
    // Eases in and out.
    if p < 0.5 {
        4.0 * p * p * p
    } else {
        1.0 - (-2.0 * p + 2.0).powi(3) / 2.0
    }
}

fn at(from: [f64; 4], to: [f64; 4], p: f64) -> [f64; 4] {
    [0, 1, 2, 3].map(|i| from[i] + (to[i] - from[i]) * p)
}

fn ffmpeg(args: &[String]) {
    let status = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error"])
        .args(args)
        .status()
        .expect("ffmpeg is needed to record");
    assert!(status.success(), "ffmpeg failed: {args:?}");
}
