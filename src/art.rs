//! Desenhos vetoriais: o mouse da tela de botoes, os icones do menu e o icone da barra.
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{fontdb, Options, Tree};
use std::sync::{Arc, OnceLock};

pub const ART_W: f32 = 640.0;
pub const ART_H: f32 = 520.0;
const SHELL: &str = "M125,19 C131,16 157,16 163,19 C178,27 196,31 214,35 C222,37 225,42 225.5,50 C228,90 224,130 222,165 C221,205 229,235 230,265 C231,318 196,347 144,347 C92,347 57,318 58,265 C59,235 67,205 66,165 C64,130 60,90 62.5,50 C63,42 66,37 74,35 C92,31 110,27 125,19 Z";
/// Contorno, preenchimento normal e se tem linha propria.
const PARTS: [(&str, &str, bool); 7] = [
    ("M125,19 C110,27 92,31 74,35 C66,37 63,42 62.5,50 C60,90 64,130 66,165 L68,193 L107,184 L124,147 L143,147 L143,137 L132,137 C127,137 125,134 125,130 Z", "none", false),
    ("M163,19 C178,27 196,31 214,35 C222,37 225,42 225.5,50 C228,90 224,130 222,165 L220,193 L181,184 L164,147 L145,147 L145,137 L156,137 C161,137 163,134 163,130 Z", "none", false),
    ("M138,50 H150 C153,50 154.5,52 154.5,55 V100 C154.5,103 153,105 150,105 H138 C135,105 133.5,103 133.5,100 V55 C133.5,52 135,50 138,50 Z", "url(#wheel)", true),
    ("M65,179 C61,179 60,182 60.2,186 L62,212 C62.4,218 64,222 67.5,222 Z", "#1B1F22", true),
    ("M64,128 C60,128 58.5,131 58.5,135 L59.5,168 C59.8,173 61.5,176 66,176 Z", "#1B1F22", true),
    ("M138,113 H150 C152.5,113 154,114.5 154,117 V124 C154,126.5 152.5,128 150,128 H138 C135.5,128 134,126.5 134,124 V117 C134,114.5 135.5,113 138,113 Z", "#2A2F33", true),
    ("M144,279 a10,10 0 1 0 0.01,0 Z", "none", true),
];
const MATRIX: &str = "matrix(1.36 0 0 1.36 124.8 6.9)";

fn render(svg: &str, w: u32, h: u32, scale: f32, opt: &Options) -> Pixmap {
    let mut p = Pixmap::new(w.max(1), h.max(1)).expect("tamanho valido");
    match Tree::from_str(svg, opt) {
        Ok(t) => resvg::render(&t, Transform::from_scale(scale, scale), &mut p.as_mut()),
        Err(e) => crate::store::log_error(&format!("desenho: {e}")),
    }
    p
}

/// O mouse em pixels RGBA pre-multiplicados, com a parte escolhida acesa.
pub fn mouse(scale: f32, sel: usize, hover: Option<usize>) -> (usize, usize, Vec<u8>) {
    let part = |i: usize| {
        let (d, fill, line) = PARTS[i];
        let dash = if i == 6 { " stroke-dasharray='3.6 2.4'" } else { "" };
        if i == sel {
            return format!("<g filter='url(#glow)'><path d='{d}' fill='#5BD6C0' fill-opacity='.28' stroke='#5BD6C0' stroke-width='1.8'{dash}/></g>");
        }
        let stroke = if line { "#AEB7BC" } else { "none" };
        let lit = if hover == Some(i) { format!("<path d='{d}' fill='#fff' fill-opacity='.14'/>") } else { String::new() };
        format!("<path d='{d}' fill='{fill}' stroke='{stroke}' stroke-width='1.2'{dash}/>{lit}")
    };
    let ribs: String = (0..15).map(|i| format!("M137,{:.1} h13 ", 56.0 + 3.1 * i as f32)).collect();
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{ART_W}' height='{ART_H}'><defs>
        <radialGradient id='halo'><stop offset='0' stop-color='#5BD6C0' stop-opacity='.17'/><stop offset='1' stop-color='#5BD6C0' stop-opacity='0'/></radialGradient>
        <linearGradient id='shell' x1='0' y1='0' x2='1' y2='1'><stop offset='0' stop-color='#383E43'/><stop offset='.55' stop-color='#24282C'/><stop offset='1' stop-color='#1A1D20'/></linearGradient>
        <linearGradient id='wheel' x1='0' y1='0' x2='0' y2='1'><stop offset='0' stop-color='#17191B'/><stop offset='.45' stop-color='#464E54'/><stop offset='1' stop-color='#17191B'/></linearGradient>
        <filter id='glow' x='-60%' y='-60%' width='220%' height='220%'><feGaussianBlur stdDeviation='3.4' result='b'/><feMerge><feMergeNode in='b'/><feMergeNode in='SourceGraphic'/></feMerge></filter></defs>
        <ellipse cx='320' cy='270' rx='170' ry='210' fill='url(#halo)'/><g transform='{MATRIX}' stroke-linejoin='round'>{p4}{p3}
        <path d='{SHELL}' fill='url(#shell)'/>{p0}{p1}
        <path fill='none' stroke='#7C868D' d='M68,193 L107,184 L124,147 L164,147 L181,184 L220,193 M107,184 L114,182 C118,181 120,179 122,175 L129,162 C130,160 132,159 134,159 L154,159 C156,159 158,160 159,162 L166,175 C168,179 170,181 174,182 L181,184 M144,137 V159'/>
        <path fill='none' stroke='#4F585E' d='M68,193 C71,222 66,250 59,274 M220,193 C217,222 222,250 229,274'/>
        <path fill='#0E1011' stroke='#AEB7BC' stroke-width='1.1' d='M125,19 C131,16 157,16 163,19 L163,130 C163,134 161,137 156,137 L132,137 C127,137 125,134 125,130 Z'/>
        <path fill='none' stroke='#59636A' d='M130,22 V127 C130,130 131.5,132 134,132 H154 C156.5,132 158,130 158,127 V22'/>
        {p2}<path fill='none' stroke='#D5DBDF' stroke-width='1.1' d='{ribs}'/>{p5}<circle cx='144' cy='120.5' r='2' fill='none' stroke='#D5DBDF' stroke-width='.9'/>
        <path fill='none' stroke='#E9EDEF' stroke-width='2' d='{SHELL}'/>{p6}</g></svg>",
        p0 = part(0), p1 = part(1), p2 = part(2), p3 = part(3), p4 = part(4), p5 = part(5), p6 = part(6)
    );
    let (w, h) = ((ART_W * scale).round() as u32, (ART_H * scale).round() as u32);
    let p = render(&svg, w, h, scale, &Options::default());
    (w as usize, h as usize, p.take())
}

