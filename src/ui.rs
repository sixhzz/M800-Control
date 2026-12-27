//! As sete telas do programa. A janela so existe depois de aberta pela primeira vez.
use crate::actions::{self, GROUPS, NAMES};
use crate::device::{hex, wide, Config, RATES_HZ};
use crate::engine::{autostart, Engine, TEST_NAMES};
use crate::input::{self, pointer, Capture};
use crate::store::Macro;
use crate::widgets::*;
use crate::{art, tray};
use chrono::{Local, TimeDelta};
use eframe::egui::{self, *};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::path::PathBuf;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// Janela aberta agora, se houver.
static CTX: Mutex<Option<Context>> = Mutex::new(None);
/// Posicao e tamanho ao fechar, para reabrir no mesmo lugar.
static PLACE: Mutex<Option<(Pos2, Vec2, bool)>> = Mutex::new(None);
pub fn repaint() {
    if let Some(c) = CTX.lock().unwrap().as_ref() {
        c.request_repaint();
    }
}
const TITLES: [&str; 7] = ["Botões", "Sensor", "Macros", "Perfis", "Bateria", "Teste", "Ajustes"];
const COLORS: [u32; 15] = [0xFF0000, 0xFF5000, 0xFFA000, 0xFFFF00, 0x80FF00, 0x00FF00, 0x00FF90, 0x00FFFF, 0x0080FF, 0x0000FF, 0x8000FF, 0xFF00FF, 0xFF0070, 0xFF8080, 0xFFFFFF];
const MODES: [(&str, &str); 4] = [("once", "Uma vez"), ("count", "Várias vezes"), ("hold", "Enquanto segurar"), ("toggle", "Liga e desliga")];
/// Lado (1 = direita), altura da etiqueta e ponto no desenho.
const CALLOUTS: [(usize, f32, f32, f32); 7] = [(0, 70.0, 252.0, 124.0), (1, 40.0, 386.0, 104.0), (1, 116.0, 329.0, 113.0), (0, 286.0, 210.0, 279.0), (0, 190.0, 207.0, 213.0), (1, 192.0, 327.0, 171.0), (1, 374.0, 334.0, 400.0)];

#[derive(Clone, Copy)]
enum Ask {
    DelProfile,
    DelMacro,
    Restore,
    Calib,
}
/// Coisas demoradas ou que abrem janelas: rodam depois de soltar o nucleo.
enum Later {
    Export,
    Import,
    Program,
    Windows(Box<dyn FnOnce()>),
}
enum Leave {
    Page(usize),
    Hide,
}
struct Shots {
    dir: PathBuf,
    page: usize,
    wait: f64,
    asked: bool,
}
struct App {
    e: Arc<Mutex<Engine>>,
    hwnd: isize,
    ask: Option<Ask>,
    later: Vec<Later>,
    /// Sai da tela um quadro depois, para o campo em edicao gravar antes.
    leave: Option<(Leave, u8)>,
    closing: bool,
    art: Option<((u32, usize, Option<usize>), TextureHandle)>,
    icons: Option<(f32, Vec<TextureHandle>)>,
    hover: Option<usize>,
    fire: [String; 2],
    delay: String,
    apps: Vec<(String, String)>,
    app: String,
    apps_open: bool,
    shots: Option<Shots>,
}

/// Mostra a janela e volta quando ela for fechada.
pub fn run(e: Arc<Mutex<Engine>>, shots: Option<PathBuf>) -> eframe::Result {
    let place = PLACE.lock().unwrap().take();
    let mut v = ViewportBuilder::default().with_title("M800 Control").with_inner_size([1244.0, 761.0]).with_min_inner_size([1044.0, 601.0]).with_icon(IconData::default()).with_active(shots.is_none());
    if let Some((at, size, max)) = place {
        v = v.with_position(at).with_inner_size(size).with_maximized(max);
    }
    let opt = eframe::NativeOptions { viewport: v, centered: place.is_none(), ..Default::default() };
    let make = move |cc: &eframe::CreationContext| {
        setup(&cc.egui_ctx);
        cc.egui_ctx.send_viewport_cmd(ViewportCommand::SetTheme(SystemTheme::Dark));
        let hwnd = match cc.window_handle()?.as_raw() {
            RawWindowHandle::Win32(w) => w.hwnd.get(),
            _ => 0,
        };
        set_icon(hwnd);
        tray::MAIN.store(hwnd, SeqCst);
        *CTX.lock().unwrap() = Some(cc.egui_ctx.clone());
        e.lock().unwrap().set_visible(true);
        let shots = shots.map(|dir| Shots { dir, page: 0, wait: 4.0, asked: false });
        let app = App { e, hwnd, ask: None, later: vec![], leave: None, closing: false, art: None, icons: None, hover: None, fire: ["3".into(), "60".into()], delay: "30".into(), apps: vec![], app: String::new(), apps_open: false, shots };
        Ok(Box::new(app) as Box<dyn eframe::App>)
    };
    eframe::run_native("M800 Control", opt, Box::new(make))
}
fn set_icon(hwnd: isize) {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    // SAFETY: icone 1 do proprio executavel; o Windows cuida da vida dele.
    unsafe {
        for (kind, n) in [(ICON_BIG, 32), (ICON_SMALL, 16)] {
            let i = LoadImageW(GetModuleHandleW(std::ptr::null()), 1 as _, IMAGE_ICON, n, n, LR_SHARED);
            SendMessageW(hwnd as _, WM_SETICON, kind as usize, i as isize);
        }
    }
}
/// Janela padrao do Windows para abrir ou salvar. Atalhos (.lnk) sao mantidos como atalhos.
fn choose(owner: isize, filter: &str, save_as: Option<&str>) -> Option<PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let mut file = vec![0u16; 4096];
    if let Some(n) = save_as {
        file.iter_mut().zip(n.encode_utf16().take(200)).for_each(|(d, c)| *d = c);
    }
    let (filter, ext) = (wide(&format!("{}\0", filter.replace('|', "\0"))), wide("m800"));
    // SAFETY: estrutura zerada e valida; todos os textos vivem ate o fim da chamada.
    let ok = unsafe {
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = owner as _;
        o.lpstrFilter = filter.as_ptr();
        o.lpstrFile = file.as_mut_ptr();
        o.nMaxFile = file.len() as u32;
        o.Flags = OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_HIDEREADONLY;
        if save_as.is_some() {
            o.lpstrDefExt = ext.as_ptr();
            o.Flags |= OFN_OVERWRITEPROMPT;
            GetSaveFileNameW(&mut o)
        } else {
            o.Flags |= OFN_FILEMUSTEXIST | OFN_NODEREFERENCELINKS;
            GetOpenFileNameW(&mut o)
        }
    };
    let n = file.iter().position(|c| *c == 0)?;
    (ok != 0).then(|| String::from_utf16_lossy(&file[..n]).into())
}
const PROFILE_FILES: &str = "Perfil do M800 Control|*.m800|";

