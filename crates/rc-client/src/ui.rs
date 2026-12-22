//! Client UI drawing: title screen, multiplayer address entry, loading and
//! error screens, pause menu, chat input, HUD, hotbar and the F3 debug overlay.
//!
//! Everything here draws into a headless [`UiDrawList`] in virtual pixels and
//! is unit-testable without a window or GPU.

use crate::game::GameState;
use crate::menu::{button_layout, MenuState, Rect, Screen};
use rc_render::ui::{Rgba, UiDrawList};

/// Automatic GUI scale: the largest integer scale that keeps at least
/// 320x240 virtual pixels (clamped to 1..=4).
pub fn ui_scale(width: f32, height: f32) -> f32 {
    ((width / 320.0).min(height / 240.0))
        .floor()
        .clamp(1.0, 4.0)
}

/// Extra information shown around the game HUD.
#[derive(Clone, Debug)]
pub struct HudInfo {
    pub fps: f32,
    pub server_label: String,
    pub asset_source: String,
    pub username: String,
    pub sensitivity: f32,
}

impl Default for HudInfo {
    fn default() -> Self {
        Self {
            fps: 0.0,
            server_label: String::from("single-player"),
            asset_source: String::new(),
            username: String::from("Player"),
            sensitivity: 0.5,
        }
    }
}

const WHITE: Rgba = [1.0, 1.0, 1.0, 1.0];
const TEXT: Rgba = [0.92, 0.92, 0.92, 1.0];
const GOLD: Rgba = [1.0, 0.85, 0.25, 1.0];
const RED: Rgba = [1.0, 0.35, 0.35, 1.0];
const GREEN: Rgba = [0.45, 1.0, 0.45, 1.0];
const DIM: Rgba = [0.65, 0.65, 0.7, 1.0];

/// Draw the complete UI for the current screen.
pub fn draw(ui: &mut UiDrawList, menu: &MenuState, game: Option<&GameState>, info: &HudInfo) {
    let [w, h] = ui.virtual_size();
    match &menu.screen {
        Screen::Title { selected } => draw_title(ui, *selected, w, h, info),
        Screen::Multiplayer { address } => {
            draw_multiplayer(ui, address, menu.error.as_deref(), w, h)
        }
        Screen::Connecting { message } => draw_connecting(ui, message, w, h),
        Screen::Disconnected { message } => draw_disconnected(ui, message, w, h),
        Screen::InGame => {
            if let Some(game) = game {
                draw_hud(ui, game, menu.debug, info);
            }
        }
        Screen::Paused { selected } => {
            if let Some(game) = game {
                draw_hud(ui, game, menu.debug, info);
            }
            ui.push_rect(0.0, 0.0, w, h, [0.0, 0.0, 0.0, 0.55]);
            ui.push_text_centered(w * 0.5, h * 0.30, "Game paused", WHITE, 2.0, true);
            let buttons = button_layout(&menu.screen, w, h);
            for (index, button) in buttons.iter().enumerate() {
                draw_button(ui, &button.rect, &button.label, index == *selected);
            }
            ui.push_text_centered(
                w * 0.5,
                h - 18.0,
                "WASD move  Space jump  Ctrl sprint  T chat  F3 debug",
                DIM,
                0.75,
                true,
            );
        }
        Screen::Chat { input } => {
            if let Some(game) = game {
                draw_hud(ui, game, menu.debug, info);
                draw_chat(ui, game, w, h);
            }
            draw_chat_input(ui, input, w, h);
        }
    }
}

fn draw_background(ui: &mut UiDrawList, w: f32, h: f32, top: Rgba, bottom: Rgba) {
    ui.push_gradient(0.0, 0.0, w, h, top, bottom);
}

