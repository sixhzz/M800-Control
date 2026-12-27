//! Pecas da interface: textos, botoes, chaves, controles deslizantes e campos.
use eframe::egui::*;
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x13, 0x15, 0x17);
pub const SIDE: Color32 = Color32::from_rgb(0x0F, 0x11, 0x12);
pub const CARD: Color32 = Color32::from_rgb(0x1C, 0x1F, 0x22);
pub const FIELD: Color32 = Color32::from_rgb(0x27, 0x2B, 0x2F);
pub const HOVER: Color32 = Color32::from_rgb(0x32, 0x37, 0x3C);
pub const LINE: Color32 = Color32::from_rgb(0x3A, 0x40, 0x46);
pub const MUTED: Color32 = Color32::from_rgb(0x9A, 0xA4, 0xAB);
pub const TEXT: Color32 = Color32::from_rgb(0xE9, 0xED, 0xEF);
pub const ACCENT: Color32 = Color32::from_rgb(0x5B, 0xD6, 0xC0);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x0C, 0x1F, 0x1B);
pub const LOW: Color32 = Color32::from_rgb(0xF0, 0x8A, 0x5B);

pub fn setup(ctx: &Context) {
    let mut f = FontDefinitions::default();
    let mut bold = vec![];
    for (name, file) in [("semi", "seguisb.ttf"), ("texto", "segoeui.ttf"), ("simbolos", "seguisym.ttf")] {
        let Ok(b) = std::fs::read(format!(r"C:\Windows\Fonts\{file}")) else { continue };
        f.font_data.insert(name.into(), Arc::new(FontData::from_owned(b)));
        bold.push(name.to_string());
    }
    let base = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let normal = bold.iter().filter(|n| *n != "semi").chain(&base).cloned().collect();
    f.families.insert(FontFamily::Proportional, normal);
    f.families.insert(FontFamily::Name("b".into()), bold.into_iter().chain(base).collect());
    ctx.set_fonts(f);
    ctx.set_theme(Theme::Dark);
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = Vec2::ZERO;
        s.spacing.button_padding = vec2(12.0, 8.0);
        s.spacing.interact_size.y = 0.0;
        s.spacing.menu_margin = Margin::same(4);
        s.spacing.combo_height = 340.0;
        s.interaction.selectable_labels = false;
        s.spacing.scroll.floating_width = 5.0;
        s.spacing.scroll.foreground_color = false;
        s.spacing.scroll.dormant_handle_opacity = 1.0;
        s.animation_time = 0.08;
        s.text_styles.values_mut().for_each(|f| *f = font(14.0, false));
        let v = &mut s.visuals;
        v.override_text_color = Some(TEXT);
        v.disabled_alpha = 0.45;
        v.panel_fill = BG;
        v.window_fill = FIELD;
        v.window_stroke = Stroke::new(1.0_f32, LINE);
        v.menu_corner_radius = 8.into();
        v.popup_shadow = Shadow::NONE;
        v.selection.bg_fill = Color32::from_rgb(0x2F, 0x6B, 0x61);
        v.selection.stroke = Stroke::new(1.0_f32, TEXT);
        v.text_cursor.stroke = Stroke::new(1.5_f32, TEXT);
        for (w, c) in [(&mut v.widgets.inactive, FIELD), (&mut v.widgets.hovered, HOVER), (&mut v.widgets.active, HOVER), (&mut v.widgets.open, HOVER)] {
            w.weak_bg_fill = c;
            w.bg_fill = c;
            w.bg_stroke = Stroke::NONE;
            w.fg_stroke = Stroke::new(1.5_f32, MUTED);
            w.corner_radius = 7.into();
            w.expansion = 0.0;
        }
        v.widgets.inactive.bg_fill = LINE; // barra de rolagem
    });
}