impl eframe::App for App {
    /// O teste automatico nao depende de qual janela esta na frente.
    #[cfg(feature = "teste")]
    fn raw_input_hook(&mut self, _: &Context, raw: &mut RawInput) {
        raw.focused = true;
    }
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        let arc = self.e.clone();
        let mut g = arc.lock().unwrap();
        self.leaving(ctx, &mut g);
        self.capture(ctx, &g);
        self.sidebar(ctx, &mut g);
        let area = Frame::new().fill(BG).inner_margin(Margin { left: 24, right: 14, top: 22, bottom: 0 });
        CentralPanel::default().frame(area).show(ctx, |ui| {
            self.header(ui, &mut g);
            if g.page == 0 {
                return self.buttons(ui, &mut g);
            }
            ScrollArea::vertical().id_salt(g.page).auto_shrink(false).show(ui, |ui| {
                let w = ui.available_width() - 14.0;
                ui.set_max_width(w);
                match g.page {
                    1 => self.sensor(ui, &mut g),
                    2 => self.macros(ui, &mut g),
                    3 => self.profiles(ui, &mut g),
                    4 => self.battery(ui, &mut g),
                    5 => test_page(ui, &mut g),
                    _ => self.settings(ui, &mut g),
                }
                ui.add_space(6.0);
            });
        });
        self.question(ctx, &mut g);
        self.keys(ctx, &mut g);
        self.finish(g);
    }
    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        BG.to_normalized_gamma_f32()
    }
}

impl App {
    // ------------------------------------------------------------ estrutura
    fn leaving(&mut self, ctx: &Context, e: &mut Engine) {
        if !self.closing && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.go_away(ctx, Leave::Hide);
        }
        match self.leave.take() {
            Some((l, n)) if n > 0 => {
                self.leave = Some((l, n - 1));
                ctx.request_repaint();
            }
            Some((Leave::Page(p), _)) => {
                e.go(p);
                if p == 3 {
                    self.apps = input::open_apps();
                }
            }
            Some((Leave::Hide, _)) => {
                // a janela e desfeita por inteiro: escondida, ela continuaria gastando memoria e processador
                self.closing = true;
                *PLACE.lock().unwrap() = ctx.input(|i| {
                    let v = i.viewport();
                    Some((v.outer_rect?.min, v.inner_rect?.size(), v.maximized == Some(true)))
                });
                tray::MAIN.store(0, SeqCst);
                *CTX.lock().unwrap() = None;
                e.hidden_by_user();
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            None => {}
        }
    }
    fn go_away(&mut self, ctx: &Context, l: Leave) {
        ctx.memory_mut(|m| {
            if let Some(f) = m.focused() {
                m.surrender_focus(f);
            }
        });
        self.leave = Some((l, 2));
        ctx.request_repaint();
    }
    /// Teclas vao para a gravacao ou para o campo de atalho so com a janela em primeiro plano.
    fn keys(&mut self, ctx: &Context, e: &mut Engine) {
        let front = ctx.input(|i| i.focused);
        if e.rec.is_some() {
            if !front {
                e.stop_rec();
            }
        } else {
            let on = front && ctx.memory(|m| m.has_focus(Id::new("atalho")));
            input::set_capture(if on { Capture::Shortcut } else { Capture::Off });
        }
    }
    fn finish(&mut self, g: MutexGuard<Engine>) {
        let (name, json) = (g.cur().name.clone(), g.export());
        drop(g);
        for l in std::mem::take(&mut self.later) {
            let say = |m: &str| self.e.lock().unwrap().say(m);
            match l {
                Later::Windows(f) => f(),
                Later::Export => {
                    let file: String = name.chars().filter(|c| !r#"\/:*?"<>|"#.contains(*c) && !c.is_control()).collect();
                    if let Some(p) = choose(self.hwnd, PROFILE_FILES, Some(&format!("{file}.m800"))) {
                        match std::fs::write(p, &json) {
                            Ok(()) => say("Perfil exportado"),
                            Err(x) => say(&format!("Não foi possível salvar o arquivo: {x}")),
                        }
                    }
                }
                Later::Import => {
                    if let Some(p) = choose(self.hwnd, PROFILE_FILES, None) {
                        let r = std::fs::read_to_string(p).map_err(|_| "Não foi possível ler o arquivo.");
                        let r = r.and_then(|t| self.e.lock().unwrap().import(&t));
                        say(r.err().unwrap_or("Perfil importado"));
                    }
                }
                Later::Program => {
                    if let Some(p) = choose(self.hwnd, "Programas|*.exe;*.lnk|Todos os arquivos|*.*|", None) {
                        let mut e = self.e.lock().unwrap();
                        let b = e.sel;
                        e.set_button(b, &format!("run:{}", p.display()));
                    }
                }
            }
        }
    }
    /// Uso interno: salva uma imagem de cada tela e encerra.
    fn capture(&mut self, ctx: &Context, e: &Engine) {
        let Some(s) = &mut self.shots else { return };
        ctx.request_repaint_after(Duration::from_millis(50));
        let img = ctx.input(|i| i.events.iter().find_map(|x| if let Event::Screenshot { image, .. } = x { Some(image.clone()) } else { None }));
        if let Some(i) = img {
            let _ = std::fs::create_dir_all(&s.dir);
            art::save_png(&s.dir.join(format!("tela{}.png", s.page)), i.width() as u32, i.height() as u32, i.as_raw());
            s.page += 1;
            s.asked = false;
            s.wait = ctx.input(|i| i.time) + 0.4;
            if s.page == 7 {
                std::process::exit(0);
            }
            let l = Leave::Page(s.page);
            self.go_away(ctx, l);
        } else if !s.asked && e.page == s.page && ctx.input(|i| i.time) > s.wait {
            s.asked = true;
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(UserData::default()));
        }
    }
    fn question(&mut self, ctx: &Context, e: &mut Engine) {
        let Some(a) = self.ask else { return };
        let text_of = match a {
            Ask::DelProfile => format!("Excluir o perfil \"{}\"?", e.cur().name),
            Ask::DelMacro => format!("Excluir a macro \"{}\"? Os botões que usam ela voltam à função de fábrica.", e.st.macros.get(e.mac).map_or("", |m| &m.name)),
            Ask::Restore => format!("Voltar o perfil \"{}\" para a configuração original do mouse e os botões para a função de fábrica?", e.cur().name),
            Ask::Calib => "Recomeçar a calibragem? A medição feita até agora será apagada.".into(),
        };
        let mut yes = None;
        let frame = Frame::new().fill(CARD).corner_radius(10).inner_margin(24).stroke(Stroke::new(1.0_f32, LINE));
        let m = Modal::new(Id::new("pergunta")).frame(frame).show(ctx, |ui| {
            ui.set_width(400.0);
            text(ui, &text_of, 14.0, false, TEXT);
            ui.add_space(20.0);
            split(ui, |ui| {
                if button(ui, "Não").clicked() {
                    yes = Some(false);
                }
                ui.add_space(8.0);
                if primary(ui, "Sim").clicked() {
                    yes = Some(true);
                }
            });
        });
        if m.should_close() {
            yes = yes.or(Some(false));
        }
        match (yes, a) {
            (None, _) => return,
            (Some(false), _) => {}
            (_, Ask::DelProfile) => e.profile_del(),
            (_, Ask::DelMacro) => e.macro_del(),
            (_, Ask::Restore) => e.restore(),
            (_, Ask::Calib) => e.cal_restart(),
        }
        self.ask = None;
    }

