use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

pub const BERMUDA_MAP_ID: u32 = 1;
pub const BR_GAME_MODE: u32 = 1;
pub const BR_CASUAL_MATCH_MODE: u32 = 1;
pub const TOTAL_MATCH_PLAYERS: usize = 50;
pub const BOT_COUNT: usize = TOTAL_MATCH_PLAYERS - 1;
pub const WAITING_ISLAND_SECS: u64 = 15;
/// Real WaitingIsland floor height measured from live OB37 client (`pos_y = -70.6`).
pub const WAITING_ISLAND_Y: f32 = -70.6;
/// Matches OB37 `AirtransportParams..ctor` (`0x1d1a3f0`: `0x42200000` = `40.0f` seconds).
pub const PLANE_FLIGHT_SECS: f32 = 40.0;

/// Real OB37 (1.94.1) WaitingIsland + Bermuda (PVP_Paradise 1202 split scenes)
/// binary navigation & heightmap grid extracted from `main.2019115740.com.dts.freefireth.obb`.
const BERMUDA_NAV_BYTES: &[u8] = include_bytes!("../data/bermuda_nav.bin");

pub struct NavGrid {
    pub min_x: f32,
    pub min_z: f32,
    pub cell_size: f32,
    pub width: usize,
    pub height: usize,
    #[allow(dead_code)]
    pub default_y: f32,
    blocked: Vec<u8>,
    heights_cm: Vec<i16>,
}

impl NavGrid {
    fn parse(blob: &[u8]) -> Self {
        assert!(blob.len() >= 24, "nav grid blob too small");
        let min_x = f32::from_le_bytes(blob[0..4].try_into().unwrap());
        let min_z = f32::from_le_bytes(blob[4..8].try_into().unwrap());
        let cell_size = f32::from_le_bytes(blob[8..12].try_into().unwrap());
        let width = u32::from_le_bytes(blob[12..16].try_into().unwrap()) as usize;
        let height = u32::from_le_bytes(blob[16..20].try_into().unwrap()) as usize;
        let default_y = i16::from_le_bytes(blob[20..22].try_into().unwrap()) as f32 / 100.0;
        let n = width * height;
        let b_len = (n + 7) / 8;
        let blocked = blob[24..24 + b_len].to_vec();
        let h_start = 24 + b_len;
        let mut heights_cm = Vec::with_capacity(n);
        for i in 0..n {
            let off = h_start + i * 2;
            heights_cm.push(i16::from_le_bytes([blob[off], blob[off + 1]]));
        }
        Self {
            min_x,
            min_z,
            cell_size,
            width,
            height,
            default_y,
            blocked,
            heights_cm,
        }
    }

    #[inline]
    fn cell_coords(&self, x: f32, z: f32) -> Option<(usize, usize)> {
        let gx = ((x - self.min_x) / self.cell_size).floor() as isize;
        let gz = ((z - self.min_z) / self.cell_size).floor() as isize;
        if gx < 0 || gz < 0 || (gx as usize) >= self.width || (gz as usize) >= self.height {
            None
        } else {
            Some((gx as usize, gz as usize))
        }
    }

    #[inline]
    fn cell_is_walkable(&self, gx: usize, gz: usize) -> bool {
        let idx = gz * self.width + gx;
        (self.blocked[idx >> 3] & (1u8 << (idx & 7))) == 0
    }

    /// Returns `true` if `(x, z)` is inside the map bounds and NOT blocked by any OB37 wall/building/fence/tree collider.
    #[inline]
    pub fn is_walkable(&self, x: f32, z: f32) -> bool {
        match self.cell_coords(x, z) {
            Some((gx, gz)) => self.cell_is_walkable(gx, gz),
            None => false,
        }
    }

    /// Returns smooth bilinearly interpolated real ground height `Y` from the OB37 collider/floor heightmap.
    pub fn get_ground_y(&self, x: f32, z: f32) -> f32 {
        let fx = ((x - self.min_x) / self.cell_size - 0.5).clamp(0.0, (self.width - 1) as f32);
        let fz = ((z - self.min_z) / self.cell_size - 0.5).clamp(0.0, (self.height - 1) as f32);
        let x0 = fx.floor() as usize;
        let z0 = fz.floor() as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let z1 = (z0 + 1).min(self.height - 1);
        let tx = fx - x0 as f32;
        let tz = fz - z0 as f32;
        let h00 = self.heights_cm[z0 * self.width + x0] as f32 / 100.0;
        let h10 = self.heights_cm[z0 * self.width + x1] as f32 / 100.0;
        let h01 = self.heights_cm[z1 * self.width + x0] as f32 / 100.0;
        let h11 = self.heights_cm[z1 * self.width + x1] as f32 / 100.0;
        let h0 = h00 * (1.0 - tx) + h10 * tx;
        let h1 = h01 * (1.0 - tx) + h11 * tx;
        h0 * (1.0 - tz) + h1 * tz
    }

