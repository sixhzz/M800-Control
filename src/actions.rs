//! Acoes dos botoes. As que cabem no mouse sao gravadas nele; as "soft" sao feitas pelo programa.
use crate::device::{hex, unhex};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MapVirtualKeyW;

pub const COUNT: usize = 7;
pub const NAMES: [&str; COUNT] = ["Botão esquerdo", "Botão direito", "Botão do meio", "Lateral de trás", "Lateral da frente", "Botão de DPI", "Botão de baixo"];
const FACTORY: [[u8; 3]; COUNT] = [[0x10, 1, 0], [0x10, 2, 0], [0x10, 4, 0], [0x10, 8, 0], [0x10, 16, 0], [0x13, 3, 0], [0x15, 3, 0]];
const FACTORY_LABEL: [&str; COUNT] = ["Clique esquerdo", "Clique direito", "Clique do meio", "Voltar", "Avançar", "Próximo DPI", "Próxima taxa"];

#[rustfmt::skip]
const LABELS: &[(&str, &str)] = &[
    ("none", "Desativado"), ("double", "Clique duplo"), ("profile", "Próximo perfil"), ("rate", "Próxima taxa"),
    ("m:1", "Clique esquerdo"), ("m:2", "Clique direito"), ("m:4", "Clique do meio"), ("m:8", "Voltar"), ("m:16", "Avançar"),
    ("dpi:1", "Aumentar DPI"), ("dpi:2", "Diminuir DPI"), ("dpi:3", "Próximo DPI"),
    ("sys:1", "Desligar o PC"), ("sys:2", "Suspender o PC"), ("sys:4", "Acordar o PC"),
    ("keys:17,67", "Copiar"), ("keys:17,86", "Colar"), ("keys:17,88", "Recortar"), ("keys:17,90", "Desfazer"), ("keys:17,89", "Refazer"),
    ("keys:17,83", "Salvar"), ("keys:17,65", "Selecionar tudo"), ("keys:17,70", "Localizar"), ("keys:17,78", "Novo"), ("keys:17,79", "Abrir"), ("keys:17,80", "Imprimir"),
    ("keys:17,107", "Aumentar zoom"), ("keys:17,109", "Diminuir zoom"), ("keys:17,87", "Fechar aba"), ("keys:17,16,84", "Reabrir aba"),
    ("keys:179", "Tocar ou pausar"), ("keys:176", "Próxima faixa"), ("keys:177", "Faixa anterior"), ("keys:178", "Parar"), ("keys:175", "Aumentar volume"), ("keys:174", "Diminuir volume"), ("keys:173", "Silenciar"), ("keys:181", "Abrir o reprodutor"),
    ("keys:91,16,83", "Capturar parte da tela"), ("keys:91,68", "Mostrar área de trabalho"), ("keys:91,9", "Visão de tarefas"), ("keys:91,76", "Bloquear o PC"), ("keys:91,69", "Abrir pastas"), ("keys:18,9", "Alternar janela"),
    ("keys:183", "Calculadora"), ("keys:180", "E-mail"), ("keys:182", "Este computador"), ("keys:172", "Navegador"), ("keys:168", "Atualizar página"),
];

#[rustfmt::skip]
pub const GROUPS: [(&str, &[&str]); 6] = [
    ("Mouse", &["default", "m:1", "m:2", "m:4", "m:8", "m:16", "double", "dpi:3", "dpi:1", "dpi:2", "rate", "none"]),
    ("Teclado", &["keys:17,67", "keys:17,86", "keys:17,88", "keys:17,90", "keys:17,89", "keys:17,83", "keys:17,65", "keys:17,70", "keys:17,78", "keys:17,79", "keys:17,80", "keys:17,107", "keys:17,109", "keys:17,87", "keys:17,16,84"]),
    ("Mídia", &["keys:179", "keys:176", "keys:177", "keys:178", "keys:175", "keys:174", "keys:173", "keys:181"]),
    ("Windows", &["keys:91,16,83", "keys:91,68", "keys:91,9", "keys:18,9", "keys:91,76", "keys:91,69", "keys:183", "keys:180", "keys:182", "keys:172", "keys:168", "sys:2", "sys:1", "sys:4"]),
    ("Macro", &[]),
    ("Programa", &["profile"]),
];

fn labels() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    LABELS.iter()
}
fn find_label(id: &str) -> Option<&'static str> {
    labels().find(|l| l.0 == id).map(|l| l.1)
}

pub type Map = Vec<String>;
pub fn new_map() -> Map {
    vec!["default".into(); COUNT]
}
pub fn fix_map(m: &[String]) -> Map {
    let mut n = new_map();
    match m.len() {
        3 => n[2..5].clone_from_slice(m), // versao 1.0: so meio e laterais
        COUNT => n = m.to_vec(),
        _ => {}
    }
    for (i, id) in n.iter_mut().enumerate() {
        if encode(i, id).is_none() || soft(id) && !can_soft(i) {
            *id = "default".into();
        }
    }
    n
}
pub fn soft(id: &str) -> bool {
    id == "profile" || id.starts_with("macro:") || id.starts_with("run:")
}
pub fn can_soft(b: usize) -> bool {
    (2..=4).contains(&b)
}