    fn sidebar(&mut self, ctx: &Context, e: &mut Engine) {
        let scale = ctx.pixels_per_point();
        if self.icons.as_ref().is_none_or(|i| i.0 != scale) {
            let l = (0..7).map(|i| {
                let (w, h, d) = art::icon(i, scale);
                ctx.load_texture(format!("icone{i}"), ColorImage::from_rgba_premultiplied([w, h], &d), TextureOptions::LINEAR)
            });
            self.icons = Some((scale, l.collect()));
        }
        let frame = Frame::new().fill(SIDE).inner_margin(Margin { left: 14, right: 14, top: 22, bottom: 20 });
        SidePanel::left("menu").exact_width(208.0).resizable(false).show_separator_line(false).frame(frame).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    text(ui, "M800 Control", 18.0, true, TEXT);
                    sub(ui, "Delux M800 Ultra");
                });
            });
            ui.add_space(26.0);
            for (k, title) in TITLES.iter().enumerate() {
                let on = e.page == k;
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
                r.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, on, *title));
                aid(&r, &format!("Nav{k}"));
                let c = if on || r.hovered() { TEXT } else { MUTED };
                if on {
                    ui.painter().rect_filled(rect, 7, FIELD);
                }
                let icon = Rect::from_min_size(rect.min + vec2(9.0, 8.0), Vec2::splat(20.0));
                ui.painter().image(self.icons.as_ref().unwrap().1[k].id(), icon, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), c);
                let g = gal(ui, title, 14.0, on, c, 200.0);
                ui.painter().galley(pos2(rect.left() + 40.0, rect.center().y - g.size().y / 2.0), g, c);
                focus_ring(ui, &r);
                if r.on_hover_cursor(CursorIcon::PointingHand).clicked() && !on {
                    self.go_away(ctx, Leave::Page(k));
                }
                ui.add_space(2.0);
            }
            let all = ui.max_rect();
            let area = Rect::from_min_max(pos2(all.left() + 12.0, all.bottom() - 78.0), pos2(all.right() - 8.0, all.bottom()));
            let mut ui = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min)));
            aid(&text(&mut ui, &pct(e), 30.0, true, TEXT), "SideBattery");
            ui.add_space(4.0);
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), Sense::hover());
            ui.painter().rect_filled(bar, 2.5, Color32::from_rgb(0x2B, 0x30, 0x34));
            let c = if e.pct > 0 && e.pct <= 20 && !e.charging { LOW } else { ACCENT };
            ui.painter().rect_filled(bar.with_max_x(bar.left() + bar.width() * e.pct as f32 / 100.0), 2.5, c);
            ui.add_space(6.0);
            aid(&sub(&mut ui, e.side_state()), "SideState");
        });
    }
    fn header(&mut self, ui: &mut Ui, e: &mut Engine) {
        let names: Vec<String> = e.st.profiles.iter().map(|p| p.name.clone()).collect();
        let w = ui.available_width() - 14.0;
        let (area, _) = ui.allocate_exact_size(vec2(w, 54.0), Sense::hover());
        let mut left = ui.new_child(UiBuilder::new().max_rect(area.with_max_x(area.right() - 290.0)).layout(Layout::top_down(Align::Min)));
        aid(&text(&mut left, TITLES[e.page], 24.0, true, TEXT), "PageTitle");
        aid(&sub(&mut left, &e.status), "Status");
        let mut right = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)));
        right.scope(|ui| {
            let mut to = None;
            let c = combo(ui, "perfil", 210.0, &names[e.st.active], |ui| {
                for (i, n) in names.iter().enumerate() {
                    if option(ui, n, i == e.st.active) {
                        to = Some(i);
                    }
                }
            });
            ui.ctx().accesskit_node_builder(c.response.id, |n| n.set_label("Perfil em uso"));
            if let Some(i) = to.filter(|i| *i != e.st.active) {
                e.switch(i);
            }
            ui.add_space(10.0);
            text(ui, "Perfil", 14.0, false, MUTED);
        });

        ui.add_space(16.0);
    }

    // ------------------------------------------------------------ botoes
    fn buttons(&mut self, ui: &mut Ui, e: &mut Engine) {
        let all = ui.available_rect_before_wrap();
        let all = all.with_max_x(all.right() - 14.0).with_max_y(all.bottom() - 18.0);
        let panel = all.with_min_x(all.right() - 324.0);
        let left = all.with_max_x(panel.left() - 20.0);
        let s = (left.width() / art::ART_W).min(left.height() / art::ART_H).min(1.23);
        let canvas = Rect::from_center_size(left.center(), vec2(art::ART_W, art::ART_H) * s);
        let at = |x: f32, y: f32| canvas.min + vec2(x, y) * s;

        let scale = s * ui.ctx().pixels_per_point();
        let key = (scale.to_bits(), e.sel, self.hover.filter(|x| *x != e.sel));
        if self.art.as_ref().is_none_or(|a| a.0 != key) {
            let (w, h, d) = art::mouse(scale, key.1, key.2);
            self.art = Some((key, ui.ctx().load_texture("mouse", ColorImage::from_rgba_premultiplied([w, h], &d), TextureOptions::LINEAR)));
        }
        ui.painter().image(self.art.as_ref().unwrap().1.id(), canvas, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        let r = ui.interact(canvas, Id::new("desenho"), Sense::CLICK);
        let part = r.hover_pos().and_then(|p| art::part_at((p.x - canvas.left()) / s, (p.y - canvas.top()) / s));
        if part != self.hover {
            self.hover = part;
            ui.ctx().request_repaint();
        }
        if let Some(p) = part {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            if r.clicked() {
                e.select(p);
            }
        }
        for (i, (side, y, px, py)) in CALLOUTS.into_iter().enumerate() {
            let on = i == e.sel;
            let c = if on { ACCENT } else { Color32::from_rgb(0x5A, 0x62, 0x69) };
            let x = if side == 1 { 484.0 } else { 0.0 };
            ui.painter().line_segment([at(if side == 1 { 484.0 } else { 156.0 }, y + 27.0), at(px, py)], Stroke::new(1.5_f32 * s, c));
            ui.painter().circle_filled(at(px, py), 4.0 * s, c);
            let rect = Rect::from_min_size(at(x, y), vec2(156.0, 54.0) * s);
            let r = ui.interact(rect, Id::new(("etiqueta", i)), Sense::click());
            r.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, on, NAMES[i]));
            let line = Stroke::new(1.0_f32, if on { ACCENT } else { Color32::from_rgb(0x2E, 0x33, 0x38) });
            ui.painter().rect(rect, 8.0 * s, if on || r.hovered() { FIELD } else { CARD }, line, StrokeKind::Inside);
            let now = actions::label(i, &e.cur().buttons[i]);
            let w = 132.0 * s;
            let (a, b) = (one_line(ui, NAMES[i], 12.0 * s, false, MUTED, w), one_line(ui, &now, 14.0 * s, true, TEXT, w));
            let top = rect.center().y - (a.size().y + b.size().y) / 2.0;
            let (x, h) = (rect.left() + 12.0 * s, a.size().y);
            ui.painter().galley(pos2(x, top), a, MUTED);
            ui.painter().galley(pos2(x, top + h), b, TEXT);
            focus_ring(ui, &r);
            if r.on_hover_text(now).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                e.select(i);
            }
        }
        self.button_panel(ui, e, panel);
    }
    fn button_panel(&mut self, ui: &mut Ui, e: &mut Engine, panel: Rect) {
        ui.painter().rect_filled(panel, 10, CARD);
        let inner = Rect::from_min_max(panel.min + vec2(18.0, 16.0), panel.max - vec2(10.0, 14.0));
        let mut top = ui.new_child(UiBuilder::new().max_rect(inner.with_max_x(inner.right() - 8.0)).layout(Layout::top_down(Align::Min)));
        let now = e.cur().buttons[e.sel].clone();
        aid(&text(&mut top, NAMES[e.sel], 18.0, true, TEXT), "BtnTitle");
        aid(&sub(&mut top, &format!("Agora: {}", actions::label(e.sel, &now))), "BtnNow");
        top.add_space(14.0);
        let tabs: Vec<(String, usize)> = GROUPS.iter().enumerate().map(|(i, g)| (g.0.to_string(), i)).collect();
        if let Some(t) = segs(&mut top, &tabs, Some(e.tab)) {
            e.tab = t;
        }
        let soft = actions::can_soft(e.sel);
        let note = e.note.unwrap_or(match (e.tab >= 4, soft) {
            (true, true) => "Feito pelo programa: mantenha o M800 Control aberto, mesmo que só ao lado do relógio.",
            (true, false) => "Disponível no botão do meio e nas laterais.",
            _ => "Gravado no mouse: funciona em qualquer PC, mesmo com o programa fechado.",
        });
        let g = gal(ui, note, 13.0, false, MUTED, inner.width() - 8.0);
        let at = Rect::from_min_size(pos2(inner.left(), inner.bottom() - g.size().y), g.size());
        let list = Rect::from_min_max(pos2(inner.left(), top.min_rect().bottom() + 12.0), pos2(inner.right(), at.top() - 10.0));
        aid(&ui.put(at, Label::new(g)), "BtnNote");
        let mut ui = ui.new_child(UiBuilder::new().max_rect(list).layout(Layout::top_down(Align::Min)));
        ScrollArea::vertical().id_salt((e.sel, e.tab)).auto_shrink(false).show(&mut ui, |ui| {
            ui.set_max_width(ui.available_width() - 8.0);
            self.action_list(ui, e, &now, soft);
        });
    }
    fn action_list(&mut self, ui: &mut Ui, e: &mut Engine, now: &str, soft: bool) {
        let (b, tab) = (e.sel, e.tab);
        let factory = actions::label(b, "default");
        let mut choice: Option<String> = None;
        let mut item = |ui: &mut Ui, id: &str| {
            let l = actions::label(b, id);
            if id != "default" && id != now && l == factory && !id.starts_with("keys:") {
                return;
            }
            let shown = if id == "default" { format!("{l} (de fábrica)") } else { l.clone() };
            ui.add_enabled_ui(soft || !actions::soft(id), |ui| {
                if pick(ui, &shown, &l, id == now) {
                    choice = Some(id.into());
                }
            });
        };
        if tab == 1 {
            shortcut_box(ui, b, now);
        }
        GROUPS[tab].1.iter().for_each(|id| item(ui, id));
        match tab {
            0 => {
                ui.add_space(14.0);
                h(ui, "Disparo rápido");
                ui.add_space(4.0);
                sub(ui, "Um toque dispara vários cliques.");
                ui.add_space(8.0);
                if let Some((ms, n)) = now.strip_prefix("fire:").and_then(|x| x.split_once(',')) {
                    let key = Id::new("disparo");
                    if ui.data(|d| d.get_temp::<(usize, String)>(key)) != Some((b, now.into())) {
                        self.fire = [n.into(), ms.into()];
                        ui.data_mut(|d| d.insert_temp(key, (b, now.to_string())));
                    }
                }
                ui.horizontal(|ui| {
                    for (i, (name, after)) in [("Cliques do disparo", "cliques a cada"), ("Intervalo do disparo", "ms")].into_iter().enumerate() {
                        let f = field(ui, Field { id: name, name, value: &self.fire[i], w: 52.0, max: 3, epoch: e.epoch });
                        if let Some(v) = f.changed {
                            self.fire[i] = v;
                        }
                        ui.add_space(8.0);
                        text(ui, after, 14.0, false, TEXT);
                        ui.add_space(8.0);
                    }
                    if button_named(ui, "Usar", "Usar disparo rápido", false, vec2(12.0, 6.0)).clicked() {
                        match (self.fire[0].trim().parse::<i32>(), self.fire[1].trim().parse::<i32>()) {
                            (Ok(n @ 1..=255), Ok(ms @ 10..=255)) => choice = Some(format!("fire:{ms},{n}")),
                            _ => e.say("Use de 1 a 255 cliques e de 10 a 255 ms."),
                        }
                    }
                });
            }
            4 => {
                let names: Vec<String> = e.st.macros.iter().map(|m| format!("macro:{}", m.name)).collect();
                names.iter().for_each(|id| item(ui, id));
                if names.is_empty() {
                    ui.add_space(4.0);
                    sub(ui, "Você ainda não tem macros.");
                }
                ui.add_space(10.0);
                if button(ui, "Criar ou editar macros").clicked() {
                    let ctx = ui.ctx().clone();
                    self.go_away(&ctx, Leave::Page(2));
                }
            }
            5 => {
                if now.starts_with("run:") {
                    item(ui, now);
                }
                ui.add_space(10.0);
                ui.add_enabled_ui(soft, |ui| {
                    if button(ui, "Escolher programa…").clicked() {
                        self.later.push(Later::Program);
                    }
                });
            }
            _ => {}
        }
        if let Some(id) = choice {
            e.set_button(b, &id);
        }
    }

    // ------------------------------------------------------------ sensor
    fn sensor(&mut self, ui: &mut Ui, e: &mut Engine) {
        let (on, wired) = (e.online, e.wired);
        let c = e.cfg.clone().unwrap_or(Config([0; 96]));
        card(ui, (20, 16), |ui| {
            h(ui, "Níveis de DPI");
            sub(ui, "Arraste os pontos ou digite o valor. O botão de DPI alterna entre os níveis ligados, e a cor é a que acende no mouse.");
            ui.add_enabled_ui(on, |ui| {
                ui.add_space(14.0);
                dpi_track(ui, e, &c);
                ui.add_space(8.0);
                dpi_tiles(ui, e, &c);
            });
        });
        let mut change: Option<Box<dyn FnOnce(&mut Config)>> = None;
        let deb: Vec<(String, i32)> = [2, 4, 6, 8, 10].map(|x| (format!("{x} ms"), x)).to_vec();
        let rates: Vec<(String, i32)> = RATES_HZ.iter().zip(0..).map(|(h, i)| (format!("{h} Hz"), i)).collect();
        let (mut rate, mut debounce) = (None, None);
        pair(
            ui,
            CARD,
            vec2(20.0, 16.0),
            |ui| {
                h(ui, "Taxa de resposta");
                sub(ui, if wired { "Esta taxa vale para o modo sem fio. Desconecte o cabo para mudar." } else { "Quantas vezes por segundo o mouse informa a posição. Mais alto responde melhor e gasta mais bateria." });
                ui.add_space(10.0);
                ui.add_enabled_ui(on && !wired, |ui| rate = segs(ui, &rates, Some(c.rate())));
            },
            |ui| {
                h(ui, "Tempo de resposta do clique");
                sub(ui, "Menor é mais rápido. Aumente se um clique estiver saindo duplo.");
                ui.add_space(10.0);
                ui.add_enabled_ui(on, |ui| debounce = segs(ui, &deb, Some(c.debounce())));
            },
        );
        if let Some(v) = rate {
            change = Some(Box::new(move |c| c.set_rate(v)));
        }
        if let Some(v) = debounce {
            change = Some(Box::new(move |c| c.set_debounce(v)));
        }
        ui.add_space(12.0);
        card(ui, (20, 16), |ui| {
            ui.add_enabled_ui(on, |ui| {
                row(ui, "Altura de leitura", "Até que altura o sensor continua lendo ao levantar o mouse.", 136.0, false, |ui| {
                    if let Some(v) = segs(ui, &[("1 mm".into(), false), ("2 mm".into(), true)], Some(c.lift_high())) {
                        change = Some(Box::new(move |c| c.set_lift_high(v)));
                    }
                });
                row(ui, "Motion Sync", "Alinha a leitura do sensor com o envio ao PC, deixando o movimento mais uniforme.", 40.0, false, |ui| {
                    if toggle(ui, c.motion_sync(), "Motion Sync") {
                        change = Some(Box::new(|c| c.set_motion_sync(!c.motion_sync())));
                    }
                });
                row(ui, "Linha reta assistida", "Corrige pequenos desvios em linhas retas. Para jogos de mira, deixe desligado.", 40.0, true, |ui| {
                    if toggle(ui, c.angle_snap(), "Linha reta assistida") {
                        change = Some(Box::new(|c| c.set_angle_snap(!c.angle_snap())));
                    }
                });
            });
        });
        if let Some(f) = change {
            e.edit(f);
        }
        card(ui, (20, 16), |ui| {
            h(ui, "Ponteiro do Windows");
            sub(ui, "Vale para o PC inteiro, em todos os perfis.");
            ui.add_space(16.0);
            let mut set = |f: Box<dyn FnOnce()>| {
                e.say("Ajuste do Windows salvo");
                self.later.push(Later::Windows(f));
            };
            let slide = |ui: &mut Ui, name: &str, range, v: i32, unit: &str| {
                let mut r = None;
                ui.horizontal(|ui| {
                    r = slider(ui, name, range, v);
                    let g = gal(ui, &format!("{v}{unit}"), 14.0, false, TEXT, 74.0);
                    ui.add_space(74.0 - g.size().x);
                    ui.add(Label::new(g));
                });
                r
            };
            row(ui, "Velocidade do ponteiro", "O padrão do Windows é 10.", 314.0, false, |ui| {
                if let Some(v) = slide(ui, "Velocidade do ponteiro", (1, 20, 1), pointer::speed(), "") {
                    set(Box::new(move || pointer::set_speed(v)));
                }
            });
            row(ui, "Aceleração do ponteiro", "O Windows chama de \"Aumentar a precisão do ponteiro\". Para jogos de mira, deixe desligada.", 40.0, false, |ui| {
                let on = pointer::accel();
                if toggle(ui, on, "Aceleração do ponteiro") {
                    set(Box::new(move || pointer::set_accel(!on)));
                }
            });
            row(ui, "Linhas por giro da roda", "", 314.0, false, |ui| {
                if let Some(v) = slide(ui, "Linhas por giro da roda", (1, 20, 1), pointer::lines(), "") {
                    set(Box::new(move || pointer::set_lines(v)));
                }
            });
            row(ui, "Tempo do clique duplo", "Intervalo máximo entre os dois cliques.", 314.0, true, |ui| {
                if let Some(v) = slide(ui, "Tempo do clique duplo", (200, 900, 20), pointer::double_click(), " ms") {
                    set(Box::new(move || pointer::set_double_click(v)));
                }
            });
        });
    }

    // ------------------------------------------------------------ macros
    fn macros(&mut self, ui: &mut Ui, e: &mut Engine) {
        let (top, w) = (ui.cursor().min, ui.available_width());
        let column = |ui: &mut Ui, x: f32, w: f32| {
            let r = Rect::from_min_size(top + vec2(x, 0.0), vec2(w, 100_000.0));
            ui.new_child(UiBuilder::new().id_salt(x as i32).max_rect(r).layout(Layout::top_down(Align::Min)))
        };
        let mut l = column(ui, 0.0, 250.0);
        card(&mut l, (14, 14), |ui| {
            if wide_primary(ui, "Nova macro") {
                e.macro_new();
            }
            ui.add_space(10.0);
            let names: Vec<String> = e.st.macros.iter().map(|m| m.name.clone()).collect();
            for (i, n) in names.iter().enumerate() {
                if pick(ui, n, n, i == e.mac) {
                    e.stop_rec();
                    e.mac = i;
                    e.epoch += 1;
                }
            }
            if names.is_empty() {
                sub(ui, "Uma macro repete uma sequência de teclas e cliques com um só botão.");
            }
        });
        let mut hh = l.min_rect().height();
        if let Some(m) = e.st.macros.get(e.mac).cloned() {
            let mut r = column(ui, 262.0, w - 262.0);
            card(&mut r, (20, 16), |ui| self.macro_editor(ui, e, &m));
            hh = hh.max(r.min_rect().height());
        }
        ui.allocate_rect(Rect::from_min_size(top, vec2(w, hh)), Sense::hover());
    }
    fn macro_editor(&mut self, ui: &mut Ui, e: &mut Engine, m: &Macro) {
        let recording = e.rec.is_some();
        split(ui, |ui| {
            if button(ui, "Excluir").clicked() {
                e.stop_rec();
                if m.steps.is_empty() { e.macro_del() } else { self.ask = Some(Ask::DelMacro) }
            }
            ui.add_space(8.0);
            if primary(ui, if recording { "Parar" } else { "Gravar" }).clicked() {
                if recording { e.stop_rec() } else { e.start_rec() }
            }
            ui.add_space(8.0);
            let w = ui.available_width();
            if let Some(n) = field(ui, Field { id: "MacroName", name: "Nome da macro", value: &m.name, w, max: 24, epoch: e.epoch }).done.filter(|n| *n != m.name) {
                e.macro_rename(&n);
            }
        });
        ui.add_space(12.0);
        let fill = if recording { Color32::from_rgb(0x24, 0x3B, 0x38) } else { FIELD };
        let pad = Frame::new().fill(fill).corner_radius(8).inner_margin(Margin::symmetric(16, 14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            text(ui, &e.rec_hint(), 14.0, false, MUTED);
        });
        if recording {
            let ev: Vec<(Pos2, PointerButton, bool)> = ui.input(|i| i.events.iter().filter_map(|x| if let Event::PointerButton { pos, button, pressed, .. } = x { Some((*pos, *button, *pressed)) } else { None }).collect());
            for (p, b, down) in ev {
                let k = match b {
                    PointerButton::Primary => 1,
                    PointerButton::Secondary => 2,
                    PointerButton::Middle => 4,
                    PointerButton::Extra1 => 5,
                    PointerButton::Extra2 => 6,
                };
                if !down || pad.response.rect.contains(p) {
                    e.rec_add(k, !down);
                }
            }
        }
        ui.add_space(18.0);
        h(ui, "Ao pressionar o botão");
        ui.add_space(8.0);
        let modes: Vec<(String, &str)> = MODES.iter().map(|m| (m.1.to_string(), m.0)).collect();
        if let Some(v) = segs(ui, &modes, Some(m.mode.as_str())) {
            e.macro_edit(|m| m.mode = v.into());
        }
        if m.mode == "count" {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                text(ui, "Repetições", 14.0, false, MUTED);
                ui.add_space(10.0);
                let f = field(ui, Field { id: "MacroCount", name: "Repetições", value: &m.count.to_string(), w: 70.0, max: 4, epoch: e.epoch });
                if let Some(v) = f.changed.and_then(|t| t.trim().parse().ok()).filter(|v| *v >= 1) {
                    e.macro_edit(|m| m.count = v);
                }
            });
        }
        ui.add_space(18.0);
        split(ui, |ui| {
            if button(ui, "Usar a mesma espera (ms)").clicked() {
                e.macro_same_delay(self.delay.trim().parse().ok());
            }
            ui.add_space(8.0);
            if let Some(v) = field(ui, Field { id: "MacroDelay", name: "Espera em milissegundos", value: &self.delay, w: 64.0, max: 5, epoch: 0 }).changed {
                self.delay = v;
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| h(ui, "Sequência"));
        });
        ui.add_space(8.0);
        if m.steps.is_empty() {
            ui.add_space(4.0);
            sub(ui, "Nada gravado ainda.");
            ui.add_space(8.0);
        }
        let mut remove = None;
        for (i, s) in m.steps.iter().take(200).enumerate() {
            split(ui, |ui| {
                if button_named(ui, "✕", "Remover passo", false, vec2(10.0, 6.0)).on_hover_text("Remover").clicked() {
                    remove = Some(i);
                }
                ui.add_space(8.0);
                text(ui, "ms", 14.0, false, MUTED);
                ui.add_space(6.0);
                let f = Field { id: &format!("passo{i}"), name: "Espera do passo", value: &s.d.to_string(), w: 64.0, max: 5, epoch: e.epoch };
                let f = field_with(ui, f, FIELD, font(14.0, false), Align::Max);
                if let Some(v) = f.changed.and_then(|t| t.trim().parse().ok()).filter(|v| (0..=60000).contains(v)) {
                    e.macro_edit(|m| m.steps[i].d = v);
                }
                ui.add_space(8.0);
                text(ui, "espera", 14.0, false, MUTED);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    text(ui, &format!("{}  {}", if s.u { "Soltar" } else { "Pressionar" }, actions::key_name(s.k)), 14.0, false, if s.u { MUTED } else { TEXT })
                });
            });
            ui.add_space(4.0);
        }
        if let Some(i) = remove {
            e.macro_edit(|m| {
                m.steps.remove(i);
            });
            e.epoch += 1;
        }
        if m.steps.len() > 200 {
            sub(ui, &format!("Mostrando 200 de {} passos.", m.steps.len()));
        }
        ui.add_space(8.0);
        sub(ui, "Para usar, escolha a macro em Botões: meio ou laterais. O programa precisa estar aberto, e alguns jogos proíbem macros.");
    }

    // ------------------------------------------------------------ perfis
    fn profiles(&mut self, ui: &mut Ui, e: &mut Engine) {
        card(ui, (20, 16), |ui| {
            h(ui, "Perfil em uso");
            sub(ui, "Cada perfil guarda sensor, cores, sono e botões. O que você mudar nas outras telas fica no perfil em uso.");
            ui.add_space(12.0);
            split(ui, |ui| {
                ui.add_enabled_ui(e.st.active > 0, |ui| {
                    let r = button(ui, "Excluir");
                    aid(&r, "ProfileDel");
                    if r.clicked() {
                        self.ask = Some(Ask::DelProfile);
                    }
                });
                ui.add_space(8.0);
                let r = button(ui, "Duplicar como novo");
                aid(&r, "ProfileNew");
                let new = r.clicked();
                ui.add_space(8.0);
                let w = ui.available_width();
                if let Some(n) = field(ui, Field { id: "ProfileName", name: "Nome do perfil", value: &e.cur().name, w, max: 30, epoch: e.epoch }).done.filter(|n| *n != e.cur().name) {
                    e.profile_rename(&n);
                }
                if new {
                    e.profile_new();
                    select_all(ui.ctx(), "ProfileName", e.cur().name.chars().count());
                }
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if button(ui, "Exportar").clicked() {
                    self.later.push(Later::Export);
                }
                ui.add_space(8.0);
                if button(ui, "Importar").clicked() {
                    self.later.push(Later::Import);
                }
            });
        });
        card(ui, (20, 16), |ui| {
            h(ui, "Ativar junto com um programa");
            if e.st.active == 0 {
                sub(ui, "Este é o perfil principal: fica ativo quando nenhum outro perfil se aplica. Crie outro perfil para ligá-lo a um programa ou jogo.");
                return;
            }
            sub(ui, "Este perfil entra em ação quando um destes programas estiver em primeiro plano.");
            ui.add_space(12.0);
            let apps = e.cur().apps.clone();
            if !apps.is_empty() {
                wrap(ui, |ui| {
                    for a in &apps {
                        if button(ui, &format!("{a}   ✕")).on_hover_text("Remover").clicked() {
                            e.app_del(a);
                        }
                    }
                });
                ui.add_space(10.0);
            }
            split(ui, |ui| {
                let add = button(ui, "Adicionar").clicked();
                ui.add_space(8.0);
                if !self.apps.iter().any(|a| a.0 == self.app) {
                    self.app = self.apps.first().map_or(String::new(), |a| a.0.clone());
                }
                let show = |a: &(String, String)| {
                    let t: String = a.1.chars().take(46).collect();
                    format!("{}  ·  {}", a.0, if a.1.chars().count() > 48 { t + "…" } else { a.1.clone() })
                };
                let now = self.apps.iter().find(|a| a.0 == self.app).map_or(String::new(), show);
                let mut picked = None;
                let w = ui.available_width();
                let c = combo(ui, "programas", w, &now, |ui| {
                    for a in &self.apps {
                        if option(ui, &show(a), a.0 == self.app) {
                            picked = Some(a.0.clone());
                        }
                    }
                });
                ui.ctx().accesskit_node_builder(c.response.id, |n| n.set_label("Programa aberto"));
                let open = c.inner.is_some();
                if open && !self.apps_open {
                    self.apps = input::open_apps();
                }
                self.apps_open = open;
                if let Some(p) = picked {
                    self.app = p;
                }
                if add && !self.app.is_empty() {
                    e.app_add(&self.app);
                }
            });
        });
        card(ui, (20, 16), |ui| {
            row(ui, "Trocar de perfil automaticamente", "Ao sair do programa, volta para o primeiro perfil. A troca leva alguns segundos.", 40.0, true, |ui| {
                if toggle(ui, e.st.auto_switch, "Trocar de perfil automaticamente") {
                    e.set_auto(!e.st.auto_switch);
                }
            });
        });
    }

    // ------------------------------------------------------------ bateria
    fn battery(&mut self, ui: &mut Ui, e: &mut Engine) {
        card(ui, (20, 16), |ui| {
            aid(&text(ui, &pct(e), 40.0, true, TEXT), "BatBig");
            aid(&sub(ui, &e.battery_text()), "BatText");
            ui.add_space(18.0);
            chart(ui, e);
        });
        card(ui, (20, 16), |ui| {
            let v = e.cal_view();
            let label = if v.on { "Recomeçar" } else { "Iniciar calibragem" };
            let w = gal(ui, label, 14.0, false, TEXT, 400.0).size().x + 28.0;
            row(ui, "Calibragem de consumo", &v.note, w, true, |ui| {
                let r = button(ui, label);
                aid(&r, "CalBtn");
                if r.clicked() {
                    if e.cal_has_data() { self.ask = Some(Ask::Calib) } else { e.cal_restart() }
                }
            });
            ui.add_space(14.0);
            let part = |ui: &mut Ui, title: &str, id: &str, v: &(String, String)| {
                text(ui, title, 14.0, false, MUTED);
                ui.add_space(2.0);
                aid(&text(ui, &v.0, 22.0, true, TEXT), id);
                ui.add_space(2.0);
                aid(&sub(ui, &v.1), &format!("{id}Note"));
            };
            pair(ui, FIELD, vec2(16.0, 12.0), |ui| part(ui, "Em uso", "CalUse", &v.usage), |ui| part(ui, "Ocioso", "CalIdle", &v.idle));
        });
        let c = e.cfg.clone().unwrap_or(Config([0; 96]));
        let mut change: Option<Box<dyn FnOnce(&mut Config)>> = None;
        card(ui, (20, 16), |ui| {
            ui.add_enabled_ui(e.online, |ui| {
                row(ui, "Dormir depois de", "Tempo parado até o mouse entrar em repouso.", 430.0, false, |ui| {
                    let l: Vec<(String, i32)> = [3, 4, 5, 10, 15, 20].map(|x| (format!("{x} min"), x * 60)).to_vec();
                    if let Some(v) = segs(ui, &l, Some(c.sleep_seconds())) {
                        change = Some(Box::new(move |c| c.set_sleep_seconds(v)));
                    }
                });
                row(ui, "Repouso profundo", "Economiza mais bateria. O mouse demora um pouco mais para acordar.", 40.0, true, |ui| {
                    if toggle(ui, c.deep_sleep(), "Repouso profundo") {
                        change = Some(Box::new(|c| c.set_deep_sleep(!c.deep_sleep())));
                    }
                });
            });
        });
        if let Some(f) = change {
            e.edit(f);
        }
    }

    // ------------------------------------------------------------ ajustes
    fn settings(&mut self, ui: &mut Ui, e: &mut Engine) {
        card(ui, (20, 16), |ui| {
            row(ui, "Abrir com o Windows", "Começa escondido ao lado do relógio. Necessário para macros e perfis automáticos funcionarem sempre.", 40.0, false, |ui| {
                let on = autostart::get();
                if toggle(ui, on, "Abrir com o Windows") && !autostart::set(!on) {
                    e.say("O Windows não permitiu mudar a inicialização.");
                }
            });
            row(ui, "Avisar bateria fraca", "Notificação em 20% e em 10%.", 40.0, true, |ui| {
                if toggle(ui, e.st.low_alert, "Avisar bateria fraca") {
                    e.st.low_alert = !e.st.low_alert;
                    e.save();
                }
            });
        });
        card(ui, (20, 16), |ui| {
            let w = gal(ui, "Restaurar", 14.0, false, TEXT, 400.0).size().x + 28.0;
            row(ui, "Configuração original", "Devolve ao perfil em uso os ajustes que o mouse tinha antes do M800 Control e a função de fábrica dos botões.", w, true, |ui| {
                ui.add_enabled_ui(e.online && !e.st.original.is_empty(), |ui| {
                    if button(ui, "Restaurar").clicked() {
                        self.ask = Some(Ask::Restore);
                    }
                });
            });
        });
    }
}