    /// Spiral search for the nearest walkable cell center around `(x, z)`.
    pub fn nearest_walkable(&self, x: f32, z: f32, max_radius_cells: i32) -> (f32, f32) {
        if self.is_walkable(x, z) {
            return (x, z);
        }
        let cx = ((x - self.min_x) / self.cell_size)
            .floor()
            .clamp(0.0, (self.width - 1) as f32) as i32;
        let cz = ((z - self.min_z) / self.cell_size)
            .floor()
            .clamp(0.0, (self.height - 1) as f32) as i32;
        for r in 1..=max_radius_cells {
            for dz in -r..=r {
                for dx in -r..=r {
                    if dx.abs() != r && dz.abs() != r {
                        continue;
                    }
                    let gx = cx + dx;
                    let gz = cz + dz;
                    if gx >= 0
                        && gz >= 0
                        && (gx as usize) < self.width
                        && (gz as usize) < self.height
                        && self.cell_is_walkable(gx as usize, gz as usize)
                    {
                        return (
                            self.min_x + (gx as f32 + 0.5) * self.cell_size,
                            self.min_z + (gz as f32 + 0.5) * self.cell_size,
                        );
                    }
                }
            }
        }
        (x, z)
    }

    /// Attempt to move from `(x, z)` along unit direction `(dir_x, dir_z)` by `step` meters.
    /// If blocked by a wall/fence/building, smoothly tries deflected slide angles before giving up.
    /// Returns `Some((new_x, new_z, used_dir_x, used_dir_z))` guaranteed to land on a walkable cell.
    pub fn try_step(&self, x: f32, z: f32, dir_x: f32, dir_z: f32, step: f32) -> Option<(f32, f32, f32, f32)> {
        const ANGLES_DEG: &[f32] = &[0.0, 30.0, -30.0, 60.0, -60.0, 95.0, -95.0, 135.0, -135.0];
        for &ang in ANGLES_DEG {
            let (rx, rz) = if ang == 0.0 {
                (dir_x, dir_z)
            } else {
                let rad = ang.to_radians();
                let (s, c) = rad.sin_cos();
                (dir_x * c - dir_z * s, dir_x * s + dir_z * c)
            };
            let nx = x + rx * step;
            let nz = z + rz * step;
            // Check both destination and midpoint to prevent tunneling thin walls
            let mx = x + rx * (step * 0.5);
            let mz = z + rz * (step * 0.5);
            if self.is_walkable(nx, nz) && self.is_walkable(mx, mz) {
                return Some((nx, nz, rx, rz));
            }
        }
        None
    }
}

pub struct NavData {
    pub waiting_island: NavGrid,
    pub bermuda: NavGrid,
}

pub static NAV_DATA: LazyLock<NavData> = LazyLock::new(|| {
    assert!(&BERMUDA_NAV_BYTES[0..4] == b"BNAV", "invalid bermuda_nav.bin magic");
    let _ver = u32::from_le_bytes(BERMUDA_NAV_BYTES[4..8].try_into().unwrap());
    let wi_len = u32::from_le_bytes(BERMUDA_NAV_BYTES[8..12].try_into().unwrap()) as usize;
    let waiting_island = NavGrid::parse(&BERMUDA_NAV_BYTES[12..12 + wi_len]);
    let bm_off = 12 + wi_len;
    let bm_len = u32::from_le_bytes(BERMUDA_NAV_BYTES[bm_off..bm_off + 4].try_into().unwrap()) as usize;
    let bermuda = NavGrid::parse(&BERMUDA_NAV_BYTES[bm_off + 4..bm_off + 4 + bm_len]);
    NavData {
        waiting_island,
        bermuda,
    }
});

/// Real Bermuda (`PVP_Paradise`, `X ∈ [-350..1400], Z ∈ [-700..910]`) dry-land POI hubs for bot drops & patrol.
const BERMUDA_POI_HUBS: &[(f32, f32, f32)] = &[
    (120.0, 50.0, 45.0),     // Hangar / West Coast
    (360.0, -40.0, 55.0),    // Katulistiwa
    (580.0, 120.0, 60.0),    // Peak
    (780.0, -100.0, 55.0),   // Bimasakti Strip
    (960.0, 180.0, 55.0),    // Factory / Pochinok
    (900.0, 60.0, 50.0),     // Clock Tower / East Ridge
    (220.0, 320.0, 50.0),    // Observatory / Graveyard
    (680.0, 460.0, 55.0),    // Mill / Shipyard
];

fn smooth_turn_yaw(current_deg: f32, target_deg: f32, max_delta_deg: f32) -> f32 {
    let mut diff = (target_deg - current_deg) % 360.0;
    if diff > 180.0 {
        diff -= 360.0;
    } else if diff < -180.0 {
        diff += 360.0;
    }
    current_deg + diff.clamp(-max_delta_deg, max_delta_deg)
}

pub type MatchRegistry = Arc<Mutex<HashMap<u64, MatchRoom>>>;