/// Qual parte do desenho esta nesse ponto (coordenadas de 640 x 520).
pub fn part_at(x: f32, y: f32) -> Option<usize> {
    static MAP: OnceLock<Vec<u8>> = OnceLock::new();
    let m = MAP.get_or_init(|| {
        let p: String = [4, 3, 0, 1, 2, 5, 6].iter().map(|i| format!("<path d='{}' fill='#{:02x}0000' shape-rendering='crispEdges'/>", PARTS[*i].0, 30 + i * 30)).collect();
        let svg = format!("<svg xmlns='http://www.w3.org/2000/svg' width='{ART_W}' height='{ART_H}'><g transform='{MATRIX}'>{p}</g></svg>");
        render(&svg, 640, 520, 1.0, &Options::default()).take().chunks_exact(4).map(|c| c[0]).collect()
    });
    if !(0.0..ART_W).contains(&x) || !(0.0..ART_H).contains(&y) {
        return None;
    }
    let v = usize::from(m[y as usize * 640 + x as usize]);
    (v >= 30).then(|| v / 30 - 1).filter(|i| *i < 7)
}

const ICONS: [&str; 7] = [
    "M4,1 h6 a4,4 0 0 1 4,4 v7 a4,4 0 0 1 -4,4 h-6 a4,4 0 0 1 -4,-4 v-7 a4,4 0 0 1 4,-4 z M7,1 v6 M0,7 h14",
    "M7,1 a7,7 0 1 0 0.01,0 M7,5 a3,3 0 1 0 0.01,0 M7,-1 v3 M7,14 v3",
    "M0,3 h9 M0,8 h14 M0,13 h6 M11,1 l3,2 l-3,2 z",
    "M7,1 a3.5,3.5 0 1 0 0.01,0 M0,16 c0,-8 14,-8 14,0",
    "M0,4 h12 v9 h-12 z M14,7 v3 M3,7 v3 M6,7 v3",
    "M0,9 h3 l2,-6 l4,11 l2,-5 h3",
    "M0,3 h14 M0,8 h14 M0,13 h14 M4,1 v4 M10,6 v4 M6,11 v4",
];
/// Icone do menu, branco, em 20 x 20.
pub fn icon(i: usize, scale: f32) -> (usize, usize, Vec<u8>) {
    let svg = format!("<svg xmlns='http://www.w3.org/2000/svg' width='20' height='20'><path transform='translate(3 2)' d='{}' fill='none' stroke='#fff' stroke-width='1.5' stroke-linejoin='round'/></svg>", ICONS[i]);
    let n = (20.0 * scale).round() as u32;
    (n as usize, n as usize, render(&svg, n, n, scale, &Options::default()).take())
}

pub fn save_png(path: &std::path::Path, w: u32, h: u32, rgba: &[u8]) {
    if let Some(mut p) = Pixmap::new(w, h).filter(|p| p.data().len() == rgba.len()) {
        p.data_mut().copy_from_slice(rgba);
        let _ = p.save_png(path);
    }
}
pub fn tray_png(pct: i32, charging: bool) -> Vec<u8> {
    static FONTS: OnceLock<Arc<fontdb::Database>> = OnceLock::new();
    let fonts = FONTS.get_or_init(|| {
        let mut d = fontdb::Database::new();
        if let Ok(f) = std::fs::read(r"C:\Windows\Fonts\segoeuib.ttf") { d.load_font_data(f); }
        Arc::new(d)
    });
    let opt = Options { fontdb: fonts.clone(), font_family: "Segoe UI".into(), ..Default::default() };
    let t = if pct == 0 { "M".into() } else { pct.to_string() };
    let color = if pct > 0 && pct <= 20 && !charging { "#F08A5B" } else { "#5BD6C0" };
    let (size, y) = if t.len() > 2 { (16, 21.5) } else { (21, 23.5) };
    let svg = format!("<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32'><rect width='32' height='32' rx='6' fill='{color}'/><text x='16' y='{y}' text-anchor='middle' font-family='Segoe UI' font-weight='700' font-size='{size}'>{t}</text></svg>");
    render(&svg, 32, 32, 1.0, &opt).encode_png().unwrap_or_default()
}