fn pct(e: &Engine) -> String {
    if e.pct == 0 { "--".into() } else { format!("{}%", e.pct) }
}
fn option(ui: &mut Ui, label: &str, on: bool) -> bool {
    let g = gal(ui, label, 14.0, on, TEXT, f32::INFINITY);
    let w = ui.available_width().max(g.size().x + 20.0);
    let (rect, r) = ui.allocate_exact_size(vec2(w, g.size().y + 14.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, on, label));
    if on || r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, 5, LINE);
    }
    ui.painter().galley(rect.min + vec2(10.0, 7.0), g, TEXT);
    r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
/// Lista suspensa que respeita o alinhamento da linha.
fn combo(ui: &mut Ui, id: &str, w: f32, now: &str, items: impl FnOnce(&mut Ui)) -> InnerResponse<Option<()>> {
    let c = ComboBox::from_id_salt(id).icon(chevron).width(w).truncate().selected_text(now);
    ui.allocate_ui_with_layout(vec2(w, 35.0), Layout::top_down(Align::Min), |ui| c.show_ui(ui, items)).inner
}
fn chevron(ui: &Ui, r: Rect, _: &style::WidgetVisuals, _: bool) {
    let c = r.center();
    ui.painter().line(vec![c + vec2(-4.0, -2.0), c + vec2(0.0, 2.0), c + vec2(4.0, -2.0)], Stroke::new(1.5_f32, MUTED));
}
fn wide_primary(ui: &mut Ui, label: &str) -> bool {
    let w = gal(ui, label, 14.0, true, TEXT, 400.0).size().x;
    let pad = (ui.available_width() - w) / 2.0;
    button_named(ui, label, label, true, vec2(pad, 8.0)).clicked()
}
fn shortcut_box(ui: &mut Ui, b: usize, now: &str) {
    ui.add_space(2.0);
    let mine = now.starts_with("keys:") && !GROUPS.iter().any(|g| g.1.contains(&now));
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let r = ui.interact(rect, Id::new("atalho"), Sense::click());
    if r.clicked() {
        r.request_focus();
    }
    let on = r.has_focus();
    let shown = if mine { actions::label(b, now) } else if on { "Pressione o atalho".into() } else { "Clique aqui e pressione o atalho".into() };
    r.widget_info(|| {
        let mut i = WidgetInfo::labeled(WidgetType::Button, true, "Atalho personalizado");
        i.current_text_value = Some(shown.clone());
        i
    });
    let line = if on { Stroke::new(1.0_f32, ACCENT) } else { Stroke::NONE };
    ui.painter().rect(rect, 7, FIELD, line, StrokeKind::Inside);
    let g = one_line(ui, &shown, 14.0, false, TEXT, rect.width() - 16.0);
    ui.painter().galley(pos2(rect.left() + 9.0, rect.center().y - g.size().y / 2.0), g, TEXT);
    ui.add_space(10.0);
}