pub fn font(size: f32, bold: bool) -> FontId {
    FontId::new(size, if bold { FontFamily::Name("b".into()) } else { FontFamily::Proportional })
}
pub fn gal(ui: &Ui, s: &str, size: f32, bold: bool, c: Color32, w: f32) -> Arc<Galley> {
    ui.painter().layout(s.to_owned(), font(size, bold), c, w)
}
pub fn one_line(ui: &Ui, s: &str, size: f32, bold: bool, c: Color32, w: f32) -> Arc<Galley> {
    let mut j = text::LayoutJob::simple_singleline(s.to_owned(), font(size, bold), c);
    j.wrap = text::TextWrapping::truncate_at_width(w);
    ui.painter().layout_job(j)
}
pub fn text(ui: &mut Ui, s: &str, size: f32, bold: bool, c: Color32) -> Response {
    let g = gal(ui, s, size, bold, c, ui.available_width());
    ui.add(Label::new(g))
}
pub fn h(ui: &mut Ui, s: &str) -> Response {
    text(ui, s, 15.0, true, TEXT)
}
pub fn sub(ui: &mut Ui, s: &str) -> Response {
    ui.add_space(2.0);
    text(ui, s, 13.0, false, MUTED)
}
/// Identificador fixo para leitores de tela e para o teste automatico.
pub fn aid(r: &Response, id: &str) {
    r.ctx.accesskit_node_builder(r.id, |n| n.set_author_id(id.to_string()));
}
pub fn focus_ring(ui: &Ui, r: &Response) {
    if r.has_focus() {
        ui.painter().rect_stroke(r.rect.expand(2.0), 8, Stroke::new(1.5_f32, ACCENT), StrokeKind::Outside);
    }
}

pub fn button_named(ui: &mut Ui, label: &str, name: &str, primary: bool, pad: Vec2) -> Response {
    let g = gal(ui, label, 14.0, primary, if primary { ON_ACCENT } else { TEXT }, f32::INFINITY);
    let (rect, r) = ui.allocate_exact_size(g.size() + pad * 2.0, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
    let fill = if primary { ACCENT } else { FIELD };
    ui.painter().rect_filled(rect, 7, if r.hovered() { fill.gamma_multiply(0.82) } else { fill });
    ui.painter().galley(rect.min + pad, g, TEXT);
    focus_ring(ui, &r);
    r.on_hover_cursor(CursorIcon::PointingHand)
}
pub fn button(ui: &mut Ui, label: &str) -> Response {
    button_named(ui, label, label, false, vec2(14.0, 8.0))
}
pub fn primary(ui: &mut Ui, label: &str) -> Response {
    button_named(ui, label, label, true, vec2(14.0, 8.0))
}
fn radio_info(ui: &Ui, r: &Response, on: bool, name: &str) {
    r.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, ui.is_enabled(), on, name));
}
/// Opcao em forma de pilula.
pub fn seg(ui: &mut Ui, label: &str, on: bool) -> bool {
    let g = gal(ui, label, 14.0, on, if on { ON_ACCENT } else { TEXT }, f32::INFINITY);
    let (rect, r) = ui.allocate_exact_size(g.size() + vec2(28.0, 14.0), Sense::click());
    radio_info(ui, &r, on, label);
    ui.painter().rect_filled(rect, 7, if on { ACCENT } else if r.hovered() { HOVER } else { FIELD });
    ui.painter().galley(rect.min + vec2(14.0, 7.0), g, TEXT);
    focus_ring(ui, &r);
    r.on_hover_cursor(CursorIcon::PointingHand).clicked() && !on
}
/// Grupo de pilulas que quebra linha. Devolve o valor escolhido.
pub fn segs<T: PartialEq + Copy>(ui: &mut Ui, opts: &[(String, T)], now: Option<T>) -> Option<T> {
    let mut pick = None;
    wrap(ui, |ui| {
        for (l, v) in opts {
            if seg(ui, l, now == Some(*v)) {
                pick = Some(*v);
            }
        }
    });
    pick
}
pub fn wrap(ui: &mut Ui, f: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        ui.horizontal_wrapped(f);
    });
}
/// Linha de lista com marca de escolhido.
pub fn pick(ui: &mut Ui, label: &str, name: &str, on: bool) -> bool {
    let w = ui.available_width();
    let g = gal(ui, label, 14.0, on, TEXT, w - 24.0 - if on { 17.0 } else { 0.0 });
    let (rect, r) = ui.allocate_exact_size(vec2(w, g.size().y + 16.0), Sense::click());
    radio_info(ui, &r, on, name);
    if on || r.hovered() {
        ui.painter().rect_filled(rect, 6, FIELD);
    }
    if on {
        let p = pos2(rect.right() - 23.0, rect.center().y - 4.0);
        ui.painter().line(vec![p + vec2(0.0, 4.0), p + vec2(4.0, 8.0), p + vec2(11.0, 0.0)], Stroke::new(2.0_f32, ACCENT));
    }
    ui.painter().galley(rect.min + vec2(12.0, 8.0), g, TEXT);
    focus_ring(ui, &r);
    ui.add_space(2.0);
    r.on_hover_cursor(CursorIcon::PointingHand).clicked() && !on
}
pub fn toggle(ui: &mut Ui, on: bool, name: &str) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), on, name));
    let t = ui.ctx().animate_bool(r.id, on);
    ui.painter().rect_filled(rect, 11, if on { ACCENT } else { LINE });
    ui.painter().circle_filled(pos2(rect.left() + 11.0 + 18.0 * t, rect.center().y), 8.0, if on { ON_ACCENT } else { Color32::from_rgb(0xC9, 0xD0, 0xD4) });
    focus_ring(ui, &r);
    r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Setas do teclado sobre o item em foco: -1, 0 ou 1.
