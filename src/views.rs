//! What the window shows, apart from its dialogs.

use crate::app::{Dusty, Sort, View};
use crate::blocks::{Shown, arrive, fit};
use crate::clean::Spot;
use crate::dust;
use crate::filter::{self, SIZES, SPANS, shorten};
use crate::i18n::Lang;
use crate::model::{GB, Item, Kind};
use crate::platform::{self, Drive};
use crate::theme::{self, Palette};
use crate::widgets::{chip, focus_ring, folder_icon, gauge, stops, tabs, tick};
use eframe::egui::{
    self, Align, Align2, Button, CornerRadius, Layout, Margin, Rect, RichText, Role, ScrollArea, Sense, Stroke,
    TextEdit, Ui, WidgetInfo, epaint::StrokeKind, pos2, vec2,
};
use std::collections::HashMap;
use std::sync::atomic::Ordering::Relaxed;

const LIST_WIDTH: f32 = 372.0;

impl Dusty {
    pub fn header(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Dusty").font(theme::black(30.0)));
            ui.add_space(16.0);
            let labels = [l.t("Forgotten", "Elfeledett"), l.t("Quick clean", "Gyors takarítás")];
            let open = if self.view == View::Find { 0 } else { 1 };
            let picked = tabs(ui, &labels, open);
            if picked != open {
                self.view = if picked == 0 { View::Find } else { View::Clean };
                self.view_since = ui.input(|i| i.time);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let dark = ui.ctx().theme() == egui::Theme::Dark;
                if ui.button(if dark { l.t("Light", "Világos") } else { l.t("Dark", "Sötét") }).clicked() {
                    self.settings.dark = Some(!dark);
                    self.apply_theme(ui.ctx());
                }
                if ui.button(l.t("Magyar", "English")).clicked() {
                    self.settings.lang = if l == Lang::En { Lang::Hu } else { Lang::En };
                }
                if self.scanned || self.view == View::Clean {
                    ui.add_space(14.0);
                    for d in self.drives.iter().take(3).rev() {
                        let (rect, _) = ui.allocate_exact_size(vec2(118.0, 34.0), Sense::hover());
                        let free = l.size(d.free);
                        ui.painter().text(rect.left_top(), Align2::LEFT_TOP, d.short(), theme::bold(14.0), p.ink);
                        let text = match l {
                            Lang::En => format!("{free} free"),
                            Lang::Hu => format!("{free} szabad"),
                        };
                        ui.painter().text(rect.right_top(), Align2::RIGHT_TOP, text, theme::text(14.0), p.quiet);
                        let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 9.0), rect.max);
                        gauge(ui, egui::Id::unique(("drive", &d.root)), bar, full(d));
                        ui.add_space(10.0);
                    }
                }
            });
        });
    }

    fn welcome(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        let whole = ui.max_rect().expand2(vec2(22.0, 8.0));
        dust::motes(&ui.painter().with_clip_rect(whole), whole, p.quiet, self.dust.still);

        let width = 760.0_f32.min(ui.available_width());
        ui.add_space((ui.available_height() * 0.09).min(70.0));
        let left = ui.max_rect().center().x - width / 2.0;
        let column = Rect::from_min_max(pos2(left, ui.cursor().top()), pos2(left + width, ui.max_rect().bottom()));
        ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
            // The title starts out buried, and gets wiped once when the app opens.
            let title = l.t("What’s gathering dust?", "Mi porosodik a gépeden?");
            let galley = ui.painter().layout_no_wrap(title.into(), theme::black(64.0), p.ink);
            let (rect, r) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
            ui.painter().galley(rect.min, galley.clone(), p.ink);
            let cover = Rect::from_min_size(rect.min, galley.size()).expand2(vec2(46.0, 34.0));
            let time = ui.input(|i| i.time) - self.opened;
            let pass = if self.dust.still { 1.0 } else { ((time - 0.2) / 0.85).clamp(0.0, 1.0) as f32 };
            if pass < 1.0 {
                let front = cover.left() + (cover.width() + 200.0) * pass;
                // Thins out towards the edges, so that it reads as a drift and not as a box.
                let clean = |at: egui::Pos2| {
                    let slant = (at.y - cover.center().y) * 0.4;
                    let wiped = ((front - at.x + slant) / 110.0).clamp(0.0, 1.0);
                    let edge = (at.x - cover.left()).min(cover.right() - at.x) / 46.0;
                    let rim = (at.y - cover.top()).min(cover.bottom() - at.y) / 34.0;
                    let inside = edge.min(rim).clamp(0.0, 1.0);
                    wiped.max(1.0 - inside * inside * (3.0 - 2.0 * inside))
                };
                self.dust.cover_with(ui.painter(), cover, 1.0, p.room, clean);
                self.dust.cover_with(ui.painter(), cover, 0.9, p.dust, clean);
                ui.ctx().request_repaint();
            }
            r.widget_info(|| WidgetInfo::labeled(Role::Heading, true, title));
            ui.label(
                RichText::new(l.t(
                    "Dusty finds the big games and files you haven’t touched in ages. You choose what goes.",
                    "A Dusty megkeresi a nagy játékokat és fájlokat, amikhez rég nem nyúltál. Te döntöd el, mi mehet.",
                ))
                .size(18.0)
                .color(p.quiet),
            );
            ui.add_space(22.0);

            let drives = self.drives.clone();
            let gap = 10.0;
            let columns = if drives.len() == 1 { 1 } else { 2 };
            let cell = vec2((width - gap * (columns - 1) as f32) / columns as f32, 104.0);
            for (n, row) in drives.chunks(columns).enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (m, d) in row.iter().enumerate() {
                        let on = self.chosen.contains(&d.root);
                        let begin = 0.35 + (n * columns + m) as f64 * 0.07;
                        let t = if self.dust.still { 1.0 } else { ((time - begin) / 0.5).clamp(0.0, 1.0) as f32 };
                        if drive_card(ui, l, d, on, cell, arrive(t)) {
                            if on {
                                self.chosen.remove(&d.root)
                            } else {
                                self.chosen.insert(d.root.clone())
                            };
                        }
                    }
                });
            }
            for folder in self.extra.clone() {
                let mut on = self.chosen.contains(&folder);
                if ui.checkbox(&mut on, folder.display().to_string()).clicked() {
                    if on {
                        self.chosen.insert(folder)
                    } else {
                        self.chosen.remove(&folder)
                    };
                }
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let start = theme::primary(p, l.t("Find forgotten things", "Elfeledett dolgok keresése"));
                if ui.add_enabled(!self.chosen.is_empty(), start).clicked() {
                    self.start_scan(ui.ctx());
                }
                if ui.add(theme::beside(l.t("Add a folder", "Mappa hozzáadása"))).clicked()
                    && let Some(folder) = rfd::FileDialog::new().pick_folder()
                {
                    self.chosen.insert(folder.clone());
                    if !self.extra.contains(&folder) {
                        self.extra.push(folder);
                    }
                }
            });
        });
    }

    /// The total, what it's made of, and the two sliders that decide it.
    fn summary(&mut self, ui: &mut Ui, found: &[usize]) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        let total: u64 = found.iter().map(|&i| self.items[i].size).sum();
        ui.horizontal(|ui| {
            let slider = 226.0;
            let room = ui.available_width() - slider * 2.0 - 44.0;
            ui.allocate_ui_with_layout(vec2(room, 64.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_width(room);
                // The number runs to its new value instead of jumping.
                let id = egui::Id::unique("total");
                let counted = ui.ctx().animate_value_with_time(id, total as f32 / GB as f32, 0.25);
                let settled = (counted - total as f32 / GB as f32).abs() < 0.01;
                let number = l.size(if settled { total } else { (counted as f64 * GB as f64) as u64 });
                ui.label(RichText::new(number).font(theme::black(54.0)).color(p.glow));
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.add_space(8.0);
                    let (first, second) = self.story(found.len());
                    ui.label(RichText::new(first).font(theme::bold(18.0)));
                    ui.label(RichText::new(second).size(14.5).color(p.quiet));
                });
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 26.0;
                let days = filter::position(&SPANS, &self.limits.days);
                let new = stops(
                    ui,
                    l.t("Untouched for", "Nem használtam"),
                    l.span(self.limits.days),
                    days,
                    SPANS.len(),
                    slider,
                );
                self.limits.days = SPANS[new];
                let size = filter::position(&SIZES, &self.limits.size);
                let new = stops(
                    ui,
                    l.t("Bigger than", "Nagyobb, mint"),
                    &l.size(self.limits.size),
                    size,
                    SIZES.len(),
                    slider,
                );
                self.limits.size = SIZES[new];
            });
        });
    }

    fn story(&self, count: usize) -> (String, String) {
        let l = self.settings.lang;
        if let Some(when) = self.from {
            let ago = lower_first(&l.ago((self.now - when) as f32 / 86_400.0));
            let first = l.t("gathering dust", "porosodik").to_string();
            let Some(scan) = &self.scan else {
                return (first, format!("{}, {ago}", l.things(count)));
            };
            let n = l.count(scan.progress.files.load(Relaxed));
            let second = match l {
                Lang::En => format!("Last looked {ago}. Checking what changed, {n} files so far"),
                Lang::Hu => format!("Legutóbb nézve: {ago}. Frissítem, eddig {n} fájl"),
            };
            return (first, second);
        }
        if let Some(scan) = &self.scan {
            let n = l.count(scan.progress.files.load(Relaxed));
            let place = scan.progress.place.lock().map(|s| s.clone()).unwrap_or_default();
            let files = match l {
                Lang::En => format!("Looking. {n} files so far"),
                Lang::Hu => format!("Keresek. Eddig {n} fájl"),
            };
            return (files, middle(&place, 44));
        }
        let first = l.t("gathering dust", "porosodik").to_string();
        let mut second = l.things(count);
        if self.stopped {
            second = match l {
                Lang::En => format!("{second}, but you stopped early"),
                Lang::Hu => format!("{second}, de leállítottad a keresést"),
            };
        } else if let Some((files, seconds)) = self.took {
            let (n, s) = (l.count(files), l.seconds(seconds));
            second = match l {
                Lang::En => format!("{second}. Checked {n} files in {s}"),
                Lang::Hu => format!("{second}. {n} fájl átnézve {s} alatt"),
            };
        }
        (first, second)
    }

    fn filters(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        ui.horizontal(|ui| {
            let mut counts: HashMap<Kind, usize> = HashMap::new();
            for i in self.items.iter().filter(|i| self.limits.admits(i, self.now)) {
                *counts.entry(i.kind).or_default() += 1;
            }
            for k in Kind::ALL {
                let n = counts.get(&k).copied().unwrap_or(0);
                let on = self.kinds.contains(&k);
                if (n > 0 || on) && chip(ui, &format!("{} {n}", l.kinds(k)), theme::paint(k), on) {
                    if on {
                        self.kinds.remove(&k)
                    } else {
                        self.kinds.insert(k)
                    };
                }
            }
            if !self.kinds.is_empty() && ui.button(l.t("Show all", "Mind")).clicked() {
                self.kinds.clear();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.scan.is_some() {
                    if ui.button(l.t("Stop", "Leállítás")).clicked() {
                        self.stop_scan();
                    }
                } else if ui.button(l.t("Look again", "Új keresés")).clicked() {
                    self.scanned = false;
                    self.opened = ui.input(|i| i.time) - 10.0;
                }
                ui.add(
                    TextEdit::singleline(&mut self.search)
                        .hint_text(RichText::new(l.t("Search", "Keresés")).color(p.quiet))
                        .desired_width(150.0)
                        .margin(Margin::symmetric(11, 8)),
                );
            });
        });
    }

    fn list(&mut self, ui: &mut Ui, found: &[usize]) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, CornerRadius::same(14), p.panel);
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(0.0, 8.0))), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // Heading: tick everything, and pick an order.
            let (head, _) = ui.allocate_exact_size(vec2(rect.width(), 36.0), Sense::hover());
            let id = ui.scope_id();
            let all = !found.is_empty() && found.iter().all(|&i| self.selected.contains(&self.items[i].path));
            let cell = Rect::from_min_size(head.min, vec2(48.0, head.height()));
            let hint = l.t("Select everything shown", "Minden látható kijelölése");
            let r = ui.interact(cell, id.with("all"), Sense::click());
            tick(ui, id.with("all"), cell, all, r.hovered());
            focus_ring(ui, &r, cell.shrink(3.0));
            r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, all, hint));
            if r.on_hover_text(hint).clicked() {
                for &i in found {
                    let path = self.items[i].path.clone();
                    if all {
                        self.selected.remove(&path)
                    } else {
                        self.selected.insert(path)
                    };
                }
            }
            let mut x = head.left() + 50.0;
            for (sort, label) in [
                (Sort::Size, l.t("Largest", "Legnagyobb")),
                (Sort::Used, l.t("Oldest", "Legrégebbi")),
                (Sort::Name, l.t("Name", "Név")),
            ] {
                let on = self.sort == sort;
                let galley = ui.painter().layout_no_wrap(label.into(), theme::bold(14.5), p.ink);
                let cell = Rect::from_min_size(pos2(x, head.top()), vec2(galley.size().x + 18.0, head.height()));
                x = cell.right();
                let r = ui.interact(cell, id.with(label), Sense::click());
                let colour = if on || r.hovered() { p.ink } else { p.quiet };
                let at = cell.center() - galley.size() / 2.0;
                if on {
                    let line =
                        Rect::from_min_size(pos2(at.x, at.y + galley.size().y + 2.0), vec2(galley.size().x, 3.0));
                    ui.painter().rect_filled(line, CornerRadius::same(2), p.lamp);
                }
                ui.painter().galley_with_override_text_color(at, galley, colour);
                focus_ring(ui, &r, cell.shrink(2.0));
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, label));
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.sort = sort;
                }
            }

            const ROW: f32 = 54.0;
            let sorted = self.sorted(found);
            let mut area = ScrollArea::vertical().auto_shrink(false).id_salt("list");
            if let Some(path) = self.scroll_to.take()
                && let Some(n) = sorted.iter().position(|&i| self.items[i].path == path)
            {
                area = area.vertical_scroll_offset((n as f32 * ROW - ui.available_height() / 2.0 + ROW / 2.0).max(0.0));
            }
            self.pointed = None;
            area.show_rows(ui, ROW, sorted.len(), |ui, range| {
                for n in range {
                    self.row(ui, sorted[n], ROW);
                }
            });
        });
    }

    fn row(&mut self, ui: &mut Ui, index: usize, height: f32) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        let item = &self.items[index];
        let id = egui::Id::unique(("row", &item.path));
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let r = ui.interact(rect, id, Sense::click());
        let open_cell = Rect::from_min_max(pos2(rect.right() - 40.0, rect.top()), rect.max);
        let open = ui.interact(open_cell, id.with("open"), Sense::click());
        let on = self.selected.contains(&item.path);
        let lit = r.hovered() || open.hovered() || self.over == Some(index);
        let back = ui.ctx().animate_bool_with_time(id.with("lit"), lit, 0.083);
        if on || back > 0.0 {
            let strength = if on { 0.55 + 0.25 * back } else { 0.4 * back };
            let bar = rect.shrink2(vec2(6.0, 1.0));
            ui.painter().rect_filled(bar, CornerRadius::same(9), p.room.gamma_multiply(strength));
        }
        tick(ui, id, Rect::from_min_size(rect.min, vec2(48.0, height)), on, r.hovered());
        focus_ring(ui, &r, rect.shrink2(vec2(6.0, 1.0)));

        let size = ui.painter().layout_no_wrap(l.size(item.size), theme::black(16.0), p.ink);
        let edge = open_cell.left() - 2.0;
        ui.painter().galley(pos2(edge - size.size().x, rect.center().y - size.size().y / 2.0), size.clone(), p.ink);
        let swatch = Rect::from_center_size(pos2(rect.left() + 56.0, rect.top() + 18.0), vec2(10.0, 10.0));
        ui.painter().rect_filled(swatch, CornerRadius::same(3), theme::paint(item.kind));
        let right = edge - size.size().x - 12.0;
        let name = Rect::from_min_max(pos2(rect.left() + 68.0, rect.top() + 8.0), pos2(right, rect.bottom()));
        fit(ui.painter(), &item.name, name, theme::bold(15.5), p.ink);
        let source = item.store.map(|s| format!(", {s}")).unwrap_or_default();
        let about = format!("{}{source}", l.ago(item.idle_days(self.now)));
        let below = Rect::from_min_max(pos2(rect.left() + 51.0, rect.top() + 29.0), name.max);
        fit(ui.painter(), &about, below, theme::text(13.5), p.quiet);
        if lit || open.has_focus() {
            folder_icon(ui, open_cell.center(), if open.hovered() { p.ink } else { p.quiet });
        }
        focus_ring(ui, &open, open_cell.shrink(4.0));

        let hint = l.t("Show in folder", "Megnyitás a mappában");
        open.widget_info(|| WidgetInfo::labeled(Role::Button, true, hint));
        let label = format!("{}, {}", item.name, l.size(item.size));
        r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, &label));
        let path = item.path.clone();
        if r.hovered() || open.hovered() {
            self.pointed = Some(index);
        }
        let details = format!("{}\n{}", l.evidence(item), path.display());
        if open.on_hover_text(hint).clicked() {
            if !self.demo {
                platform::show_in_folder(&path);
            }
        } else if r.on_hover_text(details).clicked() {
            self.toggle(&path);
        }
    }

    fn nothing(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, CornerRadius::same(14), p.well);
        let filtered = !self.kinds.is_empty() || !self.search.trim().is_empty();
        let text =
            if self.scan.is_some() || (self.items.is_empty() && self.took.is_none() && !self.stopped && !self.demo) {
                dust::motes(&ui.painter_at(rect), rect, p.quiet, self.dust.still);
                l.t(
                    "Looking. Big things land here as they turn up.",
                    "Keresek. A nagy dolgok itt landolnak, ahogy előkerülnek.",
                )
            } else if self.items.is_empty() {
                l.t(
                    "Nothing over 100 MB here. Try another drive or folder.",
                    "Itt semmi sincs 100 MB felett. Próbálj másik meghajtót vagy mappát.",
                )
            } else if filtered {
                l.t("Nothing matches the search and filters.", "Semmi sem felel meg a keresésnek és a szűrőknek.")
            } else {
                l.t(
                    "Nothing is that big and that old. Move a slider to the left.",
                    "Nincs ennyire nagy és ennyire régi. Húzd balra valamelyik csúszkát.",
                )
            };
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(rect.height() * 0.42);
                ui.label(RichText::new(text).font(theme::bold(19.0)));
                if filtered && self.scan.is_none() && !self.items.is_empty() {
                    ui.add_space(4.0);
                    if ui.button(l.t("Clear filters", "Szűrők törlése")).clicked() {
                        self.kinds.clear();
                        self.search.clear();
                    }
                }
            });
        });
    }

    fn footer(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        ui.horizontal(|ui| {
            ui.set_min_height(46.0);
            if self.selected.is_empty() {
                if self.notice.is_some() {
                    self.toast(ui);
                } else {
                    let hint = l.t("Click a block to pick it.", "Kattints egy blokkra a kijelöléshez.");
                    ui.label(RichText::new(hint).size(16.0).color(p.quiet));
                }
                return;
            }
            let picked: Vec<&Item> = self.items.iter().filter(|i| self.selected.contains(&i.path)).collect();
            let total: u64 = picked.iter().map(|i| i.size).sum();
            // Picks the filter hides still count, so say how many there are.
            let hidden = picked.iter().filter(|i| !(self.limits.admits(i, self.now) && self.passes(i))).count();
            let n = picked.len();
            let id = egui::Id::unique("picked");
            let counted = ui.ctx().animate_value_with_time(id, total as f32 / GB as f32, 0.25);
            let settled = (counted - total as f32 / GB as f32).abs() < 0.01;
            let shown = if settled { total } else { (counted as f64 * GB as f64) as u64 };
            ui.label(RichText::new(l.size(shown)).font(theme::black(30.0)));
            let about = match (l, hidden) {
                (Lang::En, 0) => format!("in {} picked", l.things(n)),
                (Lang::En, h) => format!("in {} picked, {h} hidden by the filters", l.things(n)),
                (Lang::Hu, 0) => format!("{n} kijelölt elemben"),
                (Lang::Hu, h) => format!("{n} kijelölt elemben, ebből {h} most nem látszik"),
            };
            ui.label(RichText::new(about).size(16.0).color(p.quiet));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(theme::primary(p, l.t("Remove…", "Eltávolítás…"))).clicked() {
                    self.ask_to_remove();
                }
                if ui.add(theme::beside(l.t("Clear", "Mégsem"))).clicked() {
                    self.selected.clear();
                }
            });
        });
    }

    /// What just happened. It slides in, and large results count up.
    fn toast(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        let Some(notice) = self.notice.clone() else { return };
        let since = ui.input(|i| i.time) - notice.since.unwrap_or(0.0);
        let still = self.dust.still;
        let part = |length: f64| if still { 1.0 } else { arrive((since / length).clamp(0.0, 1.0) as f32) };
        ui.set_opacity(part(0.25));
        ui.add_space(26.0 * (1.0 - part(0.25)));
        let shown = (notice.bytes as f64 * part(0.9) as f64) as u64;
        ui.label(RichText::new(l.size(shown)).font(theme::black(34.0)).color(p.glow));
        ui.label(RichText::new(&notice.text).font(theme::bold(17.0)));
        if notice.bin && ui.add(theme::beside(l.t("Empty the Recycle Bin", "Lomtár ürítése"))).clicked() {
            self.ask_to_empty_bin();
        }
        if since < 0.9 && !still {
            ui.ctx().request_repaint();
        }
    }

    pub fn find_view(&mut self, ui: &mut Ui) {
        if !self.scanned {
            self.welcome(ui);
            return;
        }
        egui::Panel::bottom("footer")
            .frame(egui::Frame::new().inner_margin(Margin { top: 10, ..Margin::ZERO }))
            .show_separator_line(false)
            .show(ui, |ui| self.footer(ui));
        let found = self.found();
        self.summary(ui, &found);
        ui.add_space(4.0);
        self.filters(ui);
        ui.add_space(2.0);

        let rest = ui.available_rect_before_wrap();
        if found.is_empty() {
            ui.scope_builder(egui::UiBuilder::new().max_rect(rest), |ui| self.nothing(ui));
            return;
        }
        let split = rest.right() - LIST_WIDTH - 12.0;
        let left = Rect::from_min_max(rest.min, pos2(split, rest.bottom()));
        let right = Rect::from_min_max(pos2(split + 12.0, rest.top()), rest.max);
        let touched = ui
            .scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
                let shown = Shown {
                    items: &self.items,
                    order: &found,
                    selected: &|i| self.selected.contains(&i.path),
                    hinted: self.pointed,
                    now: self.now,
                    lang: self.settings.lang,
                };
                self.blocks.show(ui, &mut self.dust, &shown)
            })
            .inner;
        if self.over != touched.hovered {
            self.over = touched.hovered;
            ui.ctx().request_repaint();
        }
        if let Some(i) = touched.clicked {
            let path = self.items[i].path.clone();
            self.toggle(&path);
            self.scroll_to = Some(path);
        }
        let before = self.pointed;
        ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| self.list(ui, &found));
        if before != self.pointed {
            ui.ctx().request_repaint();
        }
    }

    pub fn clean_view(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        if !self.asked_spots {
            self.measure_spots(ui.ctx());
        }
        let total: u64 = self.ticked.iter().filter_map(|s| self.spots.get(s)).sum();
        egui::Panel::bottom("clean-footer")
            .frame(egui::Frame::new().inner_margin(Margin { top: 10, ..Margin::ZERO }))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(46.0);
                    if self.notice.is_some() {
                        self.toast(ui);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = match l {
                            Lang::En => format!("Clean up {}", l.size(total)),
                            Lang::Hu => format!("{} felszabadítása", l.size(total)),
                        };
                        if ui.add_enabled(total > 0, theme::primary(p, label)).clicked() {
                            self.ask_to_clean();
                        }
                    });
                });
            });
        ui.add_space(6.0);
        ui.label(
            RichText::new(l.t("Leftovers you won’t miss", "Maradványok, amik nem fognak hiányozni"))
                .font(theme::black(34.0)),
        );
        ui.add_space(8.0);
        let largest = self.spots.values().copied().max().unwrap_or(1).max(1);
        let height = ((ui.available_height() - 5.0 * 8.0) / 6.0).clamp(64.0, 92.0);
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for spot in Spot::ALL {
                let (name, about) = l.spot(spot);
                let size = self.spots.get(&spot).copied();
                let on = self.ticked.contains(&spot);
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
                let id = egui::Id::unique(("spot", spot));
                ui.painter().rect_filled(rect, CornerRadius::same(12), p.panel);
                // The bar behind each row is as long as what's in it, and empties when it's cleaned.
                let share = size.unwrap_or(0) as f32 / largest as f32;
                let grown = ui.ctx().animate_value_with_time(id.with("bar"), share, 0.5);
                if grown > 0.004 {
                    let mut bar = rect;
                    bar.set_width((rect.width() * grown).max(14.0));
                    let fill = if on { p.line } else { p.line.gamma_multiply(0.5) };
                    ui.painter().rect_filled(bar, CornerRadius::same(12), fill);
                }
                if r.hovered() {
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::same(12),
                        Stroke::new(1.5, p.quiet),
                        StrokeKind::Inside,
                    );
                }
                tick(ui, id, Rect::from_min_size(rect.min, vec2(58.0, height)), on, r.hovered());
                focus_ring(ui, &r, rect);
                let x = rect.left() + 60.0;
                let middle = rect.center().y;
                ui.painter().text(pos2(x, middle), Align2::LEFT_BOTTOM, name, theme::bold(18.0), p.ink);
                ui.painter().text(
                    pos2(x, middle + 3.0),
                    Align2::LEFT_TOP,
                    about,
                    theme::text(14.5),
                    p.ink.gamma_multiply(0.8),
                );
                let (text, colour) = match size {
                    None => (l.t("Checking…", "Mérem…").to_string(), p.quiet),
                    Some(0) => (l.t("Clean", "Tiszta").to_string(), p.quiet),
                    Some(s) => (l.size(s), p.ink),
                };
                let at = rect.right_center() - vec2(22.0, 0.0);
                ui.painter().text(at, Align2::RIGHT_CENTER, text, theme::black(23.0), colour);
                r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, name));
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    if on {
                        self.ticked.remove(&spot)
                    } else {
                        self.ticked.insert(spot)
                    };
                }
            }
        });
    }
}