pub fn new_registry() -> MatchRegistry {
    Arc::new(Mutex::new(HashMap::new()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchPhase {
    WaitingIsland,
    InPlane,
    Battle,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct PlaneRoute {
    pub start_x: f32,
    pub start_z: f32,
    pub end_x: f32,
    pub end_z: f32,
    pub altitude: f32,
    pub duration_secs: f32,
}

pub const PHYSX_WALKING: u8 = 0;
#[allow(dead_code)]
pub const PHYSX_FALLING: u8 = 1;
pub const PHYSX_PARACHUTING: u8 = 2;
pub const PHYSX_ONBOARD: u8 = 3;
pub const PHYSX_SKYDIVING: u8 = 4;

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct MatchParticipant {
    pub account_id: u64,
    pub nickname: String,
    pub is_bot: bool,
    pub level: u32,
    pub rank: u32,
    pub avatar_id: u32,
    pub head_pic: u32,
    pub banner_id: u32,
    pub clothes: Vec<u32>,
    pub drop_zone: &'static str,
    pub drop_progress: f32, // 0.12..0.85 along the plane route
    pub alive: bool,
    pub kills: u32,
    pub hp: u16,
    pub pos_x: f32,
    pub pos_y: f32,
    pub pos_z: f32,
    pub vel_x: f32,
    pub vel_y: f32,
    pub vel_z: f32,
    pub yaw_deg: f32,
    pub physx_state: u8,
    pub target_x: f32,
    pub target_z: f32,
}

#[derive(Debug, Clone)]
pub struct MatchRoom {
    pub match_id: u64,
    pub secret: String,
    pub prepare_token: String,
    pub map_id: u32,
    pub game_mode: u32,
    pub match_mode: u32,
    pub phase: MatchPhase,
    pub created_at: Instant,
    pub battle_started_at: Option<Instant>,
    pub island_duration_secs: u64,
    pub plane_route: PlaneRoute,
    pub participants: Vec<MatchParticipant>,
}

impl MatchRoom {
    pub fn bot_count(&self) -> usize {
        self.participants.iter().filter(|p| p.is_bot).count()
    }

    /// Reset the battle/plane clock to 0 (called when the Battle scene connects on the 2nd UDP socket).
    pub fn reset_battle_timer(&mut self) {
        self.battle_started_at = Some(Instant::now());
    }

    /// Elapsed milliseconds for `CMD_UDP_SYNC_SERVER_TIME (2000)`:
    /// uses `battle_started_at` once in `InPlane`/`Battle` so the plane starts at `t = 0` (route start),
    /// and `created_at` while on `WaitingIsland`.
    pub fn battle_elapsed_ms(&self) -> u32 {
        match self.phase {
            MatchPhase::WaitingIsland => self.created_at.elapsed().as_millis() as u32,
            MatchPhase::InPlane | MatchPhase::Battle => self
                .battle_started_at
                .map(|t| t.elapsed().as_millis() as u32)
                .unwrap_or(0),
        }
    }

    /// Elapsed seconds since battle/island start.
    #[allow(dead_code)]
    pub fn battle_elapsed_secs(&self) -> u32 {
        self.battle_elapsed_ms() / 1000
    }

    pub fn advance_phase_if_ready(&mut self) -> Option<MatchPhase> {
        let elapsed = self.created_at.elapsed().as_secs();
        match self.phase {
            MatchPhase::WaitingIsland if elapsed >= self.island_duration_secs => {
                self.phase = MatchPhase::InPlane;
                self.battle_started_at = Some(Instant::now());
                // Board all living participants onto the plane at route start
                let (sx, sy, sz) = (
                    self.plane_route.start_x,
                    self.plane_route.altitude,
                    self.plane_route.start_z,
                );
                for p in &mut self.participants {
                    if p.alive {
                        p.pos_x = sx;
                        p.pos_y = sy;
                        p.pos_z = sz;
                        p.vel_x = 0.0;
                        p.vel_y = 0.0;
                        p.vel_z = 0.0;
                        p.physx_state = PHYSX_ONBOARD;
                    }
                }
                Some(MatchPhase::InPlane)
            }
            MatchPhase::InPlane
                if self
                    .battle_started_at
                    .map(|t| t.elapsed().as_secs_f32() >= self.plane_route.duration_secs)
                    .unwrap_or(false) =>
            {
                self.phase = MatchPhase::Battle;
                // Eject any bots still on board at end of flight
                for p in &mut self.participants {
                    if p.is_bot && p.alive && p.physx_state == PHYSX_ONBOARD {
                        p.physx_state = PHYSX_SKYDIVING;
                    }
                }
                Some(MatchPhase::Battle)
            }
            _ => None,
        }
    }

    pub fn plane_position(&self) -> (f32, f32, f32, f32) {
        let elapsed_in_plane = self
            .battle_started_at
            .map(|t| t.elapsed().as_secs_f32())
            .unwrap_or(0.0);
        let t = (elapsed_in_plane / self.plane_route.duration_secs.max(1.0)).clamp(0.0, 1.0);
        let x = self.plane_route.start_x + (self.plane_route.end_x - self.plane_route.start_x) * t;
        let z = self.plane_route.start_z + (self.plane_route.end_z - self.plane_route.start_z) * t;
        (x, self.plane_route.altitude, z, t)
    }

    /// Advance 49-bot simulation by `dt` seconds (called at 20 Hz from game_server).
    pub fn step_simulation(&mut self, dt: f32) {
        let (px, py, pz, plane_t) = self.plane_position();
        let phase = self.phase;
        let elapsed_s = self.created_at.elapsed().as_secs_f32();
        // Live human ground anchor for smooth terrain-Y matching within visibility radius
        let human_ground = self
            .participants
            .first()
            .filter(|h| h.alive && h.physx_state == PHYSX_WALKING)
            .map(|h| (h.pos_x, h.pos_y, h.pos_z));
        // Snapshot current bot positions for lightweight personal-space separation (avoid stacking)
        let prev_positions: Vec<(f32, f32, bool)> = self
            .participants
            .iter()
            .map(|p| (p.pos_x, p.pos_z, p.alive && p.physx_state == PHYSX_WALKING))
            .collect();

        let wi_nav = &NAV_DATA.waiting_island;
        let bm_nav = &NAV_DATA.bermuda;

        for (idx, p) in self.participants.iter_mut().enumerate() {
            if !p.is_bot || !p.alive {
                continue;
            }
            match phase {
                MatchPhase::WaitingIsland => {
                    // Ensure bot is on a walkable cell of real WaitingIsland (level4)
                    if !wi_nav.is_walkable(p.pos_x, p.pos_z) {
                        let (wx, wz) = wi_nav.nearest_walkable(p.pos_x, p.pos_z, 12);
                        p.pos_x = wx;
                        p.pos_z = wz;
                    }
                    p.pos_y = WAITING_ISLAND_Y;
                    let dx = p.target_x - p.pos_x;
                    let dz = p.target_z - p.pos_z;
                    let dist = dx.hypot(dz);
                    if dist < 2.0 || !wi_nav.is_walkable(p.target_x, p.target_z) {
                        let angle = ((idx as f32) * 2.399 + elapsed_s * 0.45) % std::f32::consts::TAU;
                        let r = 8.0 + ((idx * 7) % 14) as f32;
                        let (tx, tz) = wi_nav.nearest_walkable(angle.cos() * r, angle.sin() * r, 12);
                        p.target_x = tx;
                        p.target_z = tz;
                    } else {
                        let speed = 4.5f32;
                        let mut nx = dx / dist;
                        let mut nz = dz / dist;
                        for (j, &(ox, oz, walking)) in prev_positions.iter().enumerate() {
                            if j == idx || !walking {
                                continue;
                            }
                            let sx = p.pos_x - ox;
                            let sz = p.pos_z - oz;
                            let sd = sx.hypot(sz);
                            if sd < 1.8 && sd > 0.01 {
                                nx += (sx / sd) * 0.6;
                                nz += (sz / sd) * 0.6;
                            }
                        }
                        let nlen = nx.hypot(nz).max(0.001);
                        nx /= nlen;
                        nz /= nlen;
                        if let Some((next_x, next_z, ux, uz)) =
                            wi_nav.try_step(p.pos_x, p.pos_z, nx, nz, speed * dt)
                        {
                            p.pos_x = next_x;
                            p.pos_z = next_z;
                            p.vel_x = ux * speed;
                            p.vel_y = 0.0;
                            p.vel_z = uz * speed;
                            let desired_yaw = ux.atan2(uz).to_degrees();
                            p.yaw_deg = smooth_turn_yaw(p.yaw_deg, desired_yaw, 240.0 * dt);
                        } else {
                            // Cornered: pick a fresh walkable target
                            let angle = ((idx as f32) * 1.91 + elapsed_s * 1.1) % std::f32::consts::TAU;
                            let r = 6.0 + ((idx * 5) % 15) as f32;
                            let (tx, tz) = wi_nav.nearest_walkable(angle.cos() * r, angle.sin() * r, 14);
                            p.target_x = tx;
                            p.target_z = tz;
                            p.vel_x = 0.0;
                            p.vel_z = 0.0;
                        }
                    }
                    p.physx_state = PHYSX_WALKING;
                }
                MatchPhase::InPlane | MatchPhase::Battle => {
                    if p.physx_state == PHYSX_ONBOARD {
                        p.pos_x = px;
                        p.pos_y = py;
                        p.pos_z = pz;
                        if plane_t >= p.drop_progress || phase == MatchPhase::Battle {
                            p.physx_state = PHYSX_SKYDIVING;
                            let (poi_x, poi_z, safe_r) =
                                BERMUDA_POI_HUBS[idx % BERMUDA_POI_HUBS.len()];
                            let spread = ((idx * 13) % 100) as f32 / 100.0 * safe_r;
                            let ang = (idx as f32) * 1.618;
                            let (tx, tz) = bm_nav.nearest_walkable(
                                poi_x + ang.cos() * spread,
                                poi_z + ang.sin() * spread,
                                20,
                            );
                            p.target_x = tx;
                            p.target_z = tz;
                        }
                    } else if p.physx_state == PHYSX_SKYDIVING || p.physx_state == PHYSX_PARACHUTING {
                        let mut ground_y = bm_nav.get_ground_y(p.pos_x, p.pos_z);
                        if let Some((hx, hy, hz)) = human_ground {
                            let hd = (p.pos_x - hx).hypot(p.pos_z - hz);
                            if hd < 60.0 {
                                let w = (1.0 - (hd / 60.0)).clamp(0.0, 1.0) * 0.5;
                                ground_y = ground_y * (1.0 - w) + hy * w;
                            }
                        }
                        let descent = if p.physx_state == PHYSX_SKYDIVING { 38.0 } else { 14.0 };
                        let horiz_speed = if p.physx_state == PHYSX_SKYDIVING { 28.0 } else { 14.0 };
                        let dx = p.target_x - p.pos_x;
                        let dz = p.target_z - p.pos_z;
                        let dist = dx.hypot(dz).max(0.01);
                        p.vel_x = (dx / dist) * horiz_speed;
                        p.vel_z = (dz / dist) * horiz_speed;
                        p.vel_y = -descent;
                        p.pos_x += p.vel_x * dt;
                        p.pos_z += p.vel_z * dt;
                        p.pos_y = (p.pos_y - descent * dt).max(ground_y);
                        let desired_yaw = p.vel_x.atan2(p.vel_z).to_degrees();
                        p.yaw_deg = smooth_turn_yaw(p.yaw_deg, desired_yaw, 240.0 * dt);

                        if p.pos_y <= ground_y + 75.0 && p.physx_state == PHYSX_SKYDIVING {
                            p.physx_state = PHYSX_PARACHUTING;
                        }
                        if p.pos_y <= ground_y {
                            let (lx, lz) = bm_nav.nearest_walkable(p.pos_x, p.pos_z, 25);
                            p.pos_x = lx;
                            p.pos_z = lz;
                            p.pos_y = bm_nav.get_ground_y(lx, lz);
                            p.vel_y = 0.0;
                            p.physx_state = PHYSX_WALKING;
                        }
                    } else {
                        // Landed on Bermuda: strictly stay on walkable cells of real OB37 nav grid
                        if !bm_nav.is_walkable(p.pos_x, p.pos_z) {
                            let (lx, lz) = bm_nav.nearest_walkable(p.pos_x, p.pos_z, 25);
                            p.pos_x = lx;
                            p.pos_z = lz;
                        }
                        let mut ground_y = bm_nav.get_ground_y(p.pos_x, p.pos_z);
                        if let Some((hx, hy, hz)) = human_ground {
                            let hd = (p.pos_x - hx).hypot(p.pos_z - hz);
                            if hd < 50.0 {
                                let nav_hy = bm_nav.get_ground_y(hx, hz);
                                let local_bias = (hy - nav_hy).clamp(-4.0, 4.0);
                                let w = (1.0 - (hd / 50.0)).clamp(0.0, 1.0);
                                ground_y += local_bias * w;
                            }
                        }
                        p.pos_y = ground_y;
                        let dx = p.target_x - p.pos_x;
                        let dz = p.target_z - p.pos_z;
                        let dist = dx.hypot(dz);
                        if dist < 3.0 || !bm_nav.is_walkable(p.target_x, p.target_z) {
                            let (poi_x, poi_z, safe_r) =
                                BERMUDA_POI_HUBS[idx % BERMUDA_POI_HUBS.len()];
                            let angle = ((idx as f32) * 1.618 + elapsed_s * 0.25) % std::f32::consts::TAU;
                            let r = 6.0 + (((idx * 17) % 100) as f32 / 100.0) * safe_r;
                            let (tx, tz) = bm_nav.nearest_walkable(
                                poi_x + angle.cos() * r,
                                poi_z + angle.sin() * r,
                                20,
                            );
                            p.target_x = tx;
                            p.target_z = tz;
                        } else {
                            let speed = 5.0f32;
                            let mut nx = dx / dist;
                            let mut nz = dz / dist;
                            for (j, &(ox, oz, walking)) in prev_positions.iter().enumerate() {
                                if j == idx || !walking {
                                    continue;
                                }
                                let sx = p.pos_x - ox;
                                let sz = p.pos_z - oz;
                                let sd = sx.hypot(sz);
                                if sd < 1.8 && sd > 0.01 {
                                    nx += (sx / sd) * 0.6;
                                    nz += (sz / sd) * 0.6;
                                }
                            }
                            let nlen = nx.hypot(nz).max(0.001);
                            nx /= nlen;
                            nz /= nlen;
                            if let Some((next_x, next_z, ux, uz)) =
                                bm_nav.try_step(p.pos_x, p.pos_z, nx, nz, speed * dt)
                            {
                                p.pos_x = next_x;
                                p.pos_z = next_z;
                                p.vel_x = ux * speed;
                                p.vel_y = 0.0;
                                p.vel_z = uz * speed;
                                let desired_yaw = ux.atan2(uz).to_degrees();
                                p.yaw_deg = smooth_turn_yaw(p.yaw_deg, desired_yaw, 240.0 * dt);
                            } else {
                                // Blocked by building/fence: pick a new open walkable target
                                let (poi_x, poi_z, safe_r) =
                                    BERMUDA_POI_HUBS[(idx + 1) % BERMUDA_POI_HUBS.len()];
                                let angle = ((idx as f32) * 2.13 + elapsed_s * 0.7) % std::f32::consts::TAU;
                                let (tx, tz) = bm_nav.nearest_walkable(
                                    poi_x + angle.cos() * safe_r * 0.5,
                                    poi_z + angle.sin() * safe_r * 0.5,
                                    20,
                                );
                                p.target_x = tx;
                                p.target_z = tz;
                                p.vel_x = 0.0;
                                p.vel_z = 0.0;
                            }
                        }
                    }
                }
            }
        }
    }

    /// Apply damage to `target_player_id` (1-based). Returns `Some((victim_id, killer_name, death_pos_cm))` if killed.
    pub fn apply_damage(
        &mut self,
        target_player_id: u32,
        attacker_player_id: u32,
        damage: u16,
    ) -> Option<(u32, String, (i32, i32, i32))> {
        let tidx = target_player_id.checked_sub(1)? as usize;
        if tidx >= self.participants.len() {
            return None;
        }
        if !self.participants[tidx].alive {
            return None;
        }
        self.participants[tidx].hp = self.participants[tidx].hp.saturating_sub(damage);
        if self.participants[tidx].hp == 0 {
            self.participants[tidx].alive = false;
            let pos = (
                (self.participants[tidx].pos_x * 100.0) as i32,
                (self.participants[tidx].pos_y * 100.0) as i32,
                (self.participants[tidx].pos_z * 100.0) as i32,
            );
            let killer_name = if let Some(aidx) = attacker_player_id.checked_sub(1) {
                if let Some(attacker) = self.participants.get_mut(aidx as usize) {
                    attacker.kills += 1;
                    attacker.nickname.clone()
                } else {
                    "BermudaPlayer".to_string()
                }
            } else {
                "BermudaPlayer".to_string()
            };
            Some((target_player_id, killer_name, pos))
        } else {
            None
        }
    }
}

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x9e37_79b9_7f4a_7c15 } else { seed })
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn range_usize(&mut self, bound: usize) -> usize {
        if bound == 0 {
            0
        } else {
            (self.next_u64() as usize) % bound
        }
    }

    fn range_u32(&mut self, lo: u32, hi_inclusive: u32) -> u32 {
        if hi_inclusive <= lo {
            return lo;
        }
        lo + (self.next_u64() as u32) % (hi_inclusive - lo + 1)
    }

    fn f32_unit(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32)
    }
}