// ---------------------------------------------------------------- niveis de DPI
fn step_of(v: f64) -> f64 {
    if v < 3000.0 { 50.0 } else if v < 10000.0 { 100.0 } else { 500.0 }
}
fn snap(v: f64) -> i32 {
    let s = step_of(v);
    ((v / s).round_ties_even() * s).clamp(100.0, 26000.0) as i32
}
fn dpi_track(ui: &mut Ui, e: &mut Engine, c: &Config) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 74.0), Sense::hover());
    let w = f64::from(rect.width() - 30.0);
    let x_of = |v: i32| rect.left() + 15.0 + (w * (f64::from(v.max(100)) / 100.0).ln() / 260f64.ln()) as f32;
    ui.painter().rect_filled(Rect::from_min_size(rect.min + vec2(0.0, 18.0), vec2(rect.width(), 6.0)), 3, LINE);
    for v in [100, 400, 800, 1600, 3200, 6400, 12800, 26000] {
        let g = gal(ui, &v.to_string(), 12.0, false, MUTED, 99.0);
        let x = (x_of(v) - g.size().x / 2.0).clamp(rect.left(), rect.right() - g.size().x);
        ui.painter().galley(pos2(x, rect.top() + 46.0), g, MUTED);
    }
    for s in (0..6).filter(|s| c.enabled(*s)) {
        let [r8, g8, b8] = c.color(s);
        let at = pos2(x_of(c.dpi(s)), rect.top() + 21.0);
        let r = ui.interact(Rect::from_center_size(at, Vec2::splat(30.0)), Id::new(("ponto", s)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeHorizontal);
        r.widget_info(|| WidgetInfo::slider(ui.is_enabled(), c.dpi(s).into(), format!("DPI do nível {}", s + 1)));
        ui.painter().circle(at, 13.5, Color32::from_rgb(r8, g8, b8), Stroke::new(3.0_f32, BG));
        let dark = f32::from(r8) * 0.3 + f32::from(g8) * 0.59 + f32::from(b8) * 0.11 > 110.0;
        ui.painter().text(at, Align2::CENTER_CENTER, s + 1, font(12.0, true), if dark { Color32::BLACK } else { Color32::WHITE });
        focus_ring(ui, &r);
        let mut v = c.dpi(s);
        let k = arrows(ui, &r);
        if k != 0 {
            v = snap(f64::from(v) + f64::from(k) * step_of(v.into()));
        }
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged()) {
            let f = (f64::from(p.x - rect.left() - 15.0) / w).clamp(0.0, 1.0);
            v = snap(100.0 * 260f64.powf(f));
        }
        if v != c.dpi(s) {
            e.edit(|c| c.set_dpi(s, v));
        }
    }
}
fn dpi_tiles(ui: &mut Ui, e: &mut Engine, c: &Config) {
    let (top, w) = (ui.cursor().min, (ui.available_width() + 8.0) / 6.0);
    let hh = 82.0;
    for s in 0..6 {
        let rect = Rect::from_min_size(top + vec2(w * s as f32, 0.0), vec2(w - 8.0, hh));
        let area = Rect::from_min_max(rect.min + vec2(12.0, 10.0), rect.max - vec2(12.0, 12.0));
        let mut ui = ui.new_child(UiBuilder::new().id_salt(s).max_rect(area).layout(Layout::top_down(Align::Min)));
        let on = c.enabled(s);
        if !on {
            ui.multiply_opacity(0.5);
        }
        ui.painter().rect_filled(rect, 8, FIELD);
        ui.allocate_ui_with_layout(vec2(area.width(), 22.0), Layout::right_to_left(Align::Center), |ui| {
            if toggle(ui, on, &format!("Ligar nível {}", s + 1)) {
                e.edit(|c| c.set_enabled(s, !on));
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| text(ui, &format!("Nível {}", s + 1), 14.0, false, TEXT));
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let [r8, g8, b8] = c.color(s);
            let (sq, r) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), format!("Cor do nível {}", s + 1)));
            ui.painter().rect_filled(sq, 7, Color32::from_rgb(r8, g8, b8));
            focus_ring(ui, &r);
            let r = r.on_hover_text("Mudar a cor").on_hover_cursor(CursorIcon::PointingHand);
            Popup::menu(&r).show(|ui| {
                Grid::new("cores").spacing(vec2(8.0, 8.0)).show(ui, |ui| {
                    for (i, c) in COLORS.into_iter().enumerate() {
                        let [_, r8, g8, b8] = c.to_be_bytes();
                        let (sq, r) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                        r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("#{}", hex(&[r8, g8, b8]))));
                        ui.painter().rect_filled(sq, 7, Color32::from_rgb(r8, g8, b8));
                        focus_ring(ui, &r);
                        if r.clicked() {
                            e.edit(|c| c.set_color(s, [r8, g8, b8]));
                        }
                        if i % 6 == 5 {
                            ui.end_row();
                        }
                    }
                });
            });
            ui.add_space(8.0);
            let value = e.cfg.as_ref().map_or(String::new(), |c| c.dpi(s).to_string());
            let name = format!("Valor do nível {}", s + 1);
            let f = Field { id: &format!("Dpi{}", s + 1), name: &name, value: &value, w: ui.available_width(), max: 5, epoch: e.epoch };
            if let Some(v) = field_with(ui, f, CARD, font(16.0, true), Align::Min).done.and_then(|t| t.trim().parse::<f64>().ok()) {
                let v = ((v / 50.0).round_ties_even() * 50.0).clamp(100.0, 26000.0) as i32;
                if v != c.dpi(s) {
                    e.edit(|c| c.set_dpi(s, v));
                }
            }
        });
    }
    ui.allocate_rect(Rect::from_min_size(top, vec2(ui.available_width(), hh)), Sense::hover());
}

