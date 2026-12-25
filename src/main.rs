#![cfg_attr(windows, windows_subsystem = "windows")]
mod data;
mod hotkey;

use data::{Hit, Sheet, col_name};
use eframe::egui::{self, Align2, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, Vec2};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

const ROW_H: f32 = 22.0;
const HEAD_W: f32 = 64.0;

#[derive(Default)]
struct App {
    path: Option<PathBuf>,
    loading: Option<Receiver<Result<Vec<Sheet>, String>>>,
    sheets: Vec<Sheet>,
    widths: Vec<Vec<f32>>,
    active: usize,
    selected: (usize, usize),
    scroll_to: Option<(usize, usize)>,
    reset_scroll: bool,
    query: String,
    all_sheets: bool,
    hits: Vec<Hit>,
    hit: usize,
    focus_search: bool,
    error: Option<String>,
}

/// Column widths guessed from the first 200 rows.
fn widths(s: &Sheet) -> Vec<f32> {
    (0..s.cols)
        .map(|c| {
            let n = (0..s.rows.min(200)).map(|r| s.get(r, c).chars().count()).max().unwrap_or(0);
            (n as f32 * 7.5 + 14.0).clamp(64.0, 320.0)
        })
        .collect()
}

impl App {
    fn open(&mut self, path: PathBuf, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let (p, ctx2) = (path.clone(), ctx.clone());
        std::thread::spawn(move || {
            // A damaged file must produce a message, not a silent hang.
            let res = std::panic::catch_unwind(|| data::load(&p))
                .unwrap_or_else(|_| Err("The file appears to be damaged.".into()));
            let _ = tx.send(res);
            ctx2.request_repaint();
        });
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{name} - SheetPeek")));
        *self = App { path: Some(path), loading: Some(rx), all_sheets: self.all_sheets, ..Default::default() };
    }

    fn pick(&mut self, ctx: &egui::Context) {
        let file = rfd::FileDialog::new()
            .add_filter("Spreadsheets", &["xlsx", "xlsm", "xlsb", "xls", "ods", "csv", "tsv"])
            .pick_file();
        if let Some(f) = file {
            self.open(f, ctx);
        }
    }

    fn show_sheet(&mut self, i: usize) {
        if i != self.active {
            self.active = i;
            self.selected = (0, 0);
            self.reset_scroll = true;
            if !self.all_sheets {
                self.run_search();
            }
        }
    }

    fn run_search(&mut self) {
        let only = (!self.all_sheets).then_some(self.active);
        self.hits = data::search(&self.sheets, &self.query, only);
        self.hit = 0;
    }

    fn go_to_hit(&mut self) {
        if let Some(&h) = self.hits.get(self.hit) {
            self.active = h.sheet;
            self.selected = (h.row, h.col);
            self.scroll_to = Some(self.selected);
        }
    }