const BOT_NAMES: &[&str] = &[
    "Kira_FF", "ShadowPeak", "Vortex77", "BermudaWolf", "GhostMill",
    "SniperRU", "Ares_07", "NekoRush", "TacticalFox", "MishaPro",
    "BlazeClock", "FrostByte", "Dante_99", "ValkyrieX", "Kobra_KZ",
    "NeonShot", "ZeroPing", "Reaper_44", "TornadoFF", "BimasaktiKid",
    "Loki_UA", "Hunter2022", "NovaStrike", "DeltaForce", "SiberianBear",
    "FuryHead", "Titan_01", "ScarletFF", "Raven_19", "PhantomX",
    "BooyahKing", "M4A1_Master", "AK_Legend", "GlooWallPro", "PochinokAce",
    "AlokMain", "KellySpeed", "HayatoBlade", "MaximHeal", "KlaPunch",
    "SentosaRun", "FactoryTop", "ShipyardOp", "CapeTownGG", "RimNamGhost",
    "MarsSniper", "ObsTower", "Katulistiwa", "GraveyardX", "HangarRush",
    "PeakLegend", "BunkerKing", "StormRider", "IronSight", "Headshot99",
    "ClutchGod", "SoloSquad", "MedkitPlz", "ZoneRunner", "FinalCircle",
];

