use super::*;
use flotilla_core::store::{CoreProjectIcon, CoreProjectRecord};
use image::DynamicImage;
use std::{path::PathBuf, sync::mpsc};

const VIEWPORT: f32 = 280.0;
const MIN_ZOOM: f32 = 0.4;
const MAX_ZOOM: f32 = 4.0;
const ICON_SIZE: u32 = 512;
const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "bmp", "tiff", "tif", "svg", "svgz", "ico", "icns",
];

const SYMBOLS: &[(&str, &str, &str)] = &[
    ("folder", "folder", "Folder"),
    ("globe", "globe", "Globe"),
    ("terminal", "terminal", "Terminal"),
    ("app-window", "macwindow", "App"),
    ("layers", "square.stack.3d.up", "Layers"),
    ("shield", "shield", "Shield"),
    ("flame", "flame", "Flame"),
    ("sun", "sun.max", "Sun"),
    ("git", "point.3.connected.trianglepath.dotted", "Git"),
    ("settings", "gearshape", "Gear"),
];

const ACCENTS: &[(&str, &str)] = &[
    ("Amber", "#F59E0B"),
    ("Emerald", "#10B981"),
    ("Cyan", "#06B6D4"),
    ("Indigo", "#6366F1"),
    ("Purple", "#A855F7"),
    ("Rose", "#F43F5E"),
    ("Orange", "#FB923C"),
    ("Teal", "#14B8A6"),
    ("Blue", "#3B82F6"),
];

pub(crate) struct Draft {
    project: CoreProjectRecord,
    crop: Option<Crop>,
    loading: Option<mpsc::Receiver<Result<(DynamicImage, image::RgbaImage), String>>>,
    drop_hover: bool,
    pub(crate) error: Option<String>,
}

struct Crop {
    image: DynamicImage,
    preview: Option<Image>,
    center: [f32; 2],
    drag_start: [f32; 2],
    zoom: f32,
}

impl Crop {
    fn side(&self) -> f32 {
        self.image.width().min(self.image.height()) as f32 / self.zoom
    }

    fn set_center(&mut self, center: [f32; 2]) {
        let side = self.side();
        self.center = [self.image.width(), self.image.height()].map(|dimension| dimension as f32);
        for (center, proposed) in self.center.iter_mut().zip(center) {
            let dimension = *center;
            let limit = ((dimension - side).abs() / 2.0).max(40.0 * side / VIEWPORT);
            *center = proposed.clamp(dimension / 2.0 - limit, dimension / 2.0 + limit);
        }
    }

    fn zoom_to(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.set_center(self.center);
    }

    fn reset(&mut self) {
        self.zoom = 1.0;
        self.center = [
            self.image.width() as f32 / 2.0,
            self.image.height() as f32 / 2.0,
        ];
    }

    fn frame(&self, size: f32) -> [f32; 4] {
        let scale = size / self.side();
        [
            size / 2.0 - self.center[0] * scale,
            size / 2.0 - self.center[1] * scale,
            self.image.width() as f32 * scale,
            self.image.height() as f32 * scale,
        ]
    }

    fn encode(&self, size: u32) -> Result<Vec<u8>, image::ImageError> {
        let mut output = image::RgbaImage::new(size, size);
        let [left, top, width, height] = self.frame(size as f32);
        // Resize only the source area intersecting the square, even at high zoom.
        let axis = |start: f32, span: f32, source: u32| {
            let scale = span / source as f32;
            let first = (-start / scale).round().clamp(0.0, source as f32) as u32;
            let last = ((size as f32 - start) / scale)
                .round()
                .clamp(0.0, source as f32) as u32;
            let dst = |pixel| {
                (start + pixel as f32 * scale)
                    .round()
                    .clamp(0.0, size as f32) as u32
            };
            (first, last - first, dst(first), dst(last) - dst(first))
        };
        let (x, w, dx, dw) = axis(left, width, self.image.width());
        let (y, h, dy, dh) = axis(top, height, self.image.height());
        if w > 0 && h > 0 && dw > 0 && dh > 0 {
            let cropped = self
                .image
                .crop_imm(x, y, w, h)
                .resize_exact(dw, dh, image::imageops::FilterType::Lanczos3)
                .into_rgba8();
            image::imageops::replace(&mut output, &cropped, i64::from(dx), i64::from(dy));
        }
        home::screenshots::png(&DynamicImage::ImageRgba8(output))
    }
}