fn full(d: &Drive) -> f32 {
    1.0 - d.free as f32 / d.total.max(1) as f32
}

/// A drive to look in.
fn drive_card(ui: &mut Ui, l: Lang, d: &Drive, on: bool, size: egui::Vec2, grown: f32) -> bool {
    let p = Palette::of(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let round = CornerRadius::same(14);
    ui.painter().rect_filled(rect, round, p.panel);
    if on || r.hovered() {
        let edge = if on { Stroke::new(2.5, p.lamp) } else { Stroke::new(1.5, p.quiet) };
        ui.painter().rect_stroke(rect, round, edge, StrokeKind::Inside);
    }
    let id = egui::Id::unique(("card", &d.root));
    tick(ui, id, Rect::from_min_size(rect.min, vec2(50.0, 58.0)), on, r.hovered());
    let name = if d.label.is_empty() { d.short() } else { format!("{} {}", d.short(), d.label) };
    let line = rect.top() + 29.0;
    let free = l.size(d.free);
    let room = match l {
        Lang::En => format!("{free} free"),
        Lang::Hu => format!("{free} szabad"),
    };
    let room = ui.painter().layout_no_wrap(room, theme::bold(16.0), p.ink);
    let label = Rect::from_min_max(
        pos2(rect.left() + 48.0, line - 12.0),
        pos2(rect.right() - 34.0 - room.size().x, line + 14.0),
    );
    fit(ui.painter(), &name, label, theme::black(20.0), p.ink);
    ui.painter().galley(pos2(rect.right() - 18.0 - room.size().x, line - room.size().y / 2.0), room, p.ink);
    let bar = Rect::from_min_max(
        pos2(rect.left() + 18.0, rect.bottom() - 36.0),
        pos2(rect.right() - 18.0, rect.bottom() - 18.0),
    );
    ui.painter().rect_filled(bar, CornerRadius::same(7), p.well);
    let mut fill = bar;
    fill.set_width((bar.width() * full(d) * grown).max(14.0));
    ui.painter().rect_filled(fill, CornerRadius::same(7), if full(d) > 0.9 { p.danger } else { p.quiet });
    if grown < 1.0 {
        ui.ctx().request_repaint();
    }
    focus_ring(ui, &r, rect);
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, &name));
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default()
}