pub fn label(b: usize, id: &str) -> String {
    if id == "default" {
        return FACTORY_LABEL[b].into();
    }
    if let Some(l) = find_label(id) {
        return l.into();
    }
    match id.split_once(':') {
        Some(("keys", k)) => k.split(',').filter_map(|x| x.parse().ok()).map(key_name).collect::<Vec<_>>().join(" + "),
        Some(("fire", p)) => format!("Disparo rápido, {} cliques", p.split(',').nth(1).unwrap_or("?")),
        Some(("macro", m)) => format!("Macro {m}"),
        Some(("run", p)) => format!("Abrir {}", std::path::Path::new(p).file_stem().unwrap_or_default().to_string_lossy()),
        _ => "Função do programa da Delux".into(),
    }
}

#[rustfmt::skip]
pub fn key_name(vk: i32) -> String {
    let s = match vk {
        1 => "Clique esquerdo", 2 => "Clique direito", 4 => "Clique do meio", 5 => "Voltar", 6 => "Avançar",
        8 => "Backspace", 9 => "Tab", 13 => "Enter", 16 | 160 => "Shift", 161 => "Shift direito", 17 | 162 => "Ctrl", 163 => "Ctrl direito",
        18 | 164 => "Alt", 165 => "Alt Gr", 20 => "Caps Lock", 27 => "Esc", 32 => "Espaço", 33 => "Page Up", 34 => "Page Down", 35 => "End", 36 => "Home",
        37 => "Seta esquerda", 38 => "Seta para cima", 39 => "Seta direita", 40 => "Seta para baixo", 44 => "Print Screen", 45 => "Insert", 46 => "Delete", 91 | 92 => "Win",
        106 => "Num *", 107 => "Num +", 109 => "Num -", 110 => "Num ,", 111 => "Num /",
        19 => "Pause", 93 => "Menu", 144 => "Num Lock", 145 => "Scroll Lock",
        _ => "",
    };
    if !s.is_empty() {
        return s.into();
    }
    if (96..=105).contains(&vk) {
        return format!("Num {}", vk - 96);
    }
    if let Some(l) = find_label(&format!("keys:{vk}")) {
        return l.into();
    }
    if let Some(ch) = char::from_u32(map_key(vk, 2) & 0x7FFF).filter(|c| *c > ' ') {
        return ch.to_uppercase().collect();
    }
    if (112..=135).contains(&vk) { format!("F{}", vk - 111) } else { format!("Tecla {vk}") }
}

// ---- codigo de 3 bytes do mouse
fn map_key(vk: i32, kind: u32) -> u32 {
    // SAFETY: consulta pura a tabela do layout de teclado.
    unsafe { MapVirtualKeyW(vk as u32, kind) }
}
/// Codigo de varredura do Windows -> codigo USB, valido em qualquer layout de teclado.
#[rustfmt::skip]
const SCAN: [u8; 89] = [
    0, 0x29, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2D, 0x2E, 0x2A, 0x2B, 0x14, 0x1A, 8, 0x15, 0x17, 0x1C, 0x18, 0x0C, 0x12, 0x13, 0x2F, 0x30, 0x28, 0, 4, 0x16, 7, 9, 0x0A, 0x0B, 0x0D, 0x0E, 0x0F, 0x33, 0x34, 0x35,
    0, 0x31, 0x1D, 0x1B, 6, 0x19, 5, 0x11, 0x10, 0x36, 0x37, 0x38, 0, 0x55, 0, 0x2C, 0x39, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x53, 0x47, 0x5F, 0x60, 0x61, 0x56, 0x5C, 0x5D, 0x5E, 0x57, 0x59, 0x5A, 0x5B, 0x62, 0x63, 0, 0, 0x64, 0x44, 0x45,
];
#[rustfmt::skip]
fn usb(vk: i32) -> u8 {
    match vk {
        33 => 0x4B, 34 => 0x4E, 35 => 0x4D, 36 => 0x4A, 37 => 0x50, 38 => 0x52, 39 => 0x4F, 40 => 0x51,
        19 => 0x48, 44 => 0x46, 45 => 0x49, 46 => 0x4C, 93 => 0x65, 111 => 0x54, 144 => 0x53, 145 => 0x47,
        _ => match map_key(vk, 0) { 0x73 => 0x87, 0x7E => 0x85, c => SCAN.get(c as usize).copied().unwrap_or(0) },
    }
}
#[rustfmt::skip]
const CONSUMER: [(i32, u16); 18] = [
    (173, 0xE2), (174, 0xEA), (175, 0xE9), (176, 0xB5), (177, 0xB6), (178, 0xB7), (179, 0xCD), (180, 0x18A), (181, 0x183), (182, 0x194), (183, 0x192),
    (166, 0x224), (167, 0x225), (168, 0x227), (169, 0x226), (170, 0x221), (171, 0x22A), (172, 0x223),
];
fn mod_bit(vk: i32) -> u8 {
    match vk {
        17 | 162 => 1,
        16 | 160 => 2,
        18 | 164 => 4,
        91 => 8,
        163 => 16,
        161 => 32,
        165 => 64,
        92 => 128,
        _ => 0,
    }
}