pub(super) fn symbol(name: &str) -> &str {
    SYMBOLS
        .iter()
        .find(|(_, stored, _)| *stored == name)
        .map_or(name, |(local, _, _)| local)
}

/// The project mark with a small pencil badge on its corner that opens the identity editor.
/// `on_hover` shows the badge only while the enclosing hover group is hovered or focused.
pub(super) fn editable_mark(s: &AppState, project: &CoreProjectRecord, size: f32, on_hover: bool) -> El {
    let mut badge = edit_button(s, project)
        .pin(None, None, Some(-3.0), Some(-3.0))
        .size(14.0, 14.0)
        .padding(0.0)
        .center()
        .radius(7.0)
        .fill(color(dark::surfaces::PANEL))
        .child(icon(s, "pencil", 8.0));
    if on_hover {
        badge = badge.group_opacity(0.0, 1.0);
    }
    el().size(size, size)
        .child(home::project_mark(s, project, size))
        .child(badge)
}

fn edit_button(s: &AppState, project: &CoreProjectRecord) -> El {
    let project = project.clone();
    button_content(format!("edit-project-{}", project.id), "Edit project identity")
        .help("Edit project identity")
        .disabled(!s.ready || s.fixture || s.busy)
    .on_press_tx(move |s: &mut AppState, tx| {
        s.remember_overlay_focus(tx);
        s.project_identity = Some(Draft {
            project: project.clone(),
            crop: None,
            loading: None,
            drop_hover: false,
            error: None,
        });
        tx.focus("project-identity-cancel", true);
    })
}

fn choose_image(_: &mut AppState, tx: &mut crate::Tx) {
    tx.open_file(
        rune::FileDialogOptions::default().filter("Images", IMAGE_EXTENSIONS),
        |s: &mut AppState, result, _| match result {
            Ok(Some(path)) => load_path(s, path),
            Ok(None) => {}
            Err(error) => {
                if let Some(draft) = &mut s.project_identity {
                    draft.error = Some(error.to_string());
                }
            }
        },
    );
}

fn load_path(s: &mut AppState, path: PathBuf) {
    let use_rune = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["svg", "svgz", "ico", "icns"]
                .iter()
                .any(|candidate| ext.eq_ignore_ascii_case(candidate))
        });
    let cache = s.assets.as_ref().map(|assets| assets.cache.clone());
    load_image(s, move || {
        if !use_rune {
            return home::screenshots::read_image(&path);
        }
        let cache = cache.ok_or("Image decoder is unavailable.")?;
        let image = cache.load_scaled(home::screenshots::image_bytes(&path)?, 2048.0, 1.0);
        image.wait().map_err(|error| error.to_string())?;
        let (width, height, pixels) = image.to_rgba().ok_or("Could not read the image pixels.")?;
        image::RgbaImage::from_raw(width, height, pixels)
            .map(DynamicImage::ImageRgba8)
            .ok_or("Could not read the image pixels.".into())
    });
}

fn load_image(
    s: &mut AppState,
    read: impl FnOnce() -> Result<DynamicImage, String> + Send + 'static,
) {
    let Some(draft) = &mut s.project_identity else {
        return;
    };
    if s.busy {
        return;
    }
    let (send, receive) = mpsc::channel();
    draft.loading = Some(receive);
    draft.error = None;
    std::thread::spawn(move || {
        let _ = send.send(read().map(|image| {
            let preview = if image.width().max(image.height()) > 2048 {
                image.thumbnail(2048, 2048).into_rgba8()
            } else {
                image.to_rgba8()
            };
            (image, preview)
        }));
    });
}

fn paste_image(s: &mut AppState, content: &rune::ClipboardContent, _: &mut crate::Tx) {
    if let Some(image) = content.image() {
        let bytes = image.png().to_vec();
        load_image(s, move || home::screenshots::decode_image(bytes));
    } else if let Some(path) = content.files().first() {
        load_path(s, path.clone());
    } else if let Some(draft) = &mut s.project_identity {
        draft.error = Some("The clipboard does not contain an image.".into());
    }
}