fn draw_title(ui: &mut UiDrawList, selected: usize, w: f32, h: f32, info: &HudInfo) {
    draw_background(ui, w, h, [0.07, 0.10, 0.18, 1.0], [0.20, 0.13, 0.09, 1.0]);
    // Decorative "terrain" band behind the logo: grass strip over dirt.
    let band_y = h * 0.10;
    ui.push_rect(0.0, band_y, w, h * 0.045, [0.24, 0.46, 0.20, 0.75]);
    ui.push_rect(
        0.0,
        band_y + h * 0.045,
        w,
        h * 0.10,
        [0.30, 0.21, 0.13, 0.65],
    );
    // Subtle vignette bars.
    ui.push_gradient(
        0.0,
        0.0,
        w,
        28.0,
        [0.0, 0.0, 0.0, 0.55],
        [0.0, 0.0, 0.0, 0.0],
    );
    ui.push_gradient(
        0.0,
        h - 34.0,
        w,
        34.0,
        [0.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 0.55],
    );

    ui.push_text_centered(w * 0.5, h * 0.19, "RUSTCRAFT", GOLD, 3.0, true);
    ui.push_text_centered(
        w * 0.5,
        h * 0.31,
        "Java Edition 1.8.9  -  protocol 47",
        TEXT,
        1.0,
        true,
    );
    ui.push_text_centered(
        w * 0.5,
        h * 0.365,
        "A native Rust reimplementation",
        DIM,
        0.75,
        true,
    );

    let buttons = button_layout(&Screen::Title { selected }, w, h);
    for (index, button) in buttons.iter().enumerate() {
        draw_button(ui, &button.rect, &button.label, index == selected);
    }

    ui.push_text(
        4.0,
        h - 11.0,
        "WASD move  Space jump  Ctrl sprint  T chat  F3 debug  Esc pause",
        DIM,
        0.75,
        true,
    );
    ui.push_text(
        w - 4.0 - ui.text_width("RustCraft 1.8.9", 0.75),
        h - 11.0,
        "RustCraft 1.8.9",
        DIM,
        0.75,
        true,
    );
    if !info.asset_source.is_empty() {
        let short = truncate_to_width(ui, &info.asset_source, w - 8.0, 0.75);
        ui.push_text(4.0, h - 21.0, &short, [0.55, 0.55, 0.6, 0.9], 0.75, true);
    }
}

fn draw_multiplayer(ui: &mut UiDrawList, address: &str, error: Option<&str>, w: f32, h: f32) {
    draw_background(ui, w, h, [0.08, 0.10, 0.16, 1.0], [0.05, 0.05, 0.08, 1.0]);
    ui.push_text_centered(w * 0.5, h * 0.16, "Multiplayer", GOLD, 2.0, true);
    ui.push_text_centered(
        w * 0.5,
        h * 0.37,
        "Enter a server address (host or host:port)",
        TEXT,
        1.0,
        true,
    );
    let box_w = (w * 0.62).clamp(190.0, 420.0);
    let box_x = (w - box_w) * 0.5;
    let box_y = h * 0.43;
    ui.push_rect(box_x, box_y, box_w, 20.0, [0.0, 0.0, 0.0, 0.75]);
    ui.push_outline(box_x, box_y, box_w, 20.0, 1.0, [0.55, 0.55, 0.65, 0.9]);
    let cursor = if address.is_empty() {
        "Enter address..."
    } else {
        address
    };
    let text_color = if address.is_empty() {
        [0.45, 0.45, 0.5, 1.0]
    } else {
        WHITE
    };
    ui.push_text(box_x + 4.0, box_y + 6.0, cursor, text_color, 1.0, true);
    if !address.is_empty() {
        let cx = box_x + 4.0 + ui.text_width(address, 1.0) + 1.0;
        ui.push_rect(cx, box_y + 4.0, 1.0, 12.0, WHITE);
    }
    if let Some(err) = error {
        ui.push_text_centered(w * 0.5, h * 0.52, err, RED, 0.75, true);
    }
    let buttons = button_layout(&menu_screen_multiplayer(address), w, h);
    for (index, button) in buttons.iter().enumerate() {
        draw_button(ui, &button.rect, &button.label, index == 0);
    }
    ui.push_text_centered(
        w * 0.5,
        h - 12.0,
        "Enter connect  -  Esc back",
        DIM,
        0.75,
        true,
    );
}

fn menu_screen_multiplayer(address: &str) -> Screen {
    Screen::Multiplayer {
        address: address.to_string(),
    }
}