/// Codigo gravado no mouse, ou None se a acao nao existir.
pub fn encode(b: usize, id: &str) -> Option<[u8; 3]> {
    if id == "default" || soft(id) {
        return Some(FACTORY[b]);
    }
    match id {
        "none" => return Some([0, 0, 0]),
        "double" => return Some([0x14, 0x78, 2]),
        "rate" => return Some([0x15, 3, 0]),
        _ => {}
    }
    let (kind, v) = id.split_once(':')?;
    if kind == "raw" {
        return unhex(v)?.try_into().ok();
    }
    let n = v.split(',').map(|x| x.trim().parse::<i32>().ok()).collect::<Option<Vec<_>>>()?;
    let byte = |i: usize| n.get(i).and_then(|x| u8::try_from(*x).ok()).filter(|x| *x > 0);
    match kind {
        "m" => byte(0).filter(|x| [1, 2, 4, 8, 16].contains(x)).map(|x| [0x10, x, 0]),
        "dpi" => byte(0).filter(|x| *x <= 3).map(|x| [0x13, x, 0]),
        "sys" => byte(0).filter(|x| [1, 2, 4].contains(x)).map(|x| [0x40, x, 0]),
        "fire" => Some([0x14, byte(0)?, byte(1)?]),
        "keys" => {
            if let [k] = n[..] {
                if let Some((_, c)) = CONSUMER.iter().find(|c| c.0 == k) {
                    return Some([0x30, *c as u8, (*c >> 8) as u8]);
                }
            }
            let (mut mods, mut key) = (0, 0);
            for k in n {
                match mod_bit(k) {
                    0 if key != 0 => return None,
                    0 => key = Some(usb(k)).filter(|u| *u != 0)?,
                    m => mods |= m,
                }
            }
            Some([0x20, mods, key])
        }
        _ => None,
    }
}
fn encode_or_factory(b: usize, id: &str) -> [u8; 3] {
    encode(b, id).unwrap_or(FACTORY[b])
}
pub fn encode_map(m: &[String]) -> [u8; 21] {
    let mut r = [0; 21];
    for i in 0..COUNT {
        r[i * 3..i * 3 + 3].copy_from_slice(&encode_or_factory(i, &m[i]));
    }
    r
}
pub fn has_left(m: &[String]) -> bool {
    (0..COUNT).any(|i| encode_or_factory(i, &m[i])[..2] == [0x10, 1])
}

pub fn decode(b: usize, c: [u8; 3]) -> String {
    if c == FACTORY[b] {
        return "default".into();
    }
    if let Some(l) = labels().find(|l| !soft(l.0) && encode(b, l.0) == Some(c)) {
        return l.0.into();
    }
    let raw = || format!("raw:{}", hex(&c));
    match c {
        [0x14, a, n] if a > 0 && n > 0 => format!("fire:{a},{n}"),
        [0x30, lo, hi] => CONSUMER.iter().find(|x| x.1.to_le_bytes() == [lo, hi]).map_or_else(raw, |x| format!("keys:{}", x.0)),
        [0x20, mods, key] => {
            let mut l: Vec<i32> = [17, 16, 18, 91, 163, 161, 165, 92].iter().enumerate().filter(|(i, _)| mods & 1 << i != 0).map(|(_, v)| *v).collect();
            if key != 0 {
                match (8..255).find(|v| mod_bit(*v) == 0 && !CONSUMER.iter().any(|x| x.0 == *v) && usb(*v) == key) {
                    Some(v) => l.push(v),
                    None => return raw(),
                }
            }
            if l.is_empty() {
                return raw();
            }
            format!("keys:{}", l.iter().map(i32::to_string).collect::<Vec<_>>().join(","))
        }
        _ => raw(),
    }
}
/// Junta o que esta no mouse com o perfil, mantendo as acoes feitas pelo programa.
pub fn merge(mine: &[String], device: &[u8]) -> Map {
    (0..COUNT)
        .map(|i| {
            let c = [device[i * 3], device[i * 3 + 1], device[i * 3 + 2]];
            if encode(i, &mine[i]) == Some(c) { mine[i].clone() } else { decode(i, c) }
        })
        .collect()
}
pub fn tab_of(id: &str) -> usize {
    match id.split_once(':').map(|x| x.0) {
        Some("macro") => 4,
        Some("run") => 5,
        Some("fire") => 0,
        k => GROUPS.iter().position(|g| g.1.contains(&id)).unwrap_or(if k == Some("keys") { 1 } else { 0 }),
    }
}