    fn step(&mut self, back: bool) {
        let n = self.hits.len();
        if n > 0 {
            // If the person has clicked elsewhere, return to the current match first.
            let h = self.hits[self.hit];
            if (h.sheet, h.row, h.col) == (self.active, self.selected.0, self.selected.1) {
                self.hit = if back { (self.hit + n - 1) % n } else { (self.hit + 1) % n };
            }
            self.go_to_hit();
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("Open").on_hover_text("Ctrl+O").clicked() {
                self.pick(ui.ctx());
            }
            let search = ui.add(
                egui::TextEdit::singleline(&mut self.query).hint_text("Search (Ctrl+F)").desired_width(240.0),
            );
            if std::mem::take(&mut self.focus_search) {
                search.request_focus();
            }
            let mut changed = search.changed();
            if search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                self.step(ui.input(|i| i.modifiers.shift));
                search.request_focus();
            }
            changed |= ui.checkbox(&mut self.all_sheets, "All sheets").changed();
            if changed {
                self.run_search();
                self.go_to_hit();
            }
            if ui.button("<").on_hover_text("Previous (Shift+Enter)").clicked() {
                self.step(true);
            }
            if ui.button(">").on_hover_text("Next (Enter)").clicked() {
                self.step(false);
            }
            if !self.query.is_empty() {
                ui.label(if self.hits.is_empty() {
                    "No matches".to_string()
                } else {
                    format!("{} of {}", self.hit + 1, self.hits.len())
                });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(self.path.is_some(), egui::Button::new("Open in Excel")).clicked() {
                    if let Some(p) = &self.path {
                        self.error = open_in_excel(p).err();
                    }
                }
            });
        });
    }

    fn cell_bar(&mut self, ui: &mut egui::Ui) {
        let Some(s) = self.sheets.get(self.active) else { return };
        let (r, c) = self.selected;
        ui.horizontal(|ui| {
            ui.monospace(format!("{}{}", col_name(c), r + 1));
            ui.separator();
            ui.add(egui::Label::new(s.get(r, c)).truncate()).on_hover_text(s.get(r, c));
        });
    }

    /// Only the visible cells are painted, so size does not slow scrolling.
    fn grid(&mut self, ui: &mut egui::Ui) {
        let Some(s) = self.sheets.get(self.active) else { return };
        if s.rows == 0 {
            ui.label("This sheet is empty.");
            return;
        }
        let w = &self.widths[self.active];
        let mut xs = Vec::with_capacity(w.len() + 1);
        let mut x = 0.0;
        for cw in w {
            xs.push(x);
            x += cw;
        }
        xs.push(x);
        let size = Vec2::new(HEAD_W + x, ROW_H * (s.rows + 1) as f32);

        let mut area = egui::ScrollArea::both().auto_shrink(false).animated(false);
        if std::mem::take(&mut self.reset_scroll) {
            area = area.scroll_offset(Vec2::ZERO);
        }
        if let Some((r, c)) = self.scroll_to.take() {
            let view = ui.available_size();
            area = area.scroll_offset(Vec2::new(
                (xs[c] - (view.x - HEAD_W) / 3.0).max(0.0),
                (r as f32 * ROW_H - view.y / 3.0).max(0.0),
            ));
        }

        let query = self.query.to_lowercase();
        let mut clicked = None;
        area.show_viewport(ui, |ui, vp| {
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
            let o = rect.min;
            let vis = ui.clip_rect();
            let p = ui.painter();
            let font = FontId::proportional(13.0);
            let v = ui.visuals();
            let line = Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color);
            let text = v.text_color();
            let dark = v.dark_mode;
            let match_bg = if dark { Color32::from_rgb(95, 80, 20) } else { Color32::from_rgb(255, 236, 140) };
            let head_bg = v.faint_bg_color;
            let base = v.panel_fill;

            let first_r = (vp.min.y / ROW_H).floor().max(0.0) as usize;
            let last_r = ((vp.max.y / ROW_H).ceil() as usize + 1).min(s.rows);
            let first_c = xs.partition_point(|&x| x <= vp.min.x).saturating_sub(1);
            let last_c = xs.partition_point(|&x| x < vp.max.x).min(s.cols);
            let cell = |r: usize, c: usize| {
                Rect::from_min_size(
                    Pos2::new(o.x + HEAD_W + xs[c], o.y + ROW_H * (r + 1) as f32),
                    Vec2::new(w[c], ROW_H),
                )
            };
            let write = |r: Rect, t: &str, align: Align2| {
                let t = t.split(['\n', '\r']).next().unwrap_or("");
                let pos = align.pos_in_rect(&r.shrink2(Vec2::new(5.0, 0.0)));
                p.with_clip_rect(r.intersect(vis)).text(pos, align, t, font.clone(), text);
            };

            for r in first_r..last_r {
                for c in first_c..last_c {
                    let rc = cell(r, c);
                    let val = s.get(r, c);
                    if !query.is_empty() && val.to_lowercase().contains(&query) {
                        p.rect_filled(rc, 0.0, match_bg);
                    }
                    p.line_segment([rc.right_top(), rc.right_bottom()], line);
                    p.line_segment([rc.left_bottom(), rc.right_bottom()], line);
                    if !val.is_empty() {
                        let num = val.parse::<f64>().is_ok();
                        write(rc, val, if num { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER });
                    }
                }
            }
            let (sr, sc) = self.selected;
            if sr < s.rows && sc < s.cols {
                p.rect_stroke(
                    cell(sr, sc),
                    0.0,
                    Stroke::new(2.0, Color32::from_rgb(33, 140, 90)),
                    egui::StrokeKind::Inside,
                );
            }

            // Frozen column letters and row numbers, painted over the cells.
            let head = |r: Rect, t: String| {
                p.rect_filled(r, 0.0, base);
                p.rect_filled(r, 0.0, head_bg);
                p.rect_stroke(r, 0.0, line, egui::StrokeKind::Inside);
                write(r, &t, Align2::CENTER_CENTER);
            };
            let top = o.y + vp.min.y;
            let left = o.x + vp.min.x;
            for c in first_c..last_c {
                head(
                    Rect::from_min_size(Pos2::new(o.x + HEAD_W + xs[c], top), Vec2::new(w[c], ROW_H)),
                    col_name(c),
                );
            }
            for r in first_r..last_r {
                head(
                    Rect::from_min_size(Pos2::new(left, o.y + ROW_H * (r + 1) as f32), Vec2::new(HEAD_W, ROW_H)),
                    (r + 1).to_string(),
                );
            }
            head(Rect::from_min_size(Pos2::new(left, top), Vec2::new(HEAD_W, ROW_H)), String::new());

            if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let (px, py) = (pos.x - o.x, pos.y - o.y);
                    if pos.x - left > HEAD_W && pos.y - top > ROW_H {
                        let r = (py / ROW_H) as usize - 1;
                        let c = xs.partition_point(|&x| x <= px - HEAD_W).saturating_sub(1);
                        if r < s.rows && c < s.cols {
                            clicked = Some((r, c));
                        }
                    }
                }
            }
        });
        if let Some(sel) = clicked {
            self.selected = sel;
            ui.ctx().memory_mut(|m| m.stop_text_input());
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::F)) {
            self.focus_search = true;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::O)) {
            self.pick(ctx);
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let Some(s) = self.sheets.get(self.active) else { return };
        if s.rows == 0 {
            return;
        }
        // Ctrl+C arrives as a Copy event rather than a key press.
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) {
            ctx.copy_text(s.get(self.selected.0, self.selected.1).to_string());
        }
        let (mut r, mut c) = self.selected;
        ctx.input(|i| {
            if i.key_pressed(Key::ArrowDown) { r += 1 }
            if i.key_pressed(Key::ArrowUp) { r = r.saturating_sub(1) }
            if i.key_pressed(Key::ArrowRight) { c += 1 }
            if i.key_pressed(Key::ArrowLeft) { c = c.saturating_sub(1) }
            if i.key_pressed(Key::PageDown) { r += 25 }
            if i.key_pressed(Key::PageUp) { r = r.saturating_sub(25) }
        });
        let next = (r.min(s.rows - 1), c.min(s.cols - 1));
        if next != self.selected {
            self.selected = next;
            self.scroll_to = Some(next);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(res) = self.loading.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.loading = None;
            match res {
                Ok(s) => {
                    self.widths = s.iter().map(widths).collect();
                    self.sheets = s;
                }
                Err(e) => self.error = Some(format!("Could not open this file: {e}")),
            }
        }
        if let Some(f) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())) {
            self.open(f, &ctx);
        }
        self.keys(&ctx);

        egui::Panel::top("bar").show(ui, |ui| {
            ui.add_space(4.0);
            self.toolbar(ui);
            self.cell_bar(ui);
            if let Some(e) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            ui.add_space(2.0);
        });
        egui::Panel::bottom("tabs").show(ui, |ui| {
            let mut pick = None;
            egui::ScrollArea::horizontal().show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, s) in self.sheets.iter().enumerate() {
                        if ui.selectable_label(i == self.active, &s.name).clicked() {
                            pick = Some(i);
                        }
                    }
                });
            });
            if let Some(i) = pick {
                self.show_sheet(i);
            }
        });
        egui::CentralPanel::default().show(ui, |ui| {
            if self.loading.is_some() {
                ui.centered_and_justified(|ui| ui.label("Loading..."));
            } else if self.path.is_none() {
                ui.centered_and_justified(|ui| ui.label("Drop a spreadsheet here, or press Ctrl+O"));
            } else {
                self.grid(ui);
            }
        });
    }
}