fn draw_connecting(ui: &mut UiDrawList, message: &str, w: f32, h: f32) {
    draw_background(ui, w, h, [0.08, 0.10, 0.16, 1.0], [0.03, 0.03, 0.05, 1.0]);
    ui.push_text_centered(w * 0.5, h * 0.34, "Connecting", GOLD, 2.0, true);
    ui.push_text_centered(w * 0.5, h * 0.46, message, TEXT, 1.0, true);
    // Simple animated-looking progress bar (static fill in the UI draw list).
    let bar_w = (w * 0.5).clamp(160.0, 360.0);
    let bar_x = (w - bar_w) * 0.5;
    ui.push_rect(bar_x, h * 0.52, bar_w, 4.0, [0.15, 0.15, 0.2, 1.0]);
    ui.push_rect(bar_x, h * 0.52, bar_w * 0.35, 4.0, GREEN);
    let buttons = button_layout(
        &Screen::Connecting {
            message: message.to_string(),
        },
        w,
        h,
    );
    for button in &buttons {
        draw_button(ui, &button.rect, &button.label, false);
    }
}

fn draw_disconnected(ui: &mut UiDrawList, message: &str, w: f32, h: f32) {
    draw_background(ui, w, h, [0.16, 0.06, 0.06, 1.0], [0.04, 0.02, 0.02, 1.0]);
    ui.push_text_centered(w * 0.5, h * 0.20, "Disconnected", RED, 2.0, true);
    let lines = wrap_text(ui, message, w - 40.0, 1.0);
    let mut y = h * 0.34;
    for line in lines.iter().take(8) {
        ui.push_text_centered(w * 0.5, y, line, TEXT, 1.0, true);
        y += 11.0;
    }
    let buttons = button_layout(
        &Screen::Disconnected {
            message: message.to_string(),
        },
        w,
        h,
    );
    for button in &buttons {
        draw_button(ui, &button.rect, &button.label, false);
    }
}

/// Draw one button with a vanilla-like bevel.
pub fn draw_button(ui: &mut UiDrawList, rect: &Rect, label: &str, highlighted: bool) {
    let fill = if highlighted {
        [0.32, 0.42, 0.62, 1.0]
    } else {
        [0.20, 0.22, 0.28, 1.0]
    };
    ui.push_rect(rect.x, rect.y, rect.w, rect.h, fill);
    ui.push_outline(rect.x, rect.y, rect.w, rect.h, 1.0, [0.0, 0.0, 0.0, 0.85]);
    if highlighted {
        ui.push_outline(
            rect.x + 1.0,
            rect.y + 1.0,
            rect.w - 2.0,
            rect.h - 2.0,
            1.0,
            GOLD,
        );
    }
    let text_y = rect.y + (rect.h - ui.font().line_height(1.0)) * 0.5;
    ui.push_text_centered(
        rect.x + rect.w * 0.5,
        text_y,
        label,
        if highlighted { WHITE } else { TEXT },
        1.0,
        true,
    );
}

