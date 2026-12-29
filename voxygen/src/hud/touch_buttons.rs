//! On-screen touch controls for phones (Android), drawn over the game while the
//! pointer is grabbed and hit-tested with the exact same layout.
//!
//! This module is platform-independent so layout and touch-state behaviour can
//! be unit-tested on any host. It provides:
//! - [`overlay`]: pure layout of buttons, anchored context tier, paged expanded
//!   context grid, and the idle movement stick visual.
//! - [`TouchController`]: pure multi-touch state machine owning finger
//!   bindings, game-input ref-counting, stick deadzone/magnitude math, look
//!   scaling, and guaranteed release semantics.

use crate::game_input::GameInput;
use std::collections::HashMap;
use vek::Vec2;

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Sends the input exactly like pressing its key, while held.
    Input(GameInput),
    /// Shows or hides the context grid (acts on press, sends no game input).
    More,
    /// Cycles to the next expanded-grid page (acts on press, no game input).
    NextPage,
    /// Sends the current chat message (acts on press, no game input).
    ChatSend,
}

/// Facts about the player that decide which actions are offered.
#[derive(Clone, Copy, Debug, Default)]
pub struct Context {
    /// The player has a living character that can take actions.
    pub controlling: bool,
    /// The chat panel is currently visible.
    pub chat_visible: bool,
    pub riding: bool,
    /// A mountable entity or block is in interaction range.
    pub has_mount_target: bool,
    /// A tradeable entity is in interaction range.
    pub has_trade_target: bool,
    /// An owned pet can be told to stay or follow.
    pub has_stay_follow_target: bool,
    /// Whether the target pet is currently staying.
    pub pet_staying: bool,
    /// A trade is active; Glide and Sneak inputs are ignored then.
    pub trading: bool,
    pub wielding: bool,
    pub blocking: bool,
    pub gliding: bool,
    /// A glider is equipped, so gliding can start.
    pub has_glider: bool,
    /// A lantern is equipped, so the lantern can be turned on.
    pub has_lantern: bool,
    pub lantern_on: bool,
    /// The scene around the player is dark enough to benefit from a lantern.
    pub is_dark: bool,
    /// An Interact-key target or active dialogue is currently available.
    pub has_interactable: bool,
    pub sneaking: bool,
    pub sitting: bool,
    pub crawling: bool,
    pub dancing: bool,
    pub zoom_locked: bool,
    /// The character has died; keep only menus and the respawn control visible.
    pub dead: bool,
    /// Android chat text input is focused; show only send and hide controls.
    pub chat_input: bool,
}

/// Describes one context action before its text is localised.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    pub kind: Kind,
    /// Fluent message id for the button name.
    pub label_key: &'static str,
    /// Shows the button highlighted, e.g. while gliding.
    pub active: bool,
    /// Disabled buttons are not offered.
    pub enabled: bool,
    /// Stable place in the context list and expanded grid.
    pub slot: usize,
}

/// Number of context action specs; the array in [`ACTIONS`] must match.
pub const CONTEXT_SLOTS: usize = 15;

const ACTIONS: [(GameInput, &str); CONTEXT_SLOTS] = [
    (GameInput::Mount, "hud-mount"),
    (GameInput::Trade, "hud-trade"),
    (GameInput::StayFollow, "hud-stay"),
    (GameInput::ToggleChat, "hud-touch-chat"),
    (GameInput::Block, "hud-touch-block"),
    (GameInput::ToggleLantern, "hud-touch-lantern"),
    (GameInput::Glide, "hud-touch-glide"),
    (GameInput::Sneak, "hud-touch-sneak"),
    (GameInput::Sit, "hud-touch-sit"),
    (GameInput::Crawl, "hud-touch-crawl"),
    (GameInput::Dance, "hud-touch-dance"),
    (GameInput::Greet, "hud-touch-greet"),
    (GameInput::ZoomIn, "hud-touch-zoomin"),
    (GameInput::ZoomOut, "hud-touch-zoomout"),
    (GameInput::ZoomLock, "hud-touch-zoomlock"),
];

/// Returns every context action, in slot order.
pub fn layout(ctx: &Context) -> Vec<Spec> {
    ACTIONS
        .into_iter()
        .enumerate()
        .map(|(slot, (input, label_key))| {
            let (active, enabled) = state_of(ctx, input);
            let label_key = match input {
                GameInput::Mount if ctx.riding => "hud-unmount",
                GameInput::StayFollow if ctx.pet_staying => "hud-follow",
                GameInput::StayFollow => "hud-stay",
                GameInput::ToggleWield if ctx.wielding => "hud-touch-sheathe",
                _ => label_key,
            };
            Spec {
                kind: Kind::Input(input),
                label_key,
                active,
                enabled,
                slot,
            }
        })
        .collect()
}

/// Whether an action is lit up, and whether the current state offers it.
fn state_of(ctx: &Context, input: GameInput) -> (bool, bool) {
    let ready = ctx.controlling && !ctx.riding && !ctx.dead;
    let still = ready && !ctx.gliding;
    let glider = ctx.gliding || ctx.has_glider;
    let lantern = ctx.has_lantern || ctx.lantern_on;
    match input {
        GameInput::Mount => (
            ctx.riding,
            ctx.controlling && !ctx.dead && (ctx.riding || ctx.has_mount_target),
        ),
        GameInput::Trade => (
            false,
            ctx.controlling && !ctx.dead && !ctx.trading && ctx.has_trade_target,
        ),
        GameInput::StayFollow => (
            ctx.pet_staying,
            ctx.controlling && !ctx.dead && ctx.has_stay_follow_target,
        ),
        GameInput::ToggleChat => (ctx.chat_visible, true),
        GameInput::ToggleWield => (ctx.wielding, ready),
        GameInput::Block => (ctx.blocking, still && ctx.wielding),
        GameInput::Glide => (ctx.gliding, ready && glider && !ctx.trading),
        GameInput::ToggleLantern => (
            ctx.lantern_on,
            ready && lantern && (ctx.is_dark || ctx.lantern_on),
        ),
        GameInput::Sneak => (ctx.sneaking, still && !ctx.trading),
        GameInput::Sit => (ctx.sitting, still),
        GameInput::Crawl => (ctx.crawling, still),
        GameInput::Dance => (ctx.dancing, still),
        GameInput::Greet => (false, still),
        GameInput::ZoomIn | GameInput::ZoomOut => (false, ready && !ctx.zoom_locked),
        GameInput::ZoomLock => (ctx.zoom_locked, ready),
        _ => (false, false),
    }
}

/// Diameters, as fractions of the screen height, at 1.0 size scale.
pub const D_STICK: f32 = 0.28;
const STICK_KNOB_D: f32 = 0.11;
const D_ATTACK: f32 = 0.19;
const D_SMALL: f32 = 0.13;
const D_GRID: f32 = 0.118;
const D_SLOT: f32 = 0.088;
const D_MENU: f32 = 0.09;

/// Rows, as fractions of the screen height measured from the top.
const ROW_MENU: f32 = 0.095;
const ROW_LOW: f32 = 0.80;
/// Fixed sheathe/draw slot near the attack button.
const ROW_WIELD: f32 = 0.83;
/// Bottom thumb band for the 1-5 hotbar shortcut row.
const ROW_HOTBAR: f32 = 0.865;

/// Right-hand lanes, ordered from right edge inwards (screen-height units):
/// combat edge -> inner combat -> anchored context tier -> More / page
/// controls. The expanded grid sits immediately to the left of the More lane.
const LANE_EDGE: f32 = 0.13;
const LANE_INNER: f32 = 0.29;
const LANE_CONTEXT: f32 = 0.46;
const LANE_MORE: f32 = 0.62;
const LANE_WIELD: f32 = 0.345;

const MENU_LANES: [f32; 3] = [0.18, 0.32, 0.46];

/// Idle movement stick position and size. While touched, the base follows the
/// finger's landing point and the knob tracks the finger offset.
const STICK_X: f32 = 0.15;
const STICK_Y: f32 = 0.73;
/// Maximum knob centre travel from the stick origin, in screen-height units.
const STICK_TRAVEL: f32 = 0.105;
/// Stick deadzone as a fraction of maximum travel.
const STICK_DEADZONE: f32 = 0.12;
/// Outer-ring sprint: fraction of maximum stick travel needed to start the
/// sprint hold timer, hold duration in seconds, and lower hysteresis fraction
/// below which sprint releases.
const SPRINT_ENTER_FRAC: f32 = 0.85;
const SPRINT_EXIT_FRAC: f32 = 0.72;
const SPRINT_HOLD_SECS: f32 = 0.25;
/// Analog movement axis change threshold to avoid flooding events on jitter.
const STICK_AXIS_EPSILON: f32 = 0.004;
/// Left virtual-stick activation region (when the stick is not already owned).
const MOVE_ZONE_MAX_X: f32 = 0.42;
const MOVE_ZONE_MIN_Y: f32 = 0.30;

/// Paged context grid parameters, in screen-height units.
const GRID_GAP: f32 = 0.026;
const PANEL_MARGIN: f32 = 0.02;
const PANEL_TOP: f32 = 0.32;
#[cfg(test)]
const PANEL_BOTTOM_LIMIT: f32 = 0.92;
const HIT_FORGIVENESS: f32 = 1.04;
/// Minimum visual clearance between separate buttons, in screen-height units.
const BUTTON_GAP: f32 = 0.015;

/// Supported touch size scale bounds (also enforced on settings).
pub const SIZE_SCALE_MIN: f32 = 0.85;
pub const SIZE_SCALE_MAX: f32 = 1.15;

/// Number of anchored context slots offered while More is closed.
const TIER_SLOTS: usize = 4;
const TIER_ROWS: [f32; TIER_SLOTS] = [0.65, 0.48, 0.31, 0.14];
// Fixed action-to-slot binding for the visible context column. Slots are never
// compacted: when an action's context is inactive its slot simply stays empty,
// so drawing a weapon or appearing next to an interactable never shifts the
// other context buttons.
const ANCHOR_TIER_INPUTS: [GameInput; TIER_SLOTS] = [
    GameInput::ToggleLantern,
    GameInput::Block,
    GameInput::Glide,
    GameInput::Sneak,
];