fn chart(ui: &mut Ui, e: &Engine) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 170.0), Sense::hover());
    let (l, pw, ph) = (r.left() + 44.0, r.width() - 50.0, r.height() - 32.0);
    let label = |t: &str, x: f32, y: f32| ui.painter().text(pos2(x, y), Align2::LEFT_TOP, t, font(12.0, false), MUTED);
    for g in [0, 50, 100] {
        let y = r.top() + 8.0 + ph * (1.0 - g as f32 / 100.0);
        ui.painter().hline(l..=r.right() - 6.0, y, Stroke::new(1.0_f32, FIELD));
        label(&format!("{g}%"), r.left(), y - 9.0);
    }
    let (Some(first), true) = (e.bat.first(), e.bat.len() > 1) else {
        label("O histórico aparece aqui conforme você usa o mouse.", l + 12.0, r.center().y - 20.0);
        return;
    };
    let t1 = Local::now();
    let span = ((t1 - first.t).num_milliseconds() as f64 / 1000.0).max(3600.0);
    let t0 = t1 - TimeDelta::seconds(span as i64);
    let mut p: Vec<Pos2> = e.bat.iter().map(|s| pos2(l + pw * ((s.t - t0).num_milliseconds() as f64 / 1000.0 / span) as f32, r.top() + 8.0 + ph * (1.0 - s.pct as f32 / 100.0))).collect();
    p.push(pos2(l + pw, p[p.len() - 1].y));
    ui.painter().line(p, Stroke::new(2.0_f32, ACCENT));
    label(&t0.format(if span > 86400.0 { "%d/%m %H:%M" } else { "%H:%M" }).to_string(), l, r.bottom() - 18.0);
    ui.painter().text(pos2(r.right() - 6.0, r.bottom() - 18.0), Align2::RIGHT_TOP, "agora", font(12.0, false), MUTED);
}