fn draw_hud(ui: &mut UiDrawList, game: &GameState, debug: bool, info: &HudInfo) {
    let [w, h] = ui.virtual_size();

    // Crosshair.
    let cx = w * 0.5;
    let cy = h * 0.5;
    let cross: Rgba = [1.0, 1.0, 1.0, 0.75];
    ui.push_rect(cx - 4.0, cy - 0.75, 8.0, 1.5, cross);
    ui.push_rect(cx - 0.75, cy - 4.0, 1.5, 8.0, cross);

    // Hotbar geometry.
    let slot = 20.0;
    let bar_w = slot * 9.0 + 2.0;
    let bar_x = (w - bar_w) * 0.5;
    let bar_y = h - 23.0;
    ui.push_rect(
        bar_x - 1.0,
        bar_y - 1.0,
        bar_w + 2.0,
        22.0,
        [0.0, 0.0, 0.0, 0.55],
    );
    for i in 0..9usize {
        let x = bar_x + 1.0 + i as f32 * slot;
        let selected = i == game.hotbar as usize;
        ui.push_rect(
            x + 1.0,
            bar_y + 1.0,
            slot - 2.0,
            slot - 2.0,
            [0.16, 0.16, 0.18, 0.72],
        );
        let slot_ref = game.hotbar_slot(i);
        if slot_ref.item_id > 0 {
            let color = item_color(slot_ref.item_id as u16, slot_ref.damage as u8);
            ui.push_rect(x + 3.0, bar_y + 3.0, slot - 6.0, slot - 6.0, color);
            if slot_ref.count > 1 {
                let count = slot_ref.count.to_string();
                let cw = ui.text_width(&count, 0.75);
                ui.push_text(
                    x + slot - 2.0 - cw,
                    bar_y + slot - 9.0,
                    &count,
                    WHITE,
                    0.75,
                    true,
                );
            }
        }
        if selected {
            ui.push_outline(x, bar_y, slot, slot, 2.0, WHITE);
        }
    }
    // Selected item name above the bar.
    let held = game.selected_slot();
    if held.item_id > 0 {
        let name = item_name(held.item_id as u16, held.damage as u8);
        ui.push_text_centered(w * 0.5, bar_y - 26.0, &name, WHITE, 0.75, true);
    }

    // Health (10 hearts, 2 health points each).
    let health_y = bar_y - 10.0;
    for i in 0..10 {
        let x = bar_x + 1.0 + i as f32 * 8.0;
        let filled = game.health >= (i as f32 + 1.0) * 2.0;
        let half = !filled && game.health >= (i as f32 + 0.5) * 2.0;
        ui.push_rect(x, health_y, 6.0, 6.0, [0.12, 0.02, 0.02, 1.0]);
        if filled {
            ui.push_rect(x + 1.0, health_y + 1.0, 4.0, 4.0, [0.9, 0.15, 0.2, 1.0]);
        } else if half {
            ui.push_rect(x + 1.0, health_y + 1.0, 2.0, 4.0, [0.9, 0.15, 0.2, 1.0]);
        }
    }
    // Hunger (10 shanks, 2 food points each).
    for i in 0..10 {
        let x = bar_x + bar_w - 7.0 - i as f32 * 8.0;
        let filled = game.food >= (i + 1) * 2;
        let half = !filled && game.food > i * 2;
        ui.push_rect(x, health_y, 6.0, 6.0, [0.08, 0.04, 0.02, 1.0]);
        if filled {
            ui.push_rect(x + 1.0, health_y + 1.0, 4.0, 4.0, [0.80, 0.52, 0.22, 1.0]);
        } else if half {
            ui.push_rect(x + 1.0, health_y + 1.0, 2.0, 4.0, [0.80, 0.52, 0.22, 1.0]);
        }
    }
    // Experience bar and level.
    let xp_y = bar_y - 3.0;
    ui.push_rect(bar_x, xp_y, bar_w, 2.0, [0.08, 0.20, 0.07, 1.0]);
    let fraction = game.xp_bar.clamp(0.0, 1.0);
    ui.push_rect(bar_x, xp_y, bar_w * fraction, 2.0, [0.55, 0.95, 0.25, 1.0]);
    if game.xp_level > 0 {
        let lvl = game.xp_level.to_string();
        let lw = ui.text_width(&lvl, 0.75);
        ui.push_outline(
            bar_x + bar_w * 0.5 - lw * 0.5 - 2.0,
            xp_y - 9.0,
            lw + 4.0,
            10.0,
            1.0,
            [0.0, 0.0, 0.0, 0.8],
        );
        ui.push_text(
            bar_x + bar_w * 0.5 - lw * 0.5,
            xp_y - 8.0,
            &lvl,
            GREEN,
            0.75,
            true,
        );
    }

    // Chat history (up to 10 recent lines that have not faded).
    let mut chat_y = bar_y - 46.0;
    let recent: Vec<_> = game
        .chat
        .iter()
        .filter(|line| line.age < 200 && line.position != 2)
        .rev()
        .take(10)
        .collect();
    for line in recent.iter().rev() {
        let alpha = ((200u32.saturating_sub(line.age)) as f32 / 20.0).clamp(0.0, 1.0);
        let text_w = ui.text_width(&line.text, 0.875);
        ui.push_rect(
            2.0,
            chat_y - 1.0,
            text_w + 6.0,
            10.0,
            [0.0, 0.0, 0.0, 0.45 * alpha],
        );
        ui.push_text(5.0, chat_y, &line.text, [1.0, 1.0, 1.0, alpha], 0.875, true);
        chat_y += 10.0;
        if chat_y > bar_y - 14.0 {
            break;
        }
    }

    // Player list when other players are online.
    if game.players.len() > 1 {
        let mut y = 4.0;
        ui.push_rect(
            w - 104.0,
            2.0,
            100.0,
            (game.players.len().min(10) as f32) * 9.0 + 4.0,
            [0.0, 0.0, 0.0, 0.4],
        );
        for entry in game.players.values().take(10) {
            ui.push_text(w - 101.0, y, &entry.name, TEXT, 0.75, true);
            y += 9.0;
        }
    }

    if debug {
        draw_debug(ui, game, info, w);
    }
}