const BERMUDA_DROP_ZONES: &[&str] = &[
    "Peak",
    "Clock Tower",
    "Factory",
    "Bimasakti Strip",
    "Mill",
    "Pochinok",
    "Katulistiwa",
    "Mars Electric",
    "Shipyard",
    "Cape Town",
    "Sentosa",
    "Rim Nam Village",
    "Observatory",
    "Graveyard",
    "Hangar",
    "Keraton",
];

const BOT_AVATARS: &[u32] = &[
    102000004, // Primis
    102000005, // Andrew
    102000006, // Ford
    102000007, // Maxim
    102000008, // Kla
    102000009, // Miguel
    102000010, // Antonio
    102000011, // Wukong
    102000012, // Hayato
    102000013, // Rafael
    102000014, // Joseph
    102000015, // Alok
    102000016, // Alvaro
    102000017, // Jota
    102000018, // Luqueta
    102000024, // Chrono
    102000025, // Skyler
];

fn pick_catalog_slice(prefix: u32, fallback: u32) -> Vec<u32> {
    let lo = prefix * 1_000_000;
    let hi = lo + 1_000_000;
    let mut list: Vec<u32> = crate::items::all_item_ids()
        .iter()
        .copied()
        .filter(|&id| id >= lo && id < hi)
        .take(250)
        .collect();
    if list.is_empty() {
        list.push(fallback);
    }
    list
}