const DEATH_SLOTS: usize = 1;
const ROW_RESPAWN: f32 = 0.56;
const X_RESPAWN: f32 = 0.5;
/// Maximum expanded-grid page size (3x3); page cell widget ids use this stride.
const PAGE_SLOTS: usize = 9;

#[derive(Clone, Copy)]
enum Label {
    Key(&'static str),
    Symbol(&'static str),
    Toggle {
        closed: &'static str,
        open: &'static str,
    },
    Wield,
}

#[derive(Clone, Copy)]
enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy)]
struct Fixed {
    action: Kind,
    label: Label,
    side: Side,
    lane: f32,
    row: f32,
    diameter: f32,
}

const FIXED: [Fixed; 15] = [
    Fixed {
        action: Kind::Input(GameInput::Inventory),
        label: Label::Key("hud-touch-inventory"),
        side: Side::Left,
        lane: MENU_LANES[0],
        row: ROW_MENU,
        diameter: D_MENU,
    },
    Fixed {
        action: Kind::Input(GameInput::Diary),
        label: Label::Key("hud-touch-diary"),
        side: Side::Left,
        lane: MENU_LANES[1],
        row: ROW_MENU,
        diameter: D_MENU,
    },
    Fixed {
        action: Kind::Input(GameInput::Escape),
        label: Label::Key("hud-touch-menu"),
        side: Side::Left,
        lane: MENU_LANES[2],
        row: ROW_MENU,
        diameter: D_MENU,
    },
    // Hotbar 1-5 positions come from hotbar_slot_centers() per aspect/scale.
    Fixed {
        action: Kind::Input(GameInput::Slot1),
        label: Label::Symbol("1"),
        side: Side::Left,
        lane: 0.0,
        row: ROW_HOTBAR,
        diameter: D_SLOT,
    },
    Fixed {
        action: Kind::Input(GameInput::Slot2),
        label: Label::Symbol("2"),
        side: Side::Left,
        lane: 0.0,
        row: ROW_HOTBAR,
        diameter: D_SLOT,
    },
    Fixed {
        action: Kind::Input(GameInput::Slot3),
        label: Label::Symbol("3"),
        side: Side::Left,
        lane: 0.0,
        row: ROW_HOTBAR,
        diameter: D_SLOT,
    },
    Fixed {
        action: Kind::Input(GameInput::Slot4),
        label: Label::Symbol("4"),
        side: Side::Left,
        lane: 0.0,
        row: ROW_HOTBAR,
        diameter: D_SLOT,
    },
    Fixed {
        action: Kind::Input(GameInput::Slot5),
        label: Label::Symbol("5"),
        side: Side::Left,
        lane: 0.0,
        row: ROW_HOTBAR,
        diameter: D_SLOT,
    },
    // More sits immediately left of the context column it expands, right next
    // to the right thumb and the expanded grid.
    Fixed {
        action: Kind::More,
        label: Label::Toggle {
            closed: "hud-touch-more",
            open: "hud-touch-less",
        },
        side: Side::Right,
        lane: LANE_MORE,
        row: ROW_LOW,
        diameter: D_MENU,
    },
    Fixed {
        action: Kind::Input(GameInput::Interact),
        label: Label::Key("hud-touch-interact"),
        side: Side::Right,
        lane: LANE_EDGE,
        row: 0.36,
        diameter: D_SMALL,
    },
    Fixed {
        action: Kind::Input(GameInput::Jump),
        label: Label::Key("hud-touch-jump"),
        side: Side::Right,
        lane: LANE_EDGE - 0.005,
        row: 0.57,
        diameter: D_SMALL,
    },
    Fixed {
        action: Kind::Input(GameInput::Secondary),
        label: Label::Key("hud-touch-alt"),
        side: Side::Right,
        lane: LANE_INNER - 0.005,
        row: 0.45,
        diameter: D_SMALL,
    },
    Fixed {
        action: Kind::Input(GameInput::Roll),
        label: Label::Key("hud-touch-roll"),
        side: Side::Right,
        lane: LANE_INNER,
        row: 0.67,
        diameter: D_SMALL,
    },
    Fixed {
        action: Kind::Input(GameInput::Primary),
        label: Label::Key("hud-touch-attack"),
        side: Side::Right,
        lane: LANE_EDGE,
        row: ROW_LOW,
        diameter: D_ATTACK,
    },
    // Sheathe/draw has a dedicated slot next to Attack: weapon state changes
    // its label/highlight only, never its position or any other fixed button.
    Fixed {
        action: Kind::Input(GameInput::ToggleWield),
        label: Label::Wield,
        side: Side::Right,
        lane: LANE_WIELD,
        row: ROW_WIELD,
        diameter: D_SMALL,
    },
];

const FIRST_GRID_INDEX: usize = 1 + FIXED.len() + CONTEXT_SLOTS;
const NEXT_PAGE_INDEX: usize = FIRST_GRID_INDEX + PAGE_SLOTS;
const RESPAWN_INDEX: usize = NEXT_PAGE_INDEX + 1;
const CHAT_SEND_INDEX: usize = RESPAWN_INDEX + DEATH_SLOTS;
const CHAT_HIDE_INDEX: usize = CHAT_SEND_INDEX + 1;
pub const COUNT: usize = CHAT_HIDE_INDEX + 1;

/// Inputs that control how the overlay is laid out for a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewConfig {
    pub expanded: bool,
    pub page: usize,
    pub size_scale: f32,
}

impl Default for ViewConfig {
    fn default() -> Self {
        Self {
            expanded: false,
            page: 0,
            size_scale: 1.0,
        }
    }
}

/// A button to draw this frame, with its label already localised.
pub struct Shown {
    /// Stable widget slot index.
    pub index: usize,
    /// `None` for the visual movement stick ring (the touch itself drives
    /// Move).
    pub action: Option<Kind>,
    /// Centre as fractions of screen width/height.
    pub center: Vec2<f32>,
    /// Diameter as a fraction of screen height.
    pub diameter: f32,
    pub label: String,
    /// Toggle state highlight (e.g. lantern on, wielded, More expanded).
    pub active: bool,
}

/// Visual geometry for the movement stick ring and its thumb knob.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickVisual {
    pub center: Vec2<f32>,
    pub knob: Vec2<f32>,
    pub diameter: f32,
    pub knob_diameter: f32,
    pub active: bool,
    pub sprint: bool,
    pub visible: bool,
}

/// A complete overlay frame: buttons and movement stick visuals.
pub struct Overlay {
    pub buttons: Vec<Shown>,
    pub stick: StickVisual,
    /// Clamped zero-based current page.
    pub page: usize,
    /// Number of expanded pages (always at least 1).
    pub page_count: usize,
}

/// A circular hit region matching a drawn button with slight finger
/// forgiveness.
#[derive(Clone, Copy, Debug)]
pub struct Region {
    pub action: Kind,
    /// Fractions of screen width/height.
    pub center: Vec2<f32>,
    /// Radius as a fraction of screen height.
    pub radius: f32,
}

impl Region {
    pub fn contains(&self, position: Vec2<f32>, width: f32, height: f32) -> bool {
        let center = Vec2::new(self.center.x * width, self.center.y * height);
        let delta = position - center;
        let r = self.radius * height;
        delta.magnitude_squared() <= r * r
    }
}

/// Converts a lane and a row into fractions of the screen.
fn center_of(side: Side, lane: f32, row: f32, aspect: f32) -> Vec2<f32> {
    let aspect = aspect.max(0.1);
    let x = match side {
        Side::Left => lane / aspect,
        Side::Right => 1.0 - lane / aspect,
    };
    Vec2::new(x, row)
}

#[derive(Clone, Copy, Debug)]
struct Grid {
    start_x: f32,
    columns: usize,
    pitch_x: f32,
    pitch_y: f32,
    diameter: f32,
    top_y: f32,
    capacity: usize,
}

/// Computes a large-button paged grid placed in the safe band between the
/// movement stick ring and the More lane, never touching either (and therefore
/// also clear of the context tier, which sits to the right of More).
fn grid(aspect: f32, size_scale: f32) -> Grid {
    let aspect = aspect.max(0.1);
    let scale = size_scale.clamp(SIZE_SCALE_MIN, SIZE_SCALE_MAX);
    let left_limit = STICK_X * aspect + (D_STICK * scale) / 2.0 + PANEL_MARGIN;
    let right_limit = aspect - LANE_MORE - (D_MENU * scale) / 2.0 - PANEL_MARGIN;
    let free = (right_limit - left_limit).max(0.0);
    let target_d = D_GRID * scale;
    let width_for =
        |cols: usize, d: f32| cols as f32 * d + (cols.saturating_sub(1)) as f32 * GRID_GAP;

    const MIN_FALLBACK_D: f32 = 0.085;
    let (columns, rows, diameter) = if free + 1e-5 >= width_for(3, target_d) {
        (3, 3, target_d)
    } else if free + 1e-5 >= width_for(2, target_d) {
        (2, 4, target_d)
    } else if free + 1e-5 >= width_for(2, MIN_FALLBACK_D) {
        let d = ((free - GRID_GAP) / 2.0).min(target_d).max(MIN_FALLBACK_D);
        (2, 3, d)
    } else {
        let d = target_d.min(free.max(0.05));
        (1, 3, d)
    };

    let block_w = width_for(columns, diameter);
    // Right-align the grid block against the left edge of the More lane so the
    // expanded buttons hug the right thumb instead of floating near centre.
    let start_x = (right_limit - block_w).max(left_limit) + diameter / 2.0;
    Grid {
        start_x,
        columns,
        pitch_x: diameter + GRID_GAP,
        pitch_y: diameter + GRID_GAP,
        diameter,
        top_y: PANEL_TOP,
        capacity: columns * rows,
    }
}

impl Grid {
    fn cell_center(&self, cell: usize, aspect: f32) -> Vec2<f32> {
        let column = cell % self.columns;
        let row = cell / self.columns;
        Vec2::new(
            (self.start_x + column as f32 * self.pitch_x) / aspect.max(0.1),
            self.top_y + row as f32 * self.pitch_y,
        )
    }
}