fn paste_button() -> El {
    button("project-icon-paste", "Paste Image")
        .on_press_tx(|_: &mut AppState, tx| tx.read_clipboard(paste_image))
}

pub(crate) fn poll(s: &mut AppState) -> bool {
    let Some(draft) = &mut s.project_identity else {
        return false;
    };
    let Some(worker) = &draft.loading else {
        return false;
    };
    let loaded = match worker.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Empty) => return false,
        Err(mpsc::TryRecvError::Disconnected) => Err("Image reader stopped.".into()),
    };
    draft.loading = None;
    match loaded {
        Ok((image, preview)) => {
            let center = [image.width() as f32 / 2.0, image.height() as f32 / 2.0];
            let preview = s.assets.as_ref().map(|assets| {
                assets
                    .cache
                    .rgba(preview.width(), preview.height(), preview.into_raw())
            });
            draft.crop = Some(Crop {
                image,
                preview,
                center,
                drag_start: center,
                zoom: 1.0,
            });
        }
        Err(error) => draft.error = Some(format!("Could not load image: {error}")),
    }
    true
}

fn crop_mut(s: &mut AppState) -> Option<&mut Crop> {
    s.project_identity.as_mut()?.crop.as_mut()
}

fn crop_pixels(crop: &Crop, size: f32) -> Option<El> {
    let image = crop.preview.as_ref()?;
    let [x, y, width, height] = crop.frame(size);
    Some(
        el().absolute(x, y)
            .size(width, height)
            .pixels_fit(image.pixels(), rune::SurfaceFit::Fill),
    )
}

fn crop_canvas(crop: &Crop) -> El {
    let cell = VIEWPORT / 10.0;
    el().key("project-icon-crop-preview")
        .label("Crop canvas")
        .focusable(true)
        .size(VIEWPORT, VIEWPORT)
        .radius(radii::MEDIUM)
        .clip_rounded(radii::MEDIUM)
        .fill(color(dark::surfaces::PANEL))
        .border(borders::HAIRLINE, color(dark::stroke::MEDIUM))
        .children((0..10).flat_map(|y| {
            (0..10).filter(move |x| (x + y) % 2 == 0).map(move |x| {
                el().absolute(x as f32 * cell, y as f32 * cell)
                    .size(cell, cell)
                    .fill(color(dark::surfaces::ELEVATED))
            })
        }))
        .children(crop_pixels(crop, VIEWPORT))
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(VIEWPORT * 5.0 / 17.0)
                .continuous_corners()
                .border(borders::THIN, rune::Color::WHITE.alpha(0.7)),
        )
        .on_key(|s: &mut AppState, event, _| {
            let Some(crop) = crop_mut(s) else {
                return false;
            };
            let step = crop.side() / 40.0;
            let [x, y] = crop.center;
            let center = match event.key {
                rune::Key::Left => [x - step, y],
                rune::Key::Right => [x + step, y],
                rune::Key::Up => [x, y - step],
                rune::Key::Down => [x, y + step],
                _ => return false,
            };
            crop.set_center(center);
            true
        })
        .on_drag(|s: &mut AppState, drag, _| {
            let Some(crop) = crop_mut(s) else { return };
            match drag.phase {
                rune::Phase::Down => crop.drag_start = crop.center,
                rune::Phase::Move => {
                    let scale = crop.side() / VIEWPORT;
                    crop.set_center([
                        crop.drag_start[0] - drag.dx * scale,
                        crop.drag_start[1] - drag.dy * scale,
                    ]);
                }
                rune::Phase::Up if drag.cancelled() => crop.set_center(crop.drag_start),
                rune::Phase::Up => {}
            }
        })
        .on_magnify(|s: &mut AppState, event, _| {
            let Some(crop) = crop_mut(s) else {
                return false;
            };
            crop.zoom_to(crop.zoom * (1.0 + event.delta));
            true
        })
}