pub fn arrows(ui: &Ui, r: &Response) -> i32 {
    if !r.has_focus() {
        return 0;
    }
    let filter = EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
    ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
    ui.input(|i| {
        let n = |k| i.num_presses(k) as i32;
        n(Key::ArrowRight) + n(Key::ArrowUp) - n(Key::ArrowLeft) - n(Key::ArrowDown)
    })
}
pub fn slider(ui: &mut Ui, name: &str, (min, max, step): (i32, i32, i32), val: i32) -> Option<i32> {
    let (rect, r) = ui.allocate_exact_size(vec2(240.0, 26.0), Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::slider(ui.is_enabled(), val.into(), name));
    let (a, w) = (rect.left() + 8.0, rect.width() - 16.0);
    let mut v = val + arrows(ui, &r) * step;
    if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked() || r.is_pointer_button_down_on()) {
        let f = ((p.x - a) / w).clamp(0.0, 1.0);
        v = min + (f * (max - min) as f32 / step as f32).round() as i32 * step;
    }
    v = v.clamp(min, max);
    let x = a + w * (v - min) as f32 / (max - min) as f32;
    let track = Rect::from_center_size(rect.center(), vec2(rect.width(), 4.0));
    ui.painter().rect_filled(track, 2, LINE);
    ui.painter().rect_filled(track.with_max_x(x), 2, ACCENT);
    ui.painter().circle_filled(pos2(x, rect.center().y), 8.0, TEXT);
    focus_ring(ui, &r);
    (v != val).then_some(v)
}

pub struct Field<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub value: &'a str,
    pub w: f32,
    pub max: usize,
    pub epoch: u64,
}
pub struct FieldOut {
    pub r: Response,
    /// Texto a cada letra digitada.
    pub changed: Option<String>,
    /// Texto ao terminar (Enter ou sair do campo).
    pub done: Option<String>,
}
pub fn field_id(id: &str) -> Id {
    Id::new(("campo", id))
}
pub fn field(ui: &mut Ui, f: Field) -> FieldOut {
    field_with(ui, f, FIELD, font(14.0, false), Align::Min)
}
pub fn field_with(ui: &mut Ui, f: Field, bg: Color32, font: FontId, align: Align) -> FieldOut {
    let id = field_id(f.id);
    let kept = ui.data(|d| d.get_temp::<(u64, String)>(id)).filter(|k| k.0 == f.epoch && ui.memory(|m| m.has_focus(id)));
    let mut buf = kept.map_or(f.value.to_owned(), |k| k.1);
    let bar = ui.painter().add(Shape::Noop);
    let r = ui.add(
        TextEdit::singleline(&mut buf).id(id).font(font).text_color(TEXT).frame(false).margin(Margin::symmetric(8, 6)).desired_width(f.w - 16.0).char_limit(f.max).horizontal_align(align),
    );
    let line = if r.has_focus() { Stroke::new(1.0_f32, ACCENT) } else { Stroke::NONE };
    ui.painter().set(bar, epaint::RectShape::new(r.rect, 7, bg, line, StrokeKind::Inside));
    let set = ui.input(|i| {
        let mut l = i.accesskit_action_requests(id, accesskit::Action::SetValue);
        l.find_map(|a| if let Some(accesskit::ActionData::Value(v)) = &a.data { Some(v.to_string()) } else { None })
    });
    ui.ctx().accesskit_node_builder(id, |n| {
        n.set_label(f.name);
        n.set_author_id(f.id);
        n.add_action(accesskit::Action::SetValue);
    });
    let away = !ui.input(|i| i.focused) && r.has_focus() && buf != f.value;
    let (mut changed, mut done) = (r.changed().then(|| buf.clone()), (r.lost_focus() || away).then(|| buf.clone()));
    if let Some(v) = set {
        buf = v.clone();
        (changed, done) = (Some(v.clone()), Some(v));
    }
    ui.data_mut(|d| d.insert_temp(id, (f.epoch, buf)));
    FieldOut { r, changed, done }
}
pub fn select_all(ctx: &Context, id: &str, len: usize) {
    let id = field_id(id);
    let mut s = TextEdit::load_state(ctx, id).unwrap_or_default();
    let range = text::CCursorRange::two(text::CCursor::new(0), text::CCursor::new(len));
    s.cursor.set_char_range(Some(range));
    s.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}