/// Keeps both ends of a long path.
pub fn middle(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max || max < 12 {
        return s.to_string();
    }
    let head = max / 3;
    let tail = max - head - 1;
    format!("{}…{}", s.chars().take(head).collect::<String>(), s.chars().skip(n - tail).collect::<String>())
}

/// One line in a confirmation.
pub fn brief(ui: &mut Ui, l: Lang, item: &Item, now: i64) {
    let p = Palette::of(ui.ctx());
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::same(3), theme::paint(item.kind));
        ui.label(RichText::new(shorten(&item.name, 42)).font(theme::bold(15.5)))
            .on_hover_text(item.path.display().to_string());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(12.0);
            ui.label(RichText::new(l.size(item.size)).font(theme::bold(15.5)));
            ui.label(RichText::new(l.ago(item.idle_days(now))).color(p.quiet));
        });
    });
}

/// A cancel button for dialogs.
pub fn cancel(ui: &mut Ui, l: Lang) -> bool {
    let fill = Palette::of(ui.ctx()).room;
    ui.add(
        Button::new(RichText::new(l.t("Cancel", "Mégse")).font(theme::bold(16.0)))
            .fill(fill)
            .corner_radius(11)
            .min_size(vec2(0.0, 44.0)),
    )
    .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_paths_keep_both_ends() {
        let s = middle(r"C:\Users\someone\very\long\folder\name\that\goes\on\file.iso", 30);
        assert_eq!(s.chars().count(), 30);
        assert!(s.starts_with(r"C:\Users") && s.ends_with("file.iso"));
        assert_eq!(middle("short", 30), "short");
    }
}