fn zoom_slider(crop: &Crop) -> El {
    const WIDTH: f32 = 158.0;
    let position = (crop.zoom - MIN_ZOOM) / (MAX_ZOOM - MIN_ZOOM);
    el().key("project-icon-zoom")
        .role("slider")
        .label("Zoom")
        .focusable(true)
        .range_value(crop.zoom.into(), MIN_ZOOM.into(), MAX_ZOOM.into())
        .range_step(0.05)
        .a11y_value(format!("{:.0}%", crop.zoom * 100.0))
        .size(WIDTH, 26.0)
        .on_step(|s: &mut AppState, steps, _| {
            if let Some(crop) = crop_mut(s) {
                crop.zoom_to(crop.zoom + steps as f32 * 0.05);
            }
        })
        .on_set_value(|s: &mut AppState, value, _| {
            if let Some(crop) = crop_mut(s) {
                crop.zoom_to(value as f32);
            }
        })
        .on_drag(|s: &mut AppState, drag, _| {
            let Some(crop) = crop_mut(s) else { return };
            let zoom = MIN_ZOOM + (drag.x / WIDTH).clamp(0.0, 1.0) * (MAX_ZOOM - MIN_ZOOM);
            match drag.phase {
                rune::Phase::Down => {
                    drag.data = crop.zoom;
                    crop.zoom_to(zoom);
                }
                rune::Phase::Move => crop.zoom_to(zoom),
                rune::Phase::Up if drag.cancelled() => crop.zoom_to(drag.data),
                rune::Phase::Up => {}
            }
        })
        .child(
            el().absolute(0.0, 11.0)
                .size(WIDTH, 4.0)
                .radius(2.0)
                .fill(color(dark::stroke::MEDIUM)),
        )
        .child(
            el().absolute(0.0, 11.0)
                .size(WIDTH * position, 4.0)
                .radius(2.0)
                .fill(color(dark::accent::OCEAN)),
        )
        .child(
            el().absolute((WIDTH - 14.0) * position, 6.0)
                .size(14.0, 14.0)
                .radius(7.0)
                .fill(color(dark::text::PRIMARY)),
        )
}

fn crop_view(s: &AppState, draft: &Draft, crop: &Crop) -> El {
    let sample = |size: f32, name: &str| {
        let radius = size * 5.0 / 17.0;
        row()
            .gap(spacing::MEDIUM)
            .center_y()
            .child(
                el().size(38.0, 38.0).center().child(
                    el().size(size, size)
                        .fill(color(dark::surfaces::ELEVATED))
                        .clip_rounded(radius)
                        .children(crop_pixels(crop, size)),
                ),
            )
            .child(
                col()
                    .gap(2.0)
                    .child(text(name).font(theme::LABEL))
                    .child(caption(format!("{size} × {size}")).font(theme::MONO_CAPTION)),
            )
    };
    col()
        .key("project-identity")
        .role("dialog")
        .w(552.0)
        .padding(spacing::LARGE)
        .gap(spacing::LARGE)
        .fill(color(dark::surfaces::ELEVATED))
        .radius(radii::LARGE)
        .child(
            col()
                .gap(4.0)
                .child(home::heading("Crop Project Icon", 18.0))
                .child(caption("Drag to reposition. Pinch or use the slider to zoom.").wrap()),
        )
        .child(
            row()
                .gap(spacing::LARGE)
                .child(
                    col().gap(spacing::SMALL).child(crop_canvas(crop)).child(
                        row()
                            .gap(spacing::SMALL)
                            .center_y()
                            .child(zoom_slider(crop))
                            .child(caption(format!("{:.0}%", crop.zoom * 100.0)).w(36.0))
                            .child(button("project-icon-reset", "Reset").on_press(
                                |s: &mut AppState| {
                                    if let Some(crop) = crop_mut(s) {
                                        crop.reset();
                                    }
                                },
                            )),
                    ),
                )
                .child(
                    col()
                        .gap(spacing::SMALL)
                        .grow(1.0)
                        .child(caption("Preview"))
                        .child(
                            col()
                                .gap(spacing::SMALL)
                                .padding(spacing::SMALL)
                                .radius(radii::MEDIUM)
                                .fill(color(dark::surfaces::PANEL))
                                .child(sample(38.0, "Card"))
                                .child(sample(26.0, "Navigator")),
                        )
                        .child(
                            button("project-icon-choose", "Choose Another File")
                                .disabled(draft.loading.is_some() || s.busy)
                                .on_press_tx(choose_image),
                        )
                        .child(paste_button()),
                ),
        )
        .children(draft.loading.is_some().then(|| caption("Loading image…")))
        .children(draft.error.as_ref().map(|error| caption(error).wrap()))
        .child(
            row()
                .justify_between()
                .child(
                    button("project-identity-cancel", "Cancel")
                        .disabled(s.busy)
                        .on_press_tx(AppState::dismiss_overlay),
                )
                .child(
                    button("project-identity-save", "Apply Icon")
                        .fill(color(dark::accent::OCEAN).alpha(0.30))
                        .disabled(s.busy || draft.loading.is_some())
                        .on_press(save),
                ),
        )
}