// ---------------------------------------------------------------- arrumacao
pub fn card(ui: &mut Ui, pad: (i8, i8), f: impl FnOnce(&mut Ui)) {
    Frame::new().fill(CARD).corner_radius(10).inner_margin(Margin::symmetric(pad.0, pad.1)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        f(ui);
    });
    ui.add_space(12.0);
}
/// Dois quadros lado a lado com a mesma altura.
pub fn pair(ui: &mut Ui, fill: Color32, pad: Vec2, l: impl FnOnce(&mut Ui), r: impl FnOnce(&mut Ui)) {
    let (top, w) = (ui.cursor().min, (ui.available_width() - 12.0) / 2.0);
    let bars = [ui.painter().add(Shape::Noop), ui.painter().add(Shape::Noop)];
    let at = |i: usize| top + vec2((w + 12.0) * i as f32, 0.0);
    let mut side = |i: usize, f: Box<dyn FnOnce(&mut Ui) + '_>| {
        let area = Rect::from_min_size(at(i) + pad, vec2(w - pad.x * 2.0, 4000.0));
        let mut c = ui.new_child(UiBuilder::new().id_salt(i).max_rect(area).layout(Layout::top_down(Align::Min)));
        f(&mut c);
        c.min_rect().height()
    };
    let hh = side(0, Box::new(l)).max(side(1, Box::new(r))) + pad.y * 2.0;
    for (i, b) in bars.into_iter().enumerate() {
        ui.painter().set(b, Shape::rect_filled(Rect::from_min_size(at(i), vec2(w, hh)), 9, fill));
    }
    ui.allocate_rect(Rect::from_min_size(top, vec2(ui.available_width(), hh)), Sense::hover());
}
/// Linha com itens a direita (na ordem inversa) e o ultimo ocupando o resto.
pub fn split(ui: &mut Ui, f: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    ui.allocate_ui_with_layout(vec2(w, 32.0), Layout::right_to_left(Align::Center), f);
}
/// Titulo e explicacao a esquerda, controle de largura `rw` a direita.
pub fn row(ui: &mut Ui, title: &str, note: &str, rw: f32, last: bool, right: impl FnOnce(&mut Ui)) {
    let (top, w) = (ui.cursor().min, ui.available_width());
    let lw = w - rw - 16.0;
    let t = gal(ui, title, 15.0, true, TEXT, lw);
    let n = gal(ui, note, 13.0, false, MUTED, lw);
    let lh = t.size().y + if note.is_empty() { 0.0 } else { n.size().y + 2.0 };
    let key = Id::new(("linha", title));
    let rh = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(22.0);
    let hh = lh.max(rh);
    let area = Rect::from_min_size(pos2(top.x + lw + 16.0, top.y + (hh - rh) / 2.0), vec2(rw, rh));
    // o controle vem antes do texto para leitores de tela acharem primeiro o que da para mudar
    let mut c = ui.new_child(UiBuilder::new().id_salt(title).max_rect(area).layout(Layout::top_down(Align::Min)));
    right(&mut c);
    let real = c.min_rect().height();
    if (real - rh).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(key, real));
        ui.ctx().request_repaint();
    }
    let area = Rect::from_min_size(pos2(top.x, top.y + (hh - lh) / 2.0), vec2(lw, lh));
    let mut c = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min)));
    c.add(Label::new(t));
    if !note.is_empty() {
        c.add_space(2.0);
        c.add(Label::new(n));
    }
    ui.allocate_rect(Rect::from_min_size(top, vec2(w, hh)), Sense::hover());
    if !last {
        ui.add_space(18.0);
    }
}