fn draw_debug(ui: &mut UiDrawList, game: &GameState, info: &HudInfo, _w: f32) {
    let p = game.player.position;
    let chunk = game.player_chunk();
    let facing = facing_name(game.player.yaw);
    let biome = game.world.biome_at(p.x.floor() as i32, p.z.floor() as i32);
    let mut lines: Vec<String> = vec![
        format!(
            "RustCraft 1.8.9 (protocol 47)  {} fps",
            info.fps.round() as i64
        ),
        format!("XYZ: {:.3} / {:.3} / {:.3}", p.x, p.y, p.z),
        format!(
            "Block: {} {} {}   Chunk: {} {}",
            p.x.floor() as i32,
            p.y.floor() as i32,
            p.z.floor() as i32,
            chunk.x,
            chunk.z
        ),
        format!(
            "Facing: {} ({})  Yaw {:.1} Pitch {:.1}",
            facing,
            horizontal_facing(game.player.yaw),
            game.player.yaw,
            game.player.pitch
        ),
        format!(
            "Biome: {}  Light: sky {} block {}",
            biome,
            game.world.sky_light(rc_core::BlockPos::new(
                p.x.floor() as i32,
                (p.y + 1.62).floor() as i32,
                p.z.floor() as i32
            )),
            game.world.block_light(rc_core::BlockPos::new(
                p.x.floor() as i32,
                (p.y + 1.62).floor() as i32,
                p.z.floor() as i32
            ))
        ),
        format!(
            "Mode: {}  Health {:.1} Food {}  World time {}",
            game_mode_name(game),
            game.health,
            game.food,
            game.world_time.rem_euclid(24000)
        ),
        format!(
            "Chunks: {} loaded ({} received, {} errors)  Entities: {}  Players: {}",
            game.world.len(),
            game.chunks_received,
            game.chunk_errors,
            game.entities.len(),
            game.players.len()
        ),
        format!(
            "Target: {}",
            match &game.target {
                Some(hit) => format!(
                    "{:?} {}:{} @ {:.2}",
                    hit.pos,
                    hit.state.id(),
                    hit.state.meta(),
                    hit.distance
                ),
                None => String::from("none"),
            }
        ),
        format!(
            "Server: {}  Corrections: {}  On ground: {}",
            info.server_label, game.corrections, game.player.on_ground
        ),
        format!("Assets: {}", info.asset_source),
    ];
    if game.digging.is_some() {
        lines.push(String::from("Digging..."));
    }
    let width = lines
        .iter()
        .map(|l| ui.text_width(l, 0.75))
        .fold(0.0f32, f32::max)
        + 8.0;
    let height = lines.len() as f32 * 9.0 + 6.0;
    ui.push_rect(2.0, 2.0, width, height, [0.0, 0.0, 0.0, 0.5]);
    for (i, line) in lines.iter().enumerate() {
        ui.push_text(
            5.0,
            5.0 + i as f32 * 9.0,
            line,
            [0.85, 1.0, 0.85, 1.0],
            0.75,
            false,
        );
    }
}

fn draw_chat(ui: &mut UiDrawList, game: &GameState, w: f32, h: f32) {
    // Full recent chat history while typing, anchored above the input bar.
    let lines: Vec<_> = game.chat.iter().rev().take(10).collect();
    let mut y = h - 32.0 - lines.len() as f32 * 10.0;
    for line in lines.iter().rev() {
        let text_w = ui.text_width(&line.text, 1.0);
        let clamped = text_w.min(w - 10.0);
        ui.push_rect(2.0, y - 1.0, clamped + 6.0, 11.0, [0.0, 0.0, 0.0, 0.5]);
        ui.push_text(5.0, y, &line.text, WHITE, 1.0, true);
        y += 10.0;
    }
}

fn draw_chat_input(ui: &mut UiDrawList, input: &str, w: f32, h: f32) {
    ui.push_rect(0.0, h - 14.0, w, 14.0, [0.0, 0.0, 0.0, 0.65]);
    let shown = format!("{input}_");
    ui.push_text(4.0, h - 11.0, &shown, WHITE, 1.0, true);
    ui.push_text(
        w - 4.0 - ui.text_width("Enter send  Esc cancel", 0.75),
        h - 26.0,
        "Enter send  Esc cancel",
        DIM,
        0.75,
        true,
    );
}