fn select_icon(s: &mut AppState, icon: Option<CoreProjectIcon>) {
    if let Some(draft) = &mut s.project_identity {
        draft.project.icon = icon;
        draft.crop = None;
        draft.loading = None;
        draft.error = None;
    }
}

pub(super) fn view(s: &AppState) -> El {
    let draft = s.project_identity.as_ref().unwrap();
    let panel = match &draft.crop {
        Some(crop) => crop_view(s, draft, crop),
        None => picker(s, draft),
    };
    panel
        .border(
            borders::THIN,
            if draft.drop_hover {
                color(dark::accent::OCEAN)
            } else {
                color(dark::stroke::SUBTLE)
            },
        )
        .on_paste_content(paste_image)
        .on_drop_files(|s: &mut AppState, files, _| {
            if let Some(path) = files.first() {
                load_path(s, path.clone());
            }
        })
        .on_drop_hover(|s: &mut AppState, over, _| {
            if let Some(draft) = &mut s.project_identity {
                draft.drop_hover = over;
            }
        })
}

fn picker(s: &AppState, draft: &Draft) -> El {
    let mut symbols = row().gap(4.0);
    for (local, stored, label) in SYMBOLS {
        symbols = symbols.child(icon_button(s, &format!("project-symbol-{local}"), label, local)
            .checked(draft.crop.is_none() && matches!(&draft.project.icon, Some(CoreProjectIcon::Symbol { name }) if symbol(name) == *local))
            .on_press(move |s: &mut AppState| select_icon(s, Some(CoreProjectIcon::Symbol { name: (*stored).into() }))));
    }
    let mut emojis = row().gap(4.0);
    for emoji in ["🚀", "🧪", "🛠️", "🎨", "📚", "🌱", "⚡", "🐧"] {
        emojis = emojis.child(button(format!("project-emoji-{emoji}"), emoji)
            .checked(draft.crop.is_none() && matches!(&draft.project.icon, Some(CoreProjectIcon::Emoji { value }) if value == emoji))
            .on_press(move |s: &mut AppState| select_icon(s, Some(CoreProjectIcon::Emoji { value: emoji.into() }))));
    }
    let mut accents = row().gap(4.0);
    for (label, hex) in ACCENTS {
        let ink = u32::from_str_radix(&hex[1..], 16).unwrap();
        let selected = draft.project.accent_color.as_deref() == Some(hex);
        accents = accents.child(
            button_content(format!("project-accent-{label}"), label)
                .size(26.0, 26.0)
                .center()
                .padding(0.0)
                .checked(selected)
                .child(
                    el().size(14.0, 14.0)
                        .center()
                        .radius(7.0)
                        .fill(theme::color(ink))
                        .children(
                            selected
                                .then(|| icon(s, "check", 10.0).pixels_tint(rune::Color::BLACK)),
                        ),
                )
                .on_press(move |s: &mut AppState| {
                    s.project_identity.as_mut().unwrap().project.accent_color = Some((*hex).into());
                }),
        );
    }
    col()
        .key("project-identity")
        .role("dialog")
        .w(500.0)
        .max_w(580.0)
        .max_h(600.0)
        .padding(spacing::LARGE)
        .gap(spacing::MEDIUM)
        .fill(color(dark::surfaces::ELEVATED))
        .radius(radii::LARGE)
        .child(
            row()
                .gap(spacing::MEDIUM)
                .center_y()
                .child(home::project_mark(s, &draft.project, 42.0))
                .child(
                    col()
                        .min_w(0.0)
                        .child(home::heading("Edit project identity", 18.0))
                        .child(caption(&draft.project.name).truncate()),
                ),
        )
        .child(
            col()
                .min_h(0.0)
                .gap(spacing::SMALL)
                .scroll(rune::ScrollSpec::default())
                .child(caption("Accent color"))
                .child(
                    accents.child(button("project-accent-default", "Default").on_press(
                        |s: &mut AppState| {
                            s.project_identity.as_mut().unwrap().project.accent_color = None
                        },
                    )),
                )
                .child(caption("Symbol"))
                .child(symbols)
                .child(caption("Emoji"))
                .child(emojis)
                .child(
                    row()
                        .gap(spacing::SMALL)
                        .child(
                            button(
                                "project-icon-choose",
                                if draft.loading.is_some() {
                                    "Loading image…"
                                } else {
                                    "Choose Image…"
                                },
                            )
                            .disabled(draft.loading.is_some() || s.busy)
                            .on_press_tx(choose_image),
                        )
                        .child(paste_button())
                        .child(
                            button("project-icon-default", "Use Initial")
                                .on_press(|s: &mut AppState| select_icon(s, None)),
                        ),
                )
                .child(caption("Drop an image here, or paste one from the clipboard.").wrap())
                .children(draft.error.as_ref().map(|error| caption(error).wrap())),
        )
        .child(
            row()
                .justify_end()
                .gap(spacing::SMALL)
                .child(
                    button("project-identity-cancel", "Cancel")
                        .disabled(s.busy)
                        .on_press_tx(AppState::dismiss_overlay),
                )
                .child(
                    button("project-identity-save", "Save")
                        .disabled(s.busy || draft.loading.is_some())
                        .on_press(save),
                ),
        )
}