/// Positions for the five `1`-`5` hotbar shortcuts: a bottom row in the thumb
/// band between the stick and More on normal phone aspects, or a compact
/// two-row fallback in the clear left area on very narrow aspects.
fn hotbar_slot_centers(aspect: f32, size_scale: f32) -> [Vec2<f32>; 5] {
    let aspect = aspect.max(0.1);
    let scale = size_scale.clamp(SIZE_SCALE_MIN, SIZE_SCALE_MAX);
    let d = D_SLOT * scale;
    let r = d * 0.5;
    let need_dist = |other_r: f32| {
        let sum = r + other_r;
        (sum + BUTTON_GAP).max(sum * HIT_FORGIVENESS) + 0.0015
    };
    let clear_dx = |obstacle_y: f32, other_r: f32| {
        let need = need_dist(other_r);
        let dy = (ROW_HOTBAR - obstacle_y).abs();
        if dy >= need {
            0.0
        } else {
            (need * need - dy * dy).sqrt()
        }
    };

    let stick_dx = clear_dx(STICK_Y, (D_STICK * scale) / 2.0);
    let left_limit = STICK_X * aspect + stick_dx;

    let mut right_limit = f32::INFINITY;
    for (lane, row, d_ref) in [
        (LANE_MORE, ROW_LOW, D_MENU),
        (LANE_WIELD, ROW_WIELD, D_SMALL),
        (LANE_EDGE, ROW_LOW, D_ATTACK),
    ] {
        let ox = aspect - lane;
        let need = need_dist((d_ref * scale) / 2.0);
        let dy = (ROW_HOTBAR - row).abs();
        if dy < need {
            let dx = (need * need - dy * dy).sqrt();
            right_limit = right_limit.min(ox - dx);
        }
    }

    let min_pitch = (d + BUTTON_GAP).max(d * HIT_FORGIVENESS + 0.002) + 0.003;
    let span = right_limit - left_limit;
    if right_limit.is_finite() && span >= 4.0 * min_pitch - 1e-4 {
        let pitch = (span / 4.0).min(d + 0.045).max(min_pitch);
        let mid = (left_limit + right_limit) * 0.5;
        std::array::from_fn(|i| Vec2::new((mid + (i as f32 - 2.0) * pitch) / aspect, ROW_HOTBAR))
    } else {
        std::array::from_fn(|i| {
            let col = i % 3;
            let row = if i < 3 { 0.24 } else { 0.37 };
            let x_h = 0.075 + col as f32 * (d + 0.025);
            Vec2::new(x_h / aspect, row)
        })
    }
}

fn idle_stick(size_scale: f32) -> StickVisual {
    let center = Vec2::new(STICK_X, STICK_Y);
    StickVisual {
        center,
        knob: center,
        diameter: D_STICK * size_scale,
        knob_diameter: STICK_KNOB_D * size_scale,
        active: false,
        sprint: false,
        visible: true,
    }
}

/// Computes the complete button and stick layout for one frame.
pub fn overlay(
    ctx: &Context,
    view: ViewConfig,
    aspect: f32,
    localize: impl Fn(&str) -> String,
) -> Overlay {
    let scale = view.size_scale.clamp(SIZE_SCALE_MIN, SIZE_SCALE_MAX);
    if ctx.chat_input {
        return Overlay {
            buttons: vec![
                Shown {
                    index: CHAT_SEND_INDEX,
                    action: Some(Kind::ChatSend),
                    center: Vec2::new(0.355, 0.84),
                    diameter: D_MENU * scale,
                    label: localize("hud-chat-send"),
                    active: false,
                },
                Shown {
                    index: CHAT_HIDE_INDEX,
                    action: Some(Kind::Input(GameInput::Chat)),
                    center: Vec2::new(0.425, 0.84),
                    diameter: D_MENU * scale,
                    label: localize("hud-touch-chat-hide"),
                    active: false,
                },
            ],
            stick: StickVisual {
                visible: false,
                ..idle_stick(scale)
            },
            page: 0,
            page_count: 1,
        };
    }
    let grid = grid(aspect, scale);
    let specs = layout(ctx);
    let enabled_specs: Vec<Spec> = specs.into_iter().filter(|spec| spec.enabled).collect();

    // Every visible context action lives at its own fixed tier slot in
    // ANCHOR_TIER_INPUTS, both closed and expanded, on every page and across
    // wield/interact/riding state changes. Non-anchored context actions (chat,
    // emotes, mount, trade, zoom...) live in the More grid, sorted by spec.slot.
    let mut grid_specs: Vec<Spec> = enabled_specs
        .iter()
        .copied()
        .filter(|spec| match spec.kind {
            Kind::Input(input) => !ANCHOR_TIER_INPUTS.contains(&input),
            _ => false,
        })
        .collect();
    grid_specs.sort_by_key(|spec| spec.slot);

    let page_count = grid_specs.len().div_ceil(grid.capacity).max(1);
    let page = view.page.min(page_count - 1);

    let hotbar_centers = hotbar_slot_centers(aspect, scale);
    // Keep the left menu group's circle edges >= 6% screen width from the left
    // edge even on ultrawide aspect ratios (lanes are height-unit based).
    let menu_group_shift = ((0.062 * aspect + (D_MENU * scale) * 0.5) - MENU_LANES[0]).max(0.0);
    let mut buttons = Vec::with_capacity(32);

    if !ctx.dead {
        buttons.push(Shown {
            index: 0,
            action: None,
            center: Vec2::new(STICK_X, STICK_Y),
            diameter: D_STICK * scale,
            label: localize("hud-touch-move"),
            active: false,
        });
    }

    for (offset, button) in FIXED.iter().enumerate() {
        if ctx.dead
            && !matches!(
                button.action,
                Kind::Input(GameInput::Inventory | GameInput::Diary | GameInput::Escape)
                    | Kind::More
            )
        {
            continue;
        }
        if button.action == Kind::Input(GameInput::Interact)
            && (!ctx.controlling || ctx.dead || !ctx.has_interactable)
        {
            continue;
        }
        let center = match button.action {
            Kind::Input(GameInput::Slot1) => hotbar_centers[0],
            Kind::Input(GameInput::Slot2) => hotbar_centers[1],
            Kind::Input(GameInput::Slot3) => hotbar_centers[2],
            Kind::Input(GameInput::Slot4) => hotbar_centers[3],
            Kind::Input(GameInput::Slot5) => hotbar_centers[4],
            _ if matches!(button.side, Side::Left) => center_of(
                Side::Left,
                button.lane + menu_group_shift,
                button.row,
                aspect,
            ),
            _ => center_of(button.side, button.lane, button.row, aspect),
        };
        let active = match button.action {
            Kind::More => view.expanded,
            Kind::Input(GameInput::ToggleWield) => ctx.wielding,
            _ => false,
        };
        buttons.push(Shown {
            index: offset + 1,
            action: Some(button.action),
            center,
            diameter: button.diameter * scale,
            label: match button.label {
                Label::Key(key) => localize(key),
                Label::Symbol(symbol) => symbol.to_owned(),
                Label::Toggle { closed, open } => {
                    localize(if view.expanded { open } else { closed })
                },
                Label::Wield => localize(if ctx.wielding {
                    "hud-touch-sheathe"
                } else {
                    "hud-touch-draw"
                }),
            },
            active,
        });
    }

    // Anchored context column (each action at its own fixed slot, never compacted).
    for (tier_slot, input) in ANCHOR_TIER_INPUTS.iter().enumerate() {
        if let Some(spec) = enabled_specs
            .iter()
            .find(|spec| spec.kind == Kind::Input(*input))
        {
            buttons.push(Shown {
                index: 1 + FIXED.len() + spec.slot,
                action: Some(spec.kind),
                center: center_of(Side::Right, LANE_CONTEXT, TIER_ROWS[tier_slot], aspect),
                diameter: D_SMALL * scale,
                label: localize(spec.label_key),
                active: spec.active,
            });
        }
    }

    if view.expanded {
        let start = page * grid.capacity;
        let end = (start + grid.capacity).min(grid_specs.len());
        for (cell, spec) in grid_specs[start..end].iter().enumerate() {
            buttons.push(Shown {
                // Dedicated page-cell indices avoid colliding with stable
                // context spec slots even when items move across pages.
                index: FIRST_GRID_INDEX + cell,
                action: Some(spec.kind),
                center: grid.cell_center(cell, aspect),
                diameter: grid.diameter,
                label: localize(spec.label_key),
                active: spec.active,
            });
        }

        if page_count > 1 {
            buttons.push(Shown {
                index: NEXT_PAGE_INDEX,
                action: Some(Kind::NextPage),
                center: center_of(Side::Right, LANE_MORE, 0.61, aspect),
                diameter: D_MENU * scale,
                label: format!("{}/{}", page + 1, page_count),
                active: false,
            });
        }
    }

    if ctx.dead {
        buttons.push(Shown {
            index: RESPAWN_INDEX,
            action: Some(Kind::Input(GameInput::Respawn)),
            center: Vec2::new(X_RESPAWN, ROW_RESPAWN),
            diameter: D_ATTACK * scale,
            label: localize("hud-touch-respawn"),
            active: true,
        });
    }

    Overlay {
        buttons,
        stick: StickVisual {
            visible: !ctx.dead,
            ..idle_stick(scale)
        },
        page,
        page_count,
    }
}