fn generate_plane_route(rng: &mut Rng) -> PlaneRoute {
    // Real Bermuda corridor: Hangar (85, 48) <-> Clock Tower (2340, -580) (~2350m => ~58 m/s over 40s)
    let jitter_z = (rng.f32_unit() - 0.5) * 120.0;
    let reverse = (rng.next_u64() & 1) == 1;
    let (sx, sz, ex, ez) = if reverse {
        (2340.0, -580.0 + jitter_z, 85.0, 48.0 + jitter_z)
    } else {
        (85.0, 48.0 + jitter_z, 2340.0, -580.0 + jitter_z)
    };
    PlaneRoute {
        start_x: sx,
        start_z: sz,
        end_x: ex,
        end_z: ez,
        altitude: 350.0,
        duration_secs: PLANE_FLIGHT_SECS,
    }
}

pub fn generate_bots(match_id: u64, count: usize) -> Vec<MatchParticipant> {
    let mut rng = Rng::new(match_id ^ 0x517c_c1b7_2722_0a95);
    let tops = pick_catalog_slice(203, 203000001);
    let bottoms = pick_catalog_slice(204, 204000001);
    let shoes = pick_catalog_slice(205, 205000001);
    let heads = pick_catalog_slice(211, 211000001);
    let banners = pick_catalog_slice(901, 901000001);
    let avatars_pic = pick_catalog_slice(902, 902000001);

    let mut used_indices: Vec<usize> = (0..BOT_NAMES.len()).collect();
    // Fisher-Yates shuffle
    for i in (1..used_indices.len()).rev() {
        let j = rng.range_usize(i + 1);
        used_indices.swap(i, j);
    }

    let mut bots = Vec::with_capacity(count);
    for idx in 0..count {
        let base_name = BOT_NAMES[used_indices[idx % used_indices.len()]];
        let nickname = if idx < BOT_NAMES.len() {
            base_name.to_string()
        } else {
            format!("{}_{}", base_name, idx)
        };
        let avatar_id = BOT_AVATARS[rng.range_usize(BOT_AVATARS.len())];
        let clothes = vec![
            heads[rng.range_usize(heads.len())],
            tops[rng.range_usize(tops.len())],
            bottoms[rng.range_usize(bottoms.len())],
            shoes[rng.range_usize(shoes.len())],
        ];
        let drop_zone = BERMUDA_DROP_ZONES[rng.range_usize(BERMUDA_DROP_ZONES.len())];
        let drop_progress = 0.12 + rng.f32_unit() * 0.73;

        let angle = (idx as f32) * std::f32::consts::TAU / (count.max(1) as f32);
        let radius = 10.0 + ((idx % 5) as f32) * 2.5;
        let wi_nav = &NAV_DATA.waiting_island;
        let (sx, sz) = wi_nav.nearest_walkable(angle.cos() * radius, angle.sin() * radius, 16);
        let target_angle = angle + std::f32::consts::FRAC_PI_2;
        let (tx, tz) =
            wi_nav.nearest_walkable(target_angle.cos() * radius, target_angle.sin() * radius, 16);
        bots.push(MatchParticipant {
            account_id: 200_000_001 + idx as u64,
            nickname,
            is_bot: true,
            level: rng.range_u32(12, 68),
            rank: rng.range_u32(101, 326),
            avatar_id,
            head_pic: avatars_pic[rng.range_usize(avatars_pic.len())],
            banner_id: banners[rng.range_usize(banners.len())],
            clothes,
            drop_zone,
            drop_progress,
            alive: true,
            kills: 0,
            hp: 200,
            pos_x: sx,
            pos_y: WAITING_ISLAND_Y,
            pos_z: sz,
            vel_x: 0.0,
            vel_y: 0.0,
            vel_z: 0.0,
            yaw_deg: 0.0,
            physx_state: PHYSX_WALKING,
            target_x: tx,
            target_z: tz,
        });
    }
    bots
}