fn save(s: &mut AppState) {
    let Some(draft) = &mut s.project_identity else {
        return;
    };
    let icon = if let Some(crop) = &draft.crop {
        match crop.encode(ICON_SIZE) {
            Ok(data) => Some(CoreProjectIcon::Custom { data }),
            Err(error) => {
                draft.error = Some(format!("Could not save image: {error}"));
                return;
            }
        }
    } else {
        draft.project.icon.clone()
    };
    let request = Request::SaveProjectIdentity {
        id: draft.project.id.clone(),
        icon,
        accent_color: draft.project.accent_color.clone(),
    };
    s.request(request);
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn panning_changes_which_part_of_the_image_is_saved() {
        let image = RgbaImage::from_fn(12, 4, |x, _| {
            if x < 6 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 0, 255, 255])
            }
        });
        let mut crop = Crop {
            image: DynamicImage::ImageRgba8(image),
            preview: None,
            center: [6.0, 2.0],
            drag_start: [6.0, 2.0],
            zoom: 2.0,
        };
        crop.set_center([-100.0, 2.0]);
        let left = image::load_from_memory(&crop.encode(8).unwrap())
            .unwrap()
            .to_rgba8();
        crop.set_center([100.0, 2.0]);
        let right = image::load_from_memory(&crop.encode(8).unwrap())
            .unwrap()
            .to_rgba8();
        assert_eq!(left.dimensions(), (8, 8));
        assert_eq!(left.get_pixel(4, 4).0, [255, 0, 0, 255]);
        assert_eq!(right.get_pixel(4, 4).0, [0, 0, 255, 255]);
    }
    #[test]
    fn zooming_out_preserves_transparent_margins_and_reset_fills_the_square() {
        let image = RgbaImage::from_pixel(100, 100, Rgba([255, 0, 0, 255]));
        let mut crop = Crop {
            image: DynamicImage::ImageRgba8(image),
            preview: None,
            center: [50.0, 50.0],
            drag_start: [50.0, 50.0],
            zoom: 1.0,
        };
        crop.zoom_to(0.25);
        let zoomed_out = image::load_from_memory(&crop.encode(ICON_SIZE).unwrap())
            .unwrap()
            .to_rgba8();
        assert_eq!(zoomed_out.dimensions(), (512, 512));
        assert_eq!(zoomed_out.get_pixel(10, 10).0, [0, 0, 0, 0]);
        assert_eq!(zoomed_out.get_pixel(256, 256).0, [255, 0, 0, 255]);
        crop.set_center([32.0, 32.0]);
        crop.reset();
        let reset = image::load_from_memory(&crop.encode(ICON_SIZE).unwrap())
            .unwrap()
            .to_rgba8();
        assert_eq!(crop.center, [50.0, 50.0]);
        assert_eq!(reset.get_pixel(10, 10).0, [255, 0, 0, 255]);
    }
}