/// Returns circular hit regions matching the shown buttons.
pub fn regions(shown: &[Shown]) -> Vec<Region> {
    shown
        .iter()
        .filter_map(|button| {
            button.action.map(|action| Region {
                action,
                center: button.center,
                radius: (button.diameter * 0.5) * HIT_FORGIVENESS,
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Pure touch input state machine
// ---------------------------------------------------------------------------

/// Output actions emitted by [`TouchController`] for the session to apply to
/// window/UI state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TouchEvent {
    Move { x: f32, y: f32 },
    Button(GameInput, bool),
    ToggleMore,
    NextPage,
    ChatSend,
    Look { dx: f32, dy: f32 },
}

#[derive(Clone, Copy, Debug)]
enum TouchBinding {
    Move {
        origin: Vec2<f32>,
        knob_px: Vec2<f32>,
        /// Unboosted analog axis (magnitude <= 1); sprint boosts on emit.
        axis: Vec2<f32>,
        /// Finger push length as a fraction of maximum stick travel (0..1).
        norm: f32,
    },
    Look {
        last: Vec2<f32>,
    },
    Button(Kind),
}

/// Snapshot consumed by HUD rendering so visuals always reflect live touches.
#[derive(Clone, Debug, PartialEq)]
pub struct TouchVisualState {
    pub pressed: Vec<Kind>,
    pub stick: StickVisual,
}

impl Default for TouchVisualState {
    fn default() -> Self {
        Self {
            pressed: Vec::new(),
            stick: idle_stick(1.0),
        }
    }
}

/// Multi-touch controller with finger-locked bindings and input ref-counting.
pub struct TouchController {
    touches: HashMap<u64, TouchBinding>,
    size_scale: f32,
    look_sensitivity_factor: f32,
    look_invert_y: bool,
    sprinting: bool,
    sprint_hold: f32,
}

/// Single-event look jump cap as a fraction of window height (prevents camera
/// flings on spurious coordinate jumps).
const MAX_LOOK_STEP_FRAC: f32 = 0.12;
/// Reference screen height where a 1.0 sensitivity factor equals legacy pixel
/// `pan_sensitivity` behaviour.
const LOOK_REF_HEIGHT: f32 = 1080.0;

impl Default for TouchController {
    fn default() -> Self { Self::new() }
}

impl TouchController {
    pub fn new() -> Self {
        Self {
            touches: HashMap::new(),
            size_scale: 1.0,
            look_sensitivity_factor: 1.0,
            look_invert_y: false,
            sprinting: false,
            sprint_hold: 0.0,
        }
    }

    pub fn set_params(&mut self, size_scale: f32, look_sensitivity_factor: f32, invert_y: bool) {
        self.size_scale = size_scale.clamp(SIZE_SCALE_MIN, SIZE_SCALE_MAX);
        self.look_sensitivity_factor = look_sensitivity_factor.max(0.0);
        self.look_invert_y = invert_y;
    }

    fn count_input(&self, input: GameInput) -> usize {
        self.touches
            .values()
            .filter(
                |binding| matches!(binding, TouchBinding::Button(Kind::Input(g)) if *g == input),
            )
            .count()
    }

    fn has_move(&self) -> bool {
        self.touches
            .values()
            .any(|binding| matches!(binding, TouchBinding::Move { .. }))
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool { self.touches.is_empty() }

    /// Handles finger down at physical window position `position`.
    pub fn press(
        &mut self,
        regions: &[Region],
        id: u64,
        position: Vec2<f32>,
        width: f32,
        height: f32,
    ) -> Vec<TouchEvent> {
        if width <= 0.0 || height <= 0.0 {
            return Vec::new();
        }
        let mut events = self.release(id);

        if let Some(region) = regions.iter().find(|r| r.contains(position, width, height)) {
            match region.action {
                Kind::Input(input) => {
                    // The More grid chat entry should open and focus the chat
                    // text box, not merely toggle chat history visibility.
                    let effective = if input == GameInput::ToggleChat {
                        GameInput::Chat
                    } else {
                        input
                    };
                    let was_down = self.count_input(effective) > 0;
                    self.touches
                        .insert(id, TouchBinding::Button(Kind::Input(effective)));
                    if !was_down {
                        events.push(TouchEvent::Button(effective, true));
                    }
                },
                Kind::ChatSend => {
                    let was_held = self
                        .touches
                        .values()
                        .any(|b| matches!(b, TouchBinding::Button(Kind::ChatSend)));
                    self.touches
                        .insert(id, TouchBinding::Button(Kind::ChatSend));
                    if !was_held {
                        events.push(TouchEvent::ChatSend);
                    }
                },
                Kind::More => {
                    let was_held = self
                        .touches
                        .values()
                        .any(|b| matches!(b, TouchBinding::Button(Kind::More)));
                    self.touches.insert(id, TouchBinding::Button(Kind::More));
                    if !was_held {
                        events.push(TouchEvent::ToggleMore);
                    }
                },
                Kind::NextPage => {
                    let was_held = self
                        .touches
                        .values()
                        .any(|b| matches!(b, TouchBinding::Button(Kind::NextPage)));
                    self.touches
                        .insert(id, TouchBinding::Button(Kind::NextPage));
                    if !was_held {
                        events.push(TouchEvent::NextPage);
                    }
                },
            }
        } else if position.x < width * MOVE_ZONE_MAX_X
            && position.y > height * MOVE_ZONE_MIN_Y
            && !self.has_move()
        {
            self.sprinting = false;
            self.sprint_hold = 0.0;
            self.touches.insert(id, TouchBinding::Move {
                origin: position,
                knob_px: Vec2::zero(),
                axis: Vec2::zero(),
                norm: 0.0,
            });
            events.push(TouchEvent::Move { x: 0.0, y: 0.0 });
        } else {
            self.touches
                .insert(id, TouchBinding::Look { last: position });
        }
        events
    }

    /// Handles finger movement.
    pub fn move_to(&mut self, id: u64, position: Vec2<f32>, height: f32) -> Vec<TouchEvent> {
        let Some(binding) = self.touches.get(&id).copied() else {
            return Vec::new();
        };
        match binding {
            TouchBinding::Move {
                origin,
                axis: prev_axis,
                ..
            } => {
                let travel_px = (STICK_TRAVEL * height * self.size_scale).max(1.0);
                let (knob_px, axis) = stick_axis(origin, position, height, self.size_scale);
                let norm = (knob_px.magnitude() / travel_px).min(1.0);
                let prev_out = sprint_axis(prev_axis, self.sprinting);
                if self.sprinting && norm < SPRINT_EXIT_FRAC {
                    self.sprinting = false;
                    self.sprint_hold = 0.0;
                }
                let out = sprint_axis(axis, self.sprinting);
                self.touches.insert(id, TouchBinding::Move {
                    origin,
                    knob_px,
                    axis,
                    norm,
                });
                if (out - prev_out).magnitude() > STICK_AXIS_EPSILON
                    || (out.magnitude_squared() == 0.0 && prev_out.magnitude_squared() > 0.0)
                {
                    vec![TouchEvent::Move { x: out.x, y: out.y }]
                } else {
                    Vec::new()
                }
            },
            TouchBinding::Look { last } => {
                self.touches
                    .insert(id, TouchBinding::Look { last: position });
                let max_step = (height * MAX_LOOK_STEP_FRAC).max(1.0);
                let raw_delta = position - last;
                let delta = clamp_length(raw_delta, max_step);
                let gain = self.look_sensitivity_factor * (LOOK_REF_HEIGHT / height.max(1.0));
                let invert_y = if self.look_invert_y { -1.0 } else { 1.0 };
                let dx = delta.x * gain;
                let dy = delta.y * gain * invert_y;
                if dx != 0.0 || dy != 0.0 {
                    vec![TouchEvent::Look { dx, dy }]
                } else {
                    Vec::new()
                }
            },
            TouchBinding::Button(_) => Vec::new(),
        }
    }

    /// Advances outer-ring sprint by `dt` seconds. Holding the stick past
    /// [`SPRINT_ENTER_FRAC`] for [`SPRINT_HOLD_SECS`] engages sprint
    /// (full-speed 1.0 run axis, matching Veloren's analog full-run
    /// magnitude); pulling inside [`SPRINT_EXIT_FRAC`] or releasing exits
    /// it.
    pub fn tick_sprint(&mut self, dt: f32) -> Vec<TouchEvent> {
        let mut current = None;
        for binding in self.touches.values() {
            if let TouchBinding::Move { axis, norm, .. } = binding {
                current = Some((*axis, *norm));
                break;
            }
        }
        let Some((axis, norm)) = current else {
            self.sprinting = false;
            self.sprint_hold = 0.0;
            return Vec::new();
        };
        if self.sprinting {
            if norm < SPRINT_EXIT_FRAC {
                self.sprinting = false;
                self.sprint_hold = 0.0;
                let out = sprint_axis(axis, false);
                return vec![TouchEvent::Move { x: out.x, y: out.y }];
            }
            Vec::new()
        } else if norm >= SPRINT_ENTER_FRAC {
            self.sprint_hold += dt.max(0.0);
            if self.sprint_hold >= SPRINT_HOLD_SECS {
                self.sprinting = true;
                let out = sprint_axis(axis, true);
                vec![TouchEvent::Move { x: out.x, y: out.y }]
            } else {
                Vec::new()
            }
        } else {
            self.sprint_hold = 0.0;
            Vec::new()
        }
    }

    /// Handles finger up or cancellation.
    pub fn release(&mut self, id: u64) -> Vec<TouchEvent> {
        let Some(binding) = self.touches.remove(&id) else {
            return Vec::new();
        };
        match binding {
            TouchBinding::Move { .. } => {
                self.sprinting = false;
                self.sprint_hold = 0.0;
                vec![TouchEvent::Move { x: 0.0, y: 0.0 }]
            },
            TouchBinding::Button(Kind::Input(input)) if self.count_input(input) == 0 => {
                vec![TouchEvent::Button(input, false)]
            },
            TouchBinding::Button(_) | TouchBinding::Look { .. } => Vec::new(),
        }
    }

    /// Releases every active binding and game input (menu open, suspend, exit).
    pub fn release_all(&mut self) -> Vec<TouchEvent> {
        if self.touches.is_empty() {
            return Vec::new();
        }
        let mut inputs: Vec<GameInput> = Vec::new();
        for binding in self.touches.values() {
            if let TouchBinding::Button(Kind::Input(input)) = binding
                && !inputs.contains(input)
            {
                inputs.push(*input);
            }
        }
        let had_move = self.has_move();
        self.touches.clear();
        self.sprinting = false;
        self.sprint_hold = 0.0;

        let mut events: Vec<TouchEvent> = inputs
            .into_iter()
            .map(|input| TouchEvent::Button(input, false))
            .collect();
        if had_move {
            events.push(TouchEvent::Move { x: 0.0, y: 0.0 });
        }
        events
    }

    /// Releases held buttons whose touch region is no longer offered this frame
    /// (for example an Interact prompt disappearing while held).
    pub fn retain_available(&mut self, regions: &[Region]) -> Vec<TouchEvent> {
        let stale_ids: Vec<u64> = self
            .touches
            .iter()
            .filter_map(|(&id, binding)| match binding {
                TouchBinding::Button(kind)
                    if !regions.iter().any(|region| region.action == *kind) =>
                {
                    Some(id)
                },
                _ => None,
            })
            .collect();
        let mut events = Vec::new();
        for id in stale_ids {
            events.extend(self.release(id));
        }
        events
    }

    /// Visual snapshot for HUD rendering and pressed highlighting.
    pub fn visual_state(&self, width: f32, height: f32) -> TouchVisualState {
        let scale = self.size_scale;
        let mut pressed = Vec::new();
        let mut stick = StickVisual {
            visible: true,
            ..idle_stick(scale)
        };

        if width > 0.0 && height > 0.0 {
            for binding in self.touches.values() {
                match binding {
                    TouchBinding::Button(kind) => pressed.push(*kind),
                    TouchBinding::Move {
                        origin, knob_px, ..
                    } => {
                        stick.center = Vec2::new(origin.x / width, origin.y / height);
                        stick.knob = Vec2::new(
                            (origin.x + knob_px.x) / width,
                            (origin.y + knob_px.y) / height,
                        );
                        stick.active = true;
                    },
                    TouchBinding::Look { .. } => {},
                }
            }
        }

        stick.sprint = self.sprinting;
        TouchVisualState { pressed, stick }
    }
}

fn clamp_length(v: Vec2<f32>, max_len: f32) -> Vec2<f32> {
    let len = v.magnitude();
    if len > max_len && len > 1e-6 {
        v * (max_len / len)
    } else {
        v
    }
}

fn sprint_axis(base: Vec2<f32>, sprinting: bool) -> Vec2<f32> {
    if sprinting && base.magnitude_squared() > 1e-6 {
        base.normalized()
    } else {
        base
    }
}

/// Computes knob pixel offset and analog movement axis from finger position.
fn stick_axis(
    origin: Vec2<f32>,
    position: Vec2<f32>,
    height: f32,
    size_scale: f32,
) -> (Vec2<f32>, Vec2<f32>) {
    let travel = (STICK_TRAVEL * height * size_scale).max(1.0);
    let raw = position - origin;
    let len = raw.magnitude();
    let knob = clamp_length(raw, travel);
    let norm = len / travel;
    if norm <= STICK_DEADZONE || len <= 1e-6 {
        (knob, Vec2::zero())
    } else {
        let magnitude = ((norm - STICK_DEADZONE) / (1.0 - STICK_DEADZONE)).min(1.0);
        let dir = raw / len;
        // Screen y points down; pushing up (negative dir.y) walks forward (+y).
        (knob, Vec2::new(dir.x * magnitude, -dir.y * magnitude))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Landscape-locked aspect ratios (down to 6:5 split-screen tablets).
    const ASPECTS: [f32; 8] = [
        1.2,
        4.0 / 3.0,
        3.0 / 2.0,
        16.0 / 9.0,
        2.0,
        19.5 / 9.0,
        21.0 / 9.0,
        3.0,
    ];
    const MIN_PHONE_ASPECT: f32 = 4.0 / 3.0;
    const SCALES: [f32; 3] = [SIZE_SCALE_MIN, 1.0, SIZE_SCALE_MAX];
    const MIN_GAP: f32 = 0.015;

    fn full_context() -> Context {
        Context {
            controlling: true,
            chat_visible: false,
            riding: false,
            has_mount_target: true,
            has_trade_target: true,
            has_stay_follow_target: true,
            pet_staying: false,
            trading: false,
            wielding: true,
            blocking: false,
            gliding: false,
            has_glider: true,
            has_lantern: true,
            lantern_on: true,
            is_dark: true,
            has_interactable: true,
            sneaking: true,
            sitting: true,
            crawling: true,
            dancing: true,
            zoom_locked: false,
            dead: false,
            chat_input: false,
        }
    }

    fn dead_context() -> Context {
        Context {
            dead: true,
            ..full_context()
        }
    }

    fn contexts() -> [(&'static str, Context); 3] {
        let mut no_nearby_targets = full_context();
        no_nearby_targets.has_mount_target = false;
        no_nearby_targets.has_trade_target = false;
        no_nearby_targets.has_stay_follow_target = false;
        no_nearby_targets.wielding = false;
        no_nearby_targets.has_lantern = false;
        no_nearby_targets.lantern_on = false;
        no_nearby_targets.is_dark = false;
        [
            ("alive", full_context()),
            ("no nearby targets", no_nearby_targets),
            ("dead", dead_context()),
        ]
    }

    fn shown_for(ctx: &Context, expanded: bool, aspect: f32) -> Vec<Shown> {
        overlay(
            ctx,
            ViewConfig {
                expanded,
                ..ViewConfig::default()
            },
            aspect,
            str::to_owned,
        )
        .buttons
    }

    fn placed(buttons: &[Shown], aspect: f32) -> Vec<(usize, f32, f32, f32)> {
        buttons
            .iter()
            .map(|b| (b.index, b.center.x * aspect, b.center.y, b.diameter / 2.0))
            .collect()
    }

    fn assert_apart_and_hit_separated(
        buttons: &[Shown],
        regions: &[Region],
        aspect: f32,
        state: &str,
    ) {
        let placed = placed(buttons, aspect);
        for (i, &(index, x, y, radius)) in placed.iter().enumerate() {
            for &(other, x2, y2, radius2) in &placed[i + 1..] {
                let gap = ((x - x2).powi(2) + (y - y2).powi(2)).sqrt() - (radius + radius2);
                assert!(
                    gap >= MIN_GAP,
                    "slots {index}/{other} circle gap {gap:.4}h in {state}"
                );
            }
        }
        for (i, a) in regions.iter().enumerate() {
            for b in &regions[i + 1..] {
                let dx = (a.center.x - b.center.x) * aspect;
                let dy = a.center.y - b.center.y;
                let dist = (dx * dx + dy * dy).sqrt();
                assert!(
                    dist >= a.radius + b.radius - 1e-4,
                    "hit regions {:?}/{:?} overlap in {state}",
                    a.action,
                    b.action
                );
            }
        }
    }

    fn has_input(buttons: &[Shown], input: GameInput) -> bool {
        buttons
            .iter()
            .any(|button| matches!(button.action, Some(Kind::Input(action)) if action == input))
    }

    fn input_button(buttons: &[Shown], input: GameInput) -> &Shown {
        buttons
            .iter()
            .find(|button| matches!(button.action, Some(Kind::Input(action)) if action == input))
            .unwrap_or_else(|| panic!("missing {input:?} button"))
    }

    fn kind_button(buttons: &[Shown], kind: Kind) -> Option<&Shown> {
        buttons.iter().find(|button| button.action == Some(kind))
    }

    fn is_anchored(shown: &Shown) -> bool {
        shown.index > FIXED.len() && shown.index < FIRST_GRID_INDEX
    }

    fn is_grid_cell(shown: &Shown) -> bool {
        shown.index >= FIRST_GRID_INDEX && shown.index < NEXT_PAGE_INDEX
    }

    #[test]
    fn lantern_and_block_and_interact_conditions() {
        let mut ctx = full_context();
        ctx.is_dark = false;
        ctx.lantern_on = false;
        assert!(!has_input(
            &shown_for(&ctx, true, 16.0 / 9.0),
            GameInput::ToggleLantern
        ));
        ctx.is_dark = true;
        assert!(has_input(
            &shown_for(&ctx, true, 16.0 / 9.0),
            GameInput::ToggleLantern
        ));
        ctx.is_dark = false;
        ctx.lantern_on = true;
        assert!(has_input(
            &shown_for(&ctx, true, 16.0 / 9.0),
            GameInput::ToggleLantern
        ));
        ctx.has_lantern = false;
        ctx.lantern_on = false;
        assert!(!has_input(
            &shown_for(&ctx, true, 16.0 / 9.0),
            GameInput::ToggleLantern
        ));

        ctx.has_interactable = false;
        assert!(!has_input(
            &shown_for(&ctx, false, 16.0 / 9.0),
            GameInput::Interact
        ));
        ctx.has_interactable = true;
        assert!(has_input(
            &shown_for(&ctx, false, 16.0 / 9.0),
            GameInput::Interact
        ));
        ctx.dead = true;
        assert!(!has_input(
            &shown_for(&ctx, false, 16.0 / 9.0),
            GameInput::Interact
        ));

        let mut block_ctx = full_context();
        block_ctx.blocking = true;
        let expanded = shown_for(&block_ctx, true, 16.0 / 9.0);
        assert!(input_button(&expanded, GameInput::Block).active);
        block_ctx.blocking = false;
        assert!(!input_button(&shown_for(&block_ctx, true, 16.0 / 9.0), GameInput::Block).active);

        let open_more = overlay(
            &ctx,
            ViewConfig {
                expanded: true,
                ..ViewConfig::default()
            },
            16.0 / 9.0,
            str::to_owned,
        );
        assert!(kind_button(&open_more.buttons, Kind::More).unwrap().active);
        let closed_more = overlay(
            &ctx,
            ViewConfig {
                expanded: false,
                ..ViewConfig::default()
            },
            16.0 / 9.0,
            str::to_owned,
        );
        assert!(
            !kind_button(&closed_more.buttons, Kind::More)
                .unwrap()
                .active
        );
    }

    #[test]
    fn nearby_actions_stay_anchored_when_more_toggles_or_pages_change() {
        let mut ctx = full_context();
        ctx.has_mount_target = false;
        ctx.has_trade_target = false;
        ctx.has_stay_follow_target = false;
        ctx.wielding = false;
        ctx.has_lantern = false;
        ctx.lantern_on = false;
        ctx.is_dark = false;

        for aspect in ASPECTS {
            for scale in SCALES {
                let closed = overlay(
                    &ctx,
                    ViewConfig {
                        expanded: false,
                        page: 0,
                        size_scale: scale,
                    },
                    aspect,
                    str::to_owned,
                );
                let open = overlay(
                    &ctx,
                    ViewConfig {
                        expanded: true,
                        page: 0,
                        size_scale: scale,
                    },
                    aspect,
                    str::to_owned,
                );
                for input in [GameInput::ToggleWield, GameInput::Glide, GameInput::Sneak] {
                    assert_eq!(
                        input_button(&open.buttons, input).center,
                        input_button(&closed.buttons, input).center,
                        "{input:?} moved when More opened at aspect {aspect:.2}"
                    );
                }
                for page in 0..open.page_count {
                    let p = overlay(
                        &ctx,
                        ViewConfig {
                            expanded: true,
                            page,
                            size_scale: scale,
                        },
                        aspect,
                        str::to_owned,
                    );
                    for input in [GameInput::ToggleWield, GameInput::Glide, GameInput::Sneak] {
                        assert_eq!(
                            input_button(&p.buttons, input).center,
                            input_button(&closed.buttons, input).center
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn priority_tier_and_dynamic_labels() {
        let ctx = full_context();
        let closed = shown_for(&ctx, false, 16.0 / 9.0);
        let tier: Vec<_> = closed
            .iter()
            .filter(|b| is_anchored(b))
            .filter_map(|b| match b.action {
                Some(Kind::Input(input)) => Some(input),
                _ => None,
            })
            .collect();
        assert_eq!(tier, ANCHOR_TIER_INPUTS.to_vec());
        for (slot, input) in ANCHOR_TIER_INPUTS.iter().enumerate() {
            let b = input_button(&closed, *input);
            assert!((b.center.y - TIER_ROWS[slot]).abs() < 1e-6);
        }
        assert!(!has_input(&closed, GameInput::ToggleChat));

        let mut riding = full_context();
        riding.riding = true;
        let mount_spec = layout(&riding)
            .into_iter()
            .find(|spec| spec.kind == Kind::Input(GameInput::Mount))
            .unwrap();
        assert!(mount_spec.enabled && mount_spec.active);
        assert_eq!(mount_spec.label_key, "hud-unmount");
    }

    #[test]
    fn chat_leads_grid_and_pagination_reaches_every_context_action() {
        let mut ctx = full_context();
        let page0 = overlay(
            &ctx,
            ViewConfig {
                expanded: true,
                page: 0,
                size_scale: 1.0,
            },
            16.0 / 9.0,
            str::to_owned,
        );
        assert!(is_grid_cell(input_button(
            &page0.buttons,
            GameInput::ToggleChat
        )));
        ctx.chat_visible = true;
        let chat_open = overlay(
            &ctx,
            ViewConfig {
                expanded: true,
                page: 0,
                size_scale: 1.0,
            },
            16.0 / 9.0,
            str::to_owned,
        );
        assert!(input_button(&chat_open.buttons, GameInput::ToggleChat).active);

        for (name, c) in contexts() {
            for aspect in ASPECTS {
                for scale in SCALES {
                    let first = overlay(
                        &c,
                        ViewConfig {
                            expanded: true,
                            page: 0,
                            size_scale: scale,
                        },
                        aspect,
                        str::to_owned,
                    );
                    let expected: Vec<GameInput> = layout(&c)
                        .into_iter()
                        .filter(|spec| spec.enabled)
                        .map(|spec| match spec.kind {
                            Kind::Input(i) => i,
                            _ => unreachable!(),
                        })
                        .collect();
                    let mut found: Vec<GameInput> = first
                        .buttons
                        .iter()
                        .filter(|b| is_anchored(b))
                        .filter_map(|b| match b.action {
                            Some(Kind::Input(input)) => Some(input),
                            _ => None,
                        })
                        .collect();
                    for page in 0..first.page_count {
                        let frame = overlay(
                            &c,
                            ViewConfig {
                                expanded: true,
                                page,
                                size_scale: scale,
                            },
                            aspect,
                            str::to_owned,
                        );
                        assert_eq!(frame.page, page);
                        for button in &frame.buttons {
                            if let Some(Kind::Input(input)) = button.action
                                && is_grid_cell(button)
                            {
                                assert!(
                                    !found.contains(&input),
                                    "{input:?} duplicated ({name}, aspect {aspect:.2}, scale \
                                     {scale})"
                                );
                                found.push(input);
                            }
                        }
                    }
                    let mut found_sorted = found.clone();
                    let mut exp_sorted = expected.clone();
                    found_sorted.sort_by_key(|i| format!("{i:?}"));
                    exp_sorted.sort_by_key(|i| format!("{i:?}"));
                    assert_eq!(
                        found_sorted, exp_sorted,
                        "context actions missing ({name}, aspect {aspect:.2}, scale {scale})"
                    );
                    let max_pages = if aspect >= 16.0 / 9.0 {
                        2
                    } else if aspect >= MIN_PHONE_ASPECT {
                        3
                    } else {
                        5
                    };
                    assert!(
                        first.page_count <= max_pages,
                        "aspect {aspect:.2} scale {scale} has {} pages (max {max_pages})",
                        first.page_count
                    );
                    assert_eq!(
                        kind_button(&first.buttons, Kind::NextPage).is_some(),
                        first.page_count > 1
                    );
                }
            }
        }

        let clamped = overlay(
            &full_context(),
            ViewConfig {
                expanded: true,
                page: 99,
                size_scale: 1.0,
            },
            16.0 / 9.0,
            str::to_owned,
        );
        assert!(clamped.page < clamped.page_count);
    }

    #[test]
    fn grid_buttons_are_large_on_phone_shapes() {
        for aspect in ASPECTS.into_iter().filter(|a| *a >= MIN_PHONE_ASPECT) {
            for scale in SCALES {
                let frame = overlay(
                    &full_context(),
                    ViewConfig {
                        expanded: true,
                        page: 0,
                        size_scale: scale,
                    },
                    aspect,
                    str::to_owned,
                );
                for button in &frame.buttons {
                    if is_grid_cell(button) {
                        assert!(
                            button.diameter >= 0.09,
                            "grid button too small ({}) at aspect {aspect:.2} scale {scale:.2}",
                            button.diameter
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn circular_hit_regions_match_drawn_buttons() {
        let buttons = shown_for(&full_context(), true, 16.0 / 9.0);
        let regions = regions(&buttons);
        let glide = input_button(&buttons, GameInput::Glide);
        let region = regions
            .iter()
            .find(|r| r.action == Kind::Input(GameInput::Glide))
            .unwrap();
        let (width, height) = (1920.0, 1080.0);
        let center = Vec2::new(glide.center.x * width, glide.center.y * height);
        assert!(region.contains(center, width, height));
        let r_px = region.radius * height;
        assert!(region.contains(center + Vec2::new(r_px * 0.6, r_px * 0.6), width, height));
        assert!(!region.contains(center + Vec2::new(r_px * 1.05, 0.0), width, height));
    }

    #[test]
    fn buttons_never_overlap_and_stay_inside_screen() {
        for (name, ctx) in contexts() {
            for aspect in ASPECTS {
                for scale in SCALES {
                    for expanded in [false, true] {
                        let base = overlay(
                            &ctx,
                            ViewConfig {
                                expanded,
                                page: 0,
                                size_scale: scale,
                            },
                            aspect,
                            str::to_owned,
                        );
                        for page in 0..base.page_count.max(1) {
                            let frame = overlay(
                                &ctx,
                                ViewConfig {
                                    expanded,
                                    page,
                                    size_scale: scale,
                                },
                                aspect,
                                str::to_owned,
                            );
                            let state = format!(
                                "{name} aspect={aspect:.2} scale={scale:.2} open={expanded} \
                                 page={page}"
                            );
                            assert_apart_and_hit_separated(
                                &frame.buttons,
                                &regions(&frame.buttons),
                                aspect,
                                &state,
                            );
                            for (index, x, y, radius) in placed(&frame.buttons, aspect) {
                                assert!(
                                    x - radius >= -1e-4 && x + radius <= aspect + 1e-4,
                                    "slot {index} off screen horizontally in {state}: x={x} \
                                     r={radius}"
                                );
                                assert!(
                                    y - radius >= -1e-4 && y + radius <= 1.0 + 1e-4,
                                    "slot {index} off screen vertically in {state}: y={y} \
                                     r={radius}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn regions_stay_clear_of_bottom_hotbar() {
        for aspect in ASPECTS {
            for scale in SCALES {
                let frame = overlay(
                    &full_context(),
                    ViewConfig {
                        expanded: true,
                        page: 0,
                        size_scale: scale,
                    },
                    aspect,
                    str::to_owned,
                );
                for region in regions(&frame.buttons) {
                    assert!(
                        region.center.y + region.radius <= PANEL_BOTTOM_LIMIT + 1e-4
                            || region.center.y < 0.1,
                        "hit region reaches hotbar at aspect {aspect:.2}: {:?} bottom={}",
                        region.action,
                        region.center.y + region.radius
                    );
                }
            }
        }
    }

    #[test]
    fn menus_and_hotbar_clear_minimap() {
        for aspect in ASPECTS {
            let buttons = shown_for(&full_context(), false, aspect);
            for input in [GameInput::Inventory, GameInput::Diary, GameInput::Escape] {
                let button = input_button(&buttons, input);
                assert!(
                    button.center.x + button.diameter / (2.0 * aspect) <= 0.67,
                    "{input:?} overlaps minimap at aspect {aspect:.2}"
                );
            }
        }
    }

    #[test]
    fn chat_input_overlay_shows_only_send_and_hide() {
        let mut ctx = full_context();
        ctx.chat_input = true;
        let frame = overlay(&ctx, ViewConfig::default(), 16.0 / 9.0, str::to_owned);
        assert_eq!(frame.buttons.len(), 2);
        assert!(!frame.stick.visible);
        assert!(
            frame
                .buttons
                .iter()
                .any(|b| b.action == Some(Kind::ChatSend))
        );
        assert!(
            frame
                .buttons
                .iter()
                .any(|b| b.action == Some(Kind::Input(GameInput::Chat)))
        );
        let mut indexes: Vec<usize> = frame.buttons.iter().map(|b| b.index).collect();
        indexes.sort_unstable();
        indexes.dedup();
        assert_eq!(indexes.len(), 2);
        assert!(indexes.iter().all(|&index| index < COUNT));

        let regs = regions(&frame.buttons);
        let (width, height) = (1280.0, 720.0);
        let mut controller = TouchController::new();
        let send = regs.iter().find(|r| r.action == Kind::ChatSend).unwrap();
        let pos = Vec2::new(send.center.x * width, send.center.y * height);
        assert_eq!(controller.press(&regs, 1, pos, width, height), vec![
            TouchEvent::ChatSend
        ]);
        assert!(controller.release(1).is_empty());

        // Existing button regression guard: is_anchored range excludes fixed
        // slots and grid cells (index > FIXED.len(), not >= 1 + FIXED.len()).
        assert!(!is_anchored_test_index(FIXED.len()));
        assert!(is_anchored_test_index(FIXED.len() + 1));
    }

    fn is_anchored_test_index(index: usize) -> bool {
        index > FIXED.len() && index < FIRST_GRID_INDEX
    }

    #[test]
    fn respawn_and_widget_ids() {
        let respawns = |ctx: &Context| {
            shown_for(ctx, false, 16.0 / 9.0)
                .iter()
                .filter(|b| b.action == Some(Kind::Input(GameInput::Respawn)))
                .count()
        };
        assert_eq!(respawns(&full_context()), 0);
        assert_eq!(respawns(&dead_context()), 1);

        let dead = shown_for(&dead_context(), false, 16.0 / 9.0);
        assert_eq!(dead.len(), 5);
        assert!(kind_button(&dead, Kind::NextPage).is_none());
        let dead_open = overlay(
            &dead_context(),
            ViewConfig {
                expanded: true,
                ..ViewConfig::default()
            },
            16.0 / 9.0,
            str::to_owned,
        );
        assert!(has_input(&dead_open.buttons, GameInput::ToggleChat));
        assert!(!dead_open.stick.visible);

        for (name, ctx) in contexts() {
            for expanded in [false, true] {
                let buttons = shown_for(&ctx, expanded, 16.0 / 9.0);
                let mut indexes: Vec<usize> = buttons.iter().map(|b| b.index).collect();
                indexes.sort_unstable();
                indexes.dedup();
                assert_eq!(
                    indexes.len(),
                    buttons.len(),
                    "duplicate widget index in {name}"
                );
                assert!(indexes.iter().all(|&index| index < COUNT));
            }
        }
    }

    #[test]
    fn fixed_actions_never_shift_when_wielding_or_interact_changes() {
        let fixed_inputs = [
            GameInput::Inventory,
            GameInput::Diary,
            GameInput::Escape,
            GameInput::Slot1,
            GameInput::Slot2,
            GameInput::Slot3,
            GameInput::Slot4,
            GameInput::Slot5,
            GameInput::Jump,
            GameInput::Secondary,
            GameInput::Roll,
            GameInput::Primary,
            GameInput::ToggleWield,
            GameInput::Interact,
        ];
        let mut unwield = full_context();
        unwield.wielding = false;
        unwield.has_mount_target = false;
        unwield.has_trade_target = false;
        unwield.has_stay_follow_target = false;

        let mut wield = unwield;
        wield.wielding = true;

        let mut no_interact = wield;
        no_interact.has_interactable = false;

        for aspect in ASPECTS {
            for scale in SCALES {
                let base = overlay(
                    &unwield,
                    ViewConfig {
                        expanded: false,
                        page: 0,
                        size_scale: scale,
                    },
                    aspect,
                    str::to_owned,
                )
                .buttons;
                for (ctx, expanded) in [
                    (&unwield, true),
                    (&wield, false),
                    (&wield, true),
                    (&no_interact, true),
                ] {
                    let frame = overlay(
                        ctx,
                        ViewConfig {
                            expanded,
                            page: 0,
                            size_scale: scale,
                        },
                        aspect,
                        str::to_owned,
                    );
                    for page in 0..frame.page_count {
                        let p_frame = overlay(
                            ctx,
                            ViewConfig {
                                expanded,
                                page,
                                size_scale: scale,
                            },
                            aspect,
                            str::to_owned,
                        );
                        for input in fixed_inputs {
                            if input == GameInput::Interact && !ctx.has_interactable {
                                continue;
                            }
                            let b = input_button(&p_frame.buttons, input);
                            let base_b = input_button(&base, input);
                            assert_eq!(
                                b.center, base_b.center,
                                "{input:?} shifted on state/more/page change at aspect {aspect:.2}"
                            );
                            assert_eq!(b.diameter, base_b.diameter);
                        }
                        let wield_buttons: Vec<_> = p_frame
                            .buttons
                            .iter()
                            .filter(|b| b.action == Some(Kind::Input(GameInput::ToggleWield)))
                            .collect();
                        assert_eq!(wield_buttons.len(), 1);
                        for anchor in ANCHOR_TIER_INPUTS {
                            let cur = p_frame
                                .buttons
                                .iter()
                                .find(|b| b.action == Some(Kind::Input(anchor)));
                            let bas = base.iter().find(|b| b.action == Some(Kind::Input(anchor)));
                            if let (Some(c), Some(b0)) = (cur, bas) {
                                assert_eq!(c.center, b0.center, "{anchor:?} anchor moved");
                                assert_eq!(c.diameter, b0.diameter);
                            }
                        }
                    }
                }
            }
        }

        let unw = shown_for(&unwield, false, 16.0 / 9.0);
        let w = shown_for(&wield, false, 16.0 / 9.0);
        let b_unw = input_button(&unw, GameInput::ToggleWield);
        let b_w = input_button(&w, GameInput::ToggleWield);
        assert_ne!(b_unw.label, b_w.label);
        assert!(!b_unw.active && b_w.active);
    }

    #[test]
    fn more_grid_hugs_thumb_and_anchors_stay_put() {
        let ctx = full_context();
        let closed = overlay(&ctx, ViewConfig::default(), 16.0 / 9.0, str::to_owned);
        let open = overlay(
            &ctx,
            ViewConfig {
                expanded: true,
                page: 0,
                size_scale: 1.0,
            },
            16.0 / 9.0,
            str::to_owned,
        );
        let more_closed = kind_button(&closed.buttons, Kind::More).unwrap();
        let more_open = kind_button(&open.buttons, Kind::More).unwrap();
        assert_eq!(more_closed.center, more_open.center);
        assert!(more_open.active);

        let cells: Vec<_> = open.buttons.iter().filter(|b| is_grid_cell(b)).collect();
        assert!(!cells.is_empty());
        let rightmost = cells
            .iter()
            .max_by(|a, b| a.center.x.partial_cmp(&b.center.x).unwrap())
            .unwrap();
        for cell in &cells {
            assert!(cell.center.x < more_open.center.x);
        }
        assert!(
            rightmost.center.x > 0.54,
            "expanded grid still sits too far from right thumb: rightmost x={}",
            rightmost.center.x
        );

        for input in [
            GameInput::Primary,
            GameInput::Secondary,
            GameInput::Roll,
            GameInput::Jump,
            GameInput::ToggleWield,
        ] {
            assert_eq!(
                input_button(&closed.buttons, input).center,
                input_button(&open.buttons, input).center
            );
        }
    }

    #[test]
    fn top_menu_and_hotbar_respect_thumb_and_safe_margins() {
        for aspect in ASPECTS {
            for scale in SCALES {
                let frame = overlay(
                    &full_context(),
                    ViewConfig {
                        expanded: true,
                        page: 0,
                        size_scale: scale,
                    },
                    aspect,
                    str::to_owned,
                );
                for input in [GameInput::Inventory, GameInput::Diary, GameInput::Escape] {
                    let b = input_button(&frame.buttons, input);
                    assert!(b.center.y >= 0.085, "{input:?} too close to top");
                    assert!(
                        b.center.x - (b.diameter * 0.5) / aspect >= 0.06,
                        "{input:?} too close to left edge"
                    );
                }
                for input in [
                    GameInput::Slot1,
                    GameInput::Slot2,
                    GameInput::Slot3,
                    GameInput::Slot4,
                    GameInput::Slot5,
                ] {
                    let b = input_button(&frame.buttons, input);
                    if aspect >= 16.0 / 9.0 {
                        assert!((b.center.y - ROW_HOTBAR).abs() < 1e-5);
                    }
                    let dx = (b.center.x - STICK_X) * aspect;
                    let dy = b.center.y - STICK_Y;
                    let dist = (dx * dx + dy * dy).sqrt();
                    assert!(
                        dist >= (b.diameter + D_STICK * scale) * 0.5 + MIN_GAP - 1e-4,
                        "{input:?} overlaps stick at aspect {aspect:.2}"
                    );
                }
            }
        }
    }

    #[test]
    fn stick_sprint_engages_after_hold_and_releases_with_hysteresis() {
        let (w, h) = (1920.0, 1080.0);
        let travel_px = STICK_TRAVEL * h;
        let origin = Vec2::new(300.0, 800.0);
        let mut tc = TouchController::new();
        tc.set_params(1.0, 1.0, false);
        tc.press(&[], 1, origin, w, h);

        let ev = tc.move_to(1, origin + Vec2::new(0.0, -travel_px * 0.86), h);
        assert_eq!(ev.len(), 1);
        let TouchEvent::Move { x: _, y } = ev[0] else {
            panic!("expected move")
        };
        assert!(
            y > 0.78 && y < 0.98,
            "pre-sprint speed should be < 1.0: {y}"
        );

        assert!(tc.tick_sprint(0.1).is_empty());
        assert!(tc.tick_sprint(0.1).is_empty());
        assert!(!tc.visual_state(w, h).stick.sprint);

        let ev = tc.tick_sprint(0.06);
        assert_eq!(ev.len(), 1);
        let TouchEvent::Move { x, y } = ev[0] else {
            panic!("expected sprint move")
        };
        assert!(x.abs() < 1e-4 && (y - 1.0).abs() < 1e-4);
        assert!(tc.visual_state(w, h).stick.sprint);

        tc.move_to(1, origin + Vec2::new(0.0, -travel_px * 0.74), h);
        assert!(tc.tick_sprint(0.05).is_empty());
        assert!(tc.visual_state(w, h).stick.sprint);

        let frame = overlay(
            &full_context(),
            ViewConfig::default(),
            16.0 / 9.0,
            str::to_owned,
        );
        let regs = regions(&frame.buttons);
        let atk = button_pos(&regs, Kind::Input(GameInput::Primary), w, h);
        assert_eq!(tc.press(&regs, 2, atk, w, h), vec![TouchEvent::Button(
            GameInput::Primary,
            true
        )]);
        assert!(!tc.release(2).is_empty());
        assert!(tc.visual_state(w, h).stick.sprint);

        let ev = tc.move_to(1, origin + Vec2::new(0.0, -travel_px * 0.68), h);
        assert_eq!(ev.len(), 1);
        assert!(!tc.visual_state(w, h).stick.sprint);

        tc.move_to(1, origin + Vec2::new(0.0, -travel_px * 0.92), h);
        let ev = tc.tick_sprint(0.3);
        assert_eq!(ev.len(), 1);
        assert!(tc.visual_state(w, h).stick.sprint);
        assert_eq!(tc.release(1), vec![TouchEvent::Move { x: 0.0, y: 0.0 }]);
        assert!(!tc.visual_state(w, h).stick.sprint);
    }

    // -----------------------------------------------------------------------
    // TouchController unit tests
    // -----------------------------------------------------------------------

    fn button_pos(regions: &[Region], kind: Kind, width: f32, height: f32) -> Vec2<f32> {
        let r = regions
            .iter()
            .find(|r| r.action == kind)
            .expect("region exists");
        Vec2::new(r.center.x * width, r.center.y * height)
    }

    #[test]
    fn multi_touch_move_look_attack_and_refcount() {
        let frame = overlay(
            &full_context(),
            ViewConfig::default(),
            16.0 / 9.0,
            str::to_owned,
        );
        let regs = regions(&frame.buttons);
        let (w, h) = (1920.0, 1080.0);
        let mut tc = TouchController::new();
        tc.set_params(1.0, 1.0, false);

        let ev = tc.press(&regs, 1, Vec2::new(300.0, 800.0), w, h);
        assert!(ev.contains(&TouchEvent::Move { x: 0.0, y: 0.0 }));
        assert!(tc.visual_state(w, h).stick.active);
        let stick_origin = tc.visual_state(w, h).stick.center;
        assert!((stick_origin.x * w - 300.0).abs() < 1e-3);
        assert!((stick_origin.y * h - 800.0).abs() < 1e-3);

        let attack_pos = button_pos(&regs, Kind::Input(GameInput::Primary), w, h);
        assert_eq!(tc.press(&regs, 2, attack_pos, w, h), vec![
            TouchEvent::Button(GameInput::Primary, true)
        ]);
        assert!(tc.press(&regs, 3, attack_pos, w, h).is_empty());
        assert!(tc.release(2).is_empty());
        assert_eq!(tc.release(3), vec![TouchEvent::Button(
            GameInput::Primary,
            false
        )]);

        assert!(
            tc.press(&regs, 4, Vec2::new(1500.0, 400.0), w, h)
                .is_empty()
        );
        let look_move = tc.move_to(4, Vec2::new(1520.0, 410.0), h);
        assert_eq!(look_move.len(), 1);
        assert!(matches!(look_move[0], TouchEvent::Look { dx, .. } if dx > 0.0));

        let move_ev = tc.move_to(1, Vec2::new(300.0, 800.0 - 250.0), h);
        assert!(
            move_ev
                .iter()
                .any(|e| matches!(e, TouchEvent::Move { y, .. } if *y > 0.9))
        );
        assert!(
            tc.release(4)
                .iter()
                .all(|e| !matches!(e, TouchEvent::Move { .. }))
        );
        assert_eq!(tc.release(1), vec![TouchEvent::Move { x: 0.0, y: 0.0 }]);
        assert!(tc.is_empty());
    }

    #[test]
    fn stick_deadzone_clamp_and_visual_knob() {
        let mut tc = TouchController::new();
        tc.set_params(1.0, 1.0, false);
        let (w, h) = (1920.0, 1080.0);
        let origin = Vec2::new(200.0, 800.0);
        tc.press(&[], 1, origin, w, h);

        let travel_px = STICK_TRAVEL * h;
        let small = tc.move_to(1, origin + Vec2::new(travel_px * 0.06, 0.0), h);
        assert!(
            small.is_empty(),
            "deadzone should produce no movement events"
        );
        assert!(tc.visual_state(w, h).stick.knob.x > tc.visual_state(w, h).stick.center.x);

        let ev = tc.move_to(1, origin + Vec2::new(travel_px * 0.6, 0.0), h);
        assert_eq!(ev.len(), 1);
        let TouchEvent::Move { x, y } = ev[0] else {
            panic!("expected move")
        };
        assert!(x > 0.4 && x < 0.7 && y.abs() < 1e-4);

        let ev = tc.move_to(1, origin + Vec2::new(travel_px * 5.0, 0.0), h);
        assert!(ev.iter().any(
            |e| matches!(e, TouchEvent::Move { x, y } if (*x - 1.0).abs() < 1e-4 && y.abs() < 1e-4)
        ));
        let vis = tc.visual_state(w, h).stick;
        let knob_dist_px = ((vis.knob.x - vis.center.x) * w).abs();
        assert!((knob_dist_px - travel_px).abs() < 0.5);
        assert_eq!(tc.release(1), vec![TouchEvent::Move { x: 0.0, y: 0.0 }]);
    }

    #[test]
    fn look_normalizes_by_height_and_caps_spikes() {
        let mut tc1 = TouchController::new();
        let mut tc2 = TouchController::new();
        tc1.set_params(1.0, 1.5, false);
        tc2.set_params(1.0, 1.5, false);
        tc1.press(&[], 1, Vec2::new(1000.0, 500.0), 1920.0, 1080.0);
        tc2.press(&[], 1, Vec2::new(2000.0, 1000.0), 3840.0, 2160.0);
        let e1 = tc1.move_to(1, Vec2::new(1108.0, 500.0), 1080.0);
        let e2 = tc2.move_to(1, Vec2::new(2216.0, 1000.0), 2160.0);
        let (Some(TouchEvent::Look { dx: dx1, .. }), Some(TouchEvent::Look { dx: dx2, .. })) =
            (e1.first(), e2.first())
        else {
            panic!("expected look deltas");
        };
        assert!((dx1 - dx2).abs() < 1e-3);

        let spike = tc1.move_to(1, Vec2::new(1108.0 + 500.0, 500.0), 1080.0);
        let Some(TouchEvent::Look { dx, .. }) = spike.first() else {
            panic!("expected look")
        };
        assert!((*dx - 0.12 * 1080.0 * 1.5).abs() < 1e-3);
    }

    #[test]
    fn second_finger_in_move_zone_and_ui_press_edges() {
        let mut tc = TouchController::new();
        let (w, h) = (1920.0, 1080.0);
        tc.press(&[], 1, Vec2::new(300.0, 800.0), w, h);
        assert!(tc.press(&[], 2, Vec2::new(400.0, 800.0), w, h).is_empty());
        assert!(matches!(
            tc.move_to(2, Vec2::new(420.0, 800.0), h).first(),
            Some(TouchEvent::Look { .. })
        ));

        let ctx = full_context();
        let frame = overlay(
            &ctx,
            ViewConfig {
                expanded: true,
                page: 0,
                size_scale: 1.0,
            },
            16.0 / 9.0,
            str::to_owned,
        );
        let regs = regions(&frame.buttons);
        let more_pos = button_pos(&regs, Kind::More, w, h);
        assert_eq!(tc.press(&regs, 10, more_pos, w, h), vec![
            TouchEvent::ToggleMore
        ]);
        assert!(tc.press(&regs, 11, more_pos, w, h).is_empty());
        assert!(tc.release(10).is_empty());
        assert!(tc.release(11).is_empty());

        if kind_button(&frame.buttons, Kind::NextPage).is_some() {
            let next_pos = button_pos(&regs, Kind::NextPage, w, h);
            assert_eq!(tc.press(&regs, 12, next_pos, w, h), vec![
                TouchEvent::NextPage
            ]);
            assert!(tc.release(12).is_empty());
        }
    }

    #[test]
    fn hidden_buttons_release_and_release_all_is_idempotent() {
        let mut ctx = full_context();
        ctx.has_interactable = true;
        let (w, h) = (1920.0, 1080.0);
        let frame = overlay(&ctx, ViewConfig::default(), 16.0 / 9.0, str::to_owned);
        let regs = regions(&frame.buttons);
        let mut tc = TouchController::new();
        let pos = button_pos(&regs, Kind::Input(GameInput::Interact), w, h);
        assert_eq!(tc.press(&regs, 1, pos, w, h), vec![TouchEvent::Button(
            GameInput::Interact,
            true
        )]);

        ctx.has_interactable = false;
        let frame2 = overlay(&ctx, ViewConfig::default(), 16.0 / 9.0, str::to_owned);
        let regs2 = regions(&frame2.buttons);
        assert_eq!(tc.retain_available(&regs2), vec![TouchEvent::Button(
            GameInput::Interact,
            false
        )]);
        assert!(tc.release(1).is_empty());

        let regs = regions(&shown_for(&full_context(), false, 16.0 / 9.0));
        let p1 = button_pos(&regs, Kind::Input(GameInput::Primary), w, h);
        let p2 = button_pos(&regs, Kind::Input(GameInput::Jump), w, h);
        tc.press(&regs, 5, p1, w, h);
        tc.press(&regs, 6, p1, w, h);
        tc.press(&regs, 7, p2, w, h);
        tc.press(&regs, 8, Vec2::new(250.0, 800.0), w, h);
        let ev = tc.release_all();
        assert_eq!(
            ev.iter()
                .filter(|e| matches!(e, TouchEvent::Button(GameInput::Primary, false)))
                .count(),
            1
        );
        assert_eq!(
            ev.iter()
                .filter(|e| matches!(e, TouchEvent::Button(GameInput::Jump, false)))
                .count(),
            1
        );
        assert_eq!(
            ev.iter()
                .filter(|e| matches!(e, TouchEvent::Move { x: 0.0, y: 0.0 }))
                .count(),
            1
        );
        assert!(tc.is_empty());
        assert!(tc.release_all().is_empty());
    }
}