fn test_page(ui: &mut Ui, e: &mut Engine) {
    card(ui, (20, 16), |ui| {
        h(ui, "Taxa medida");
        sub(ui, "Mova o mouse em círculos rápidos com esta tela aberta.");
        ui.add_space(8.0);
        aid(&text(ui, &format!("{} Hz", e.test.hz), 40.0, true, TEXT), "HzNow");
        aid(&sub(ui, &format!("Máxima: {} Hz", e.test.peak)), "HzMax");
    });
    card(ui, (20, 16), |ui| {
        h(ui, "Botões");
        sub(ui, "Clique com cada botão. Se um clique único contar dois, aparece um aviso de clique duplo.");
        ui.add_space(12.0);
        wrap(ui, |ui| {
            for (i, n) in TEST_NAMES.iter().enumerate() {
                let on = e.test.down[i];
                Frame::new().fill(if on { ACCENT } else { FIELD }).corner_radius(7).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                    let g = gal(ui, &format!("{n}  {}", e.test.clicks[i]), 14.0, false, if on { ON_ACCENT } else { TEXT }, f32::INFINITY);
                    ui.add(egui::Label::new(g));
                });
            }
        });
        ui.add_space(8.0);
        aid(&sub(ui, &e.test.note), "TestNote");
        ui.add_space(12.0);
        if button(ui, "Zerar contagem").clicked() {
            e.test_reset();
        }
    });
}