#[cfg(windows)]
fn open_in_excel(path: &std::path::Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let full = std::path::absolute(path).map_err(|e| e.to_string())?;
    let mut quoted = std::ffi::OsString::from("\"");
    quoted.push(full);
    quoted.push("\"");
    let (verb, exe, args) = (wide("open".as_ref()), wide("excel.exe".as_ref()), wide(&quoted));
    // SAFETY: all strings are NUL-terminated and outlive the call.
    let code = unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), exe.as_ptr(), args.as_ptr(), std::ptr::null(), SW_SHOWNORMAL)
    };
    if code as usize > 32 { Ok(()) } else { Err("Could not start Excel.".into()) }
}

#[cfg(not(windows))]
fn open_in_excel(_: &std::path::Path) -> Result<(), String> {
    Err("Opening Excel works on Windows only.".into())
}

/// Windows fonts for characters the built-in font lacks, such as the rupee sign.
fn add_system_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, file) in [("segoe", "segoeui.ttf"), ("nirmala", "Nirmala.ttc"), ("nirmala2", "Nirmala.ttf")] {
        let root = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        if let Ok(bytes) = std::fs::read(format!("{root}\\Fonts\\{file}")) {
            fonts.font_data.insert(name.into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
            for family in fonts.families.values_mut() {
                family.push(name.into());
            }
        }
    }
    ctx.set_fonts(fonts);
}

fn main() -> eframe::Result {
    let file = std::env::args_os().nth(1).map(PathBuf::from);
    if file.as_ref().is_some_and(|f| f.as_os_str() == "--hotkey") {
        hotkey::run();
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1000.0, 640.0]).with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "SheetPeek",
        options,
        Box::new(move |cc| {
            add_system_fonts(&cc.egui_ctx);
            let mut app = App { all_sheets: true, ..Default::default() };
            if let Some(f) = file {
                app.open(f, &cc.egui_ctx);
            }
            Ok(Box::new(app))
        }),
    )
}