pub async fn create_bermuda_match(
    registry: &MatchRegistry,
    host_uid: u64,
    host_nickname: String,
    host_avatar_id: u32,
    host_head_pic: u32,
    host_banner_id: u32,
    host_clothes: Vec<u32>,
    map_id: u32,
    game_mode: u32,
    match_mode: u32,
) -> MatchRoom {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(100_001);
    let match_id = 100_000 + (now_ms % 900_000);
    let mut rng = Rng::new(match_id ^ host_uid);
    let plane_route = generate_plane_route(&mut rng);

    let mut participants = Vec::with_capacity(TOTAL_MATCH_PLAYERS);
    participants.push(MatchParticipant {
        account_id: host_uid,
        nickname: host_nickname,
        is_bot: false,
        level: 30,
        rank: 201,
        avatar_id: host_avatar_id,
        head_pic: host_head_pic,
        banner_id: host_banner_id,
        clothes: host_clothes,
        drop_zone: "PlayerChoice",
        drop_progress: 0.0,
        alive: true,
        kills: 0,
        hp: 200,
        pos_x: 0.0,
        pos_y: WAITING_ISLAND_Y,
        pos_z: 0.0,
        vel_x: 0.0,
        vel_y: 0.0,
        vel_z: 0.0,
        yaw_deg: 0.0,
        physx_state: PHYSX_WALKING,
        target_x: 0.0,
        target_z: 0.0,
    });
    participants.extend(generate_bots(match_id, BOT_COUNT));

    let room = MatchRoom {
        match_id,
        // Must be a valid 32-char hex string: OnMsgMatchMakingSussNtf (0x1ed0b18) calls HexStringToByte(secret)!
        secret: format!("0123456789abcdef{:016x}", match_id),
        prepare_token: format!("fedcba9876543210{:016x}", match_id),
        map_id: if map_id == 0 { BERMUDA_MAP_ID } else { map_id },
        game_mode: if game_mode == 0 { BR_GAME_MODE } else { game_mode },
        match_mode: if match_mode == 0 {
            BR_CASUAL_MATCH_MODE
        } else {
            match_mode
        },
        phase: MatchPhase::WaitingIsland,
        created_at: Instant::now(),
        battle_started_at: None,
        island_duration_secs: WAITING_ISLAND_SECS,
        plane_route,
        participants,
    };

    let mut map = registry.lock().await;
    map.insert(room.match_id, room.clone());
    room
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_49_unique_bots_with_valid_ob37_clothes() {
        let bots = generate_bots(123456, BOT_COUNT);
        assert_eq!(bots.len(), 49);
        let mut ids = std::collections::HashSet::new();
        for b in &bots {
            assert!(ids.insert(b.account_id));
            assert!(b.is_bot);
            assert_eq!(b.clothes.len(), 4);
            for &cid in &b.clothes {
                assert!(crate::items::is_valid_item(cid), "invalid cloth {}", cid);
            }
            assert!((0.12..=0.86).contains(&b.drop_progress));
            assert!(
                NAV_DATA.waiting_island.is_walkable(b.pos_x, b.pos_z),
                "bot {} spawned on blocked WaitingIsland cell ({:.1}, {:.1})",
                b.nickname,
                b.pos_x,
                b.pos_z
            );
        }
    }

    #[tokio::test]
    async fn bots_never_enter_blocked_cells_over_1000_ticks() {
        let reg = new_registry();
        let mut room = create_bermuda_match(
            &reg,
            100000001,
            "BermudaPlayer".to_string(),
            102000004,
            902000001,
            901000001,
            vec![],
            1,
            1,
            1,
        )
        .await;

        // 500 ticks (25s at 20 Hz) on WaitingIsland
        for tick in 0..500 {
            room.step_simulation(0.05);
            for (idx, p) in room.participants.iter().enumerate().skip(1) {
                assert!(
                    NAV_DATA.waiting_island.is_walkable(p.pos_x, p.pos_z),
                    "WaitingIsland tick {}: bot #{} entered blocked cell ({:.2}, {:.2})",
                    tick,
                    idx + 1,
                    p.pos_x,
                    p.pos_z
                );
            }
        }

        // Switch to Bermuda Battle (all 49 bots landed across real Bermuda POIs) and run 500 more ticks
        room.phase = MatchPhase::Battle;
        room.reset_battle_timer();
        for (idx, p) in room.participants.iter_mut().enumerate().skip(1) {
            let (poi_x, poi_z, safe_r) = BERMUDA_POI_HUBS[idx % BERMUDA_POI_HUBS.len()];
            let ang = (idx as f32) * 1.618;
            let (lx, lz) = NAV_DATA.bermuda.nearest_walkable(
                poi_x + ang.cos() * safe_r * 0.4,
                poi_z + ang.sin() * safe_r * 0.4,
                20,
            );
            p.pos_x = lx;
            p.pos_z = lz;
            p.pos_y = NAV_DATA.bermuda.get_ground_y(lx, lz);
            p.target_x = lx;
            p.target_z = lz;
            p.physx_state = PHYSX_WALKING;
        }

        for tick in 0..500 {
            room.step_simulation(0.05);
            for (idx, p) in room.participants.iter().enumerate().skip(1) {
                assert!(
                    NAV_DATA.bermuda.is_walkable(p.pos_x, p.pos_z),
                    "Bermuda Battle tick {}: bot #{} entered blocked cell ({:.2}, {:.2})",
                    tick,
                    idx + 1,
                    p.pos_x,
                    p.pos_z
                );
            }
        }
    }
}