/// Short display name of an item/block for the hotbar label.
pub fn item_name(item_id: u16, meta: u8) -> String {
    if item_id == 0 {
        return String::from("Air");
    }
    let registry = rc_core::block_registry();
    if let Some(def) = registry.by_id(item_id) {
        return def.display_name_for_meta(meta & 0x0f);
    }
    if let Some(def) = rc_core::item_registry().by_id(item_id) {
        return def.display_name.clone();
    }
    format!("Item {item_id}")
}

/// A distinct colour per item id, roughly matching common block colours.
pub fn item_color(item_id: u16, meta: u8) -> Rgba {
    let known: Option<[f32; 3]> = match item_id {
        1 => Some([0.52, 0.52, 0.52]),
        2 => Some([0.55, 0.38, 0.24]),
        3 => Some([0.44, 0.35, 0.22]),
        4 => Some([0.48, 0.48, 0.48]),
        5 => Some([0.66, 0.52, 0.33]),
        12 => Some([0.86, 0.81, 0.64]),
        13 => Some([0.53, 0.49, 0.49]),
        17 => Some([0.42, 0.33, 0.20]),
        20 => Some([0.75, 0.86, 0.92]),
        24 => Some([0.82, 0.76, 0.55]),
        45 => Some([0.59, 0.31, 0.25]),
        _ => None,
    };
    if let Some(rgb) = known {
        return [rgb[0], rgb[1], rgb[2], 1.0];
    }
    let h = item_id as u32 * 37 + meta as u32 * 11;
    let r = 0.35 + ((h & 7) as f32) * 0.07;
    let g = 0.35 + (((h >> 3) & 7) as f32) * 0.07;
    let b = 0.35 + (((h >> 6) & 7) as f32) * 0.07;
    [r, g, b, 1.0]
}

fn game_mode_name(game: &GameState) -> &'static str {
    match game.game_mode {
        rc_core::GameMode::Survival => "Survival",
        rc_core::GameMode::Creative => "Creative",
        rc_core::GameMode::Adventure => "Adventure",
        rc_core::GameMode::Spectator => "Spectator",
    }
}

/// Facing name from yaw (0 = south, 90 = west, 180 = north, 270 = east).
pub fn facing_name(yaw: f32) -> &'static str {
    let y = yaw.rem_euclid(360.0);
    if !(45.0..315.0).contains(&y) {
        "south"
    } else if y < 135.0 {
        "west"
    } else if y < 225.0 {
        "north"
    } else {
        "east"
    }
}

/// Axis letter used by the vanilla debug overlay (towards +X, +Z, -X, -Z).
pub fn horizontal_facing(yaw: f32) -> &'static str {
    let y = yaw.rem_euclid(360.0);
    if !(45.0..315.0).contains(&y) {
        "+Z"
    } else if y < 135.0 {
        "-X"
    } else if y < 225.0 {
        "-Z"
    } else {
        "+X"
    }
}

/// Greedy word wrap using the draw list's font metrics.
pub fn wrap_text(ui: &UiDrawList, text: &str, max_width: f32, scale: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            if !current.is_empty() && ui.text_width(&candidate, scale) > max_width {
                lines.push(std::mem::take(&mut current));
                current = word.to_string();
            } else {
                current = candidate;
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn truncate_to_width(ui: &UiDrawList, text: &str, max_width: f32, scale: f32) -> String {
    if ui.text_width(text, scale) <= max_width {
        return text.to_string();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let candidate = format!("{out}{ch}");
        if ui.text_width(&format!("{candidate}..."), scale) > max_width {
            break;
        }
        out = candidate;
    }
    format!("{out}...")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::MenuInput;
    use rc_render::FontMetrics;

    fn test_ui(w: f32, h: f32) -> UiDrawList {
        UiDrawList::with_font(
            w,
            h,
            FontMetrics::for_region([0.0, 0.0, 1.0, 1.0]),
            [0.0, 0.0, 0.01, 0.01],
        )
    }

    fn game_with_chunks() -> GameState {
        let mut g = GameState::new("Tester");
        let mut out = Vec::new();
        g.handle_packet(
            rc_proto::packets::play::clientbound::Packet::Login(
                rc_proto::packets::play::clientbound::Login {
                    entity_id: 1,
                    game_mode: 1,
                    dimension: 0,
                    difficulty: 2,
                    max_players: 20,
                    level_type: String::from("default"),
                    reduced_debug_info: false,
                },
            ),
            &mut out,
        );
        g.init_creative_hotbar(&mut out);
        g.push_chat("<Alex> Hello world", 0);
        g
    }

    #[test]
    fn ui_scale_matches_auto_rule() {
        assert_eq!(ui_scale(1280.0, 720.0), 3.0);
        assert_eq!(ui_scale(854.0, 480.0), 2.0);
        assert_eq!(ui_scale(320.0, 240.0), 1.0);
        assert_eq!(ui_scale(3840.0, 2160.0), 4.0);
        assert_eq!(ui_scale(100.0, 100.0), 1.0);
    }

    #[test]
    fn every_screen_draws_quads() {
        let mut menu = MenuState::new();
        let info = HudInfo {
            fps: 60.0,
            server_label: String::from("127.0.0.1:25565"),
            asset_source: String::from("built-in fallback pack"),
            ..HudInfo::default()
        };
        let game = game_with_chunks();
        // Title
        let mut ui = test_ui(426.0, 240.0);
        draw(&mut ui, &menu, None, &info);
        assert!(ui.quad_count() > 20, "title quads {}", ui.quad_count());
        // Multiplayer with error text
        menu.handle_input(MenuInput::Down);
        menu.handle_input(MenuInput::Confirm);
        menu.error = Some(String::from("invalid port"));
        menu.handle_input(MenuInput::Char('a'));
        let mut ui = test_ui(426.0, 240.0);
        draw(&mut ui, &menu, None, &info);
        assert!(ui.quad_count() > 8, "multiplayer quads {}", ui.quad_count());
        // Connecting
        menu.show_connecting("Connecting to localhost:25565...");
        let mut ui = test_ui(426.0, 240.0);
        draw(&mut ui, &menu, None, &info);
        assert!(ui.quad_count() > 5);
        // Disconnected
        menu.disconnect("Connection refused");
        let mut ui = test_ui(426.0, 240.0);
        draw(&mut ui, &menu, None, &info);
        assert!(ui.quad_count() > 5);
        // In game HUD, debug off then on
        menu.enter_game();
        let mut ui = test_ui(426.0, 240.0);
        draw(&mut ui, &menu, Some(&game), &info);
        let hud_quads = ui.quad_count();
        assert!(hud_quads > 40, "hud quads {hud_quads}");
        menu.debug = true;
        let mut ui_dbg = test_ui(426.0, 240.0);
        draw(&mut ui_dbg, &menu, Some(&game), &info);
        assert!(
            ui_dbg.quad_count() > hud_quads,
            "debug overlay should add quads"
        );
        // Paused
        menu.debug = false;
        menu.handle_input(MenuInput::Cancel);
        let mut ui = test_ui(426.0, 240.0);
        draw(&mut ui, &menu, Some(&game), &info);
        assert!(ui.quad_count() > hud_quads);
        // Chat
        menu.enter_game();
        menu.open_chat("/");
        for c in "help".chars() {
            menu.handle_input(MenuInput::Char(c));
        }
        let mut ui = test_ui(320.0, 240.0);
        draw(&mut ui, &menu, Some(&game), &info);
        assert!(ui.quad_count() > 20);
    }

    #[test]
    fn helper_formatting_and_lookups() {
        assert_eq!(facing_name(0.0), "south");
        assert_eq!(facing_name(90.0), "west");
        assert_eq!(facing_name(180.0), "north");
        assert_eq!(facing_name(270.0), "east");
        assert_eq!(facing_name(-90.0), "east");
        assert_eq!(horizontal_facing(90.0), "-X");
        assert_eq!(horizontal_facing(0.0), "+Z");
        assert_eq!(item_name(1, 0), "Stone");
        assert_ne!(item_name(1, 0), item_name(2, 0));
        assert_eq!(item_color(1, 0), [0.52, 0.52, 0.52, 1.0]);
        let ui = test_ui(200.0, 100.0);
        let lines = wrap_text(
            &ui,
            "the quick brown fox jumps over the lazy dog",
            60.0,
            1.0,
        );
        assert!(lines.len() > 1);
        assert!(lines
            .iter()
            .all(|l| ui.text_width(l, 1.0) <= 60.0 || !l.contains(' ')));
        let long = "abcdefghijklmnopqrstuvwxyz0123456789";
        let cut = truncate_to_width(&ui, long, 30.0, 1.0);
        assert!(cut.ends_with("..."));
        assert!(ui.text_width(&cut, 1.0) <= 30.0);
    }
}
