use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

pub const BERMUDA_MAP_ID: u32 = 1;
pub const BR_GAME_MODE: u32 = 1;
pub const BR_CASUAL_MATCH_MODE: u32 = 1;
pub const TOTAL_MATCH_PLAYERS: usize = 50;
pub const BOT_COUNT: usize = TOTAL_MATCH_PLAYERS - 1;
pub const WAITING_ISLAND_SECS: u64 = 15;
pub const PLANE_FLIGHT_SECS: f32 = 45.0;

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
    pub island_duration_secs: u64,
    pub plane_route: PlaneRoute,
    pub participants: Vec<MatchParticipant>,
}

impl MatchRoom {
    pub fn bot_count(&self) -> usize {
        self.participants.iter().filter(|p| p.is_bot).count()
    }

    pub fn advance_phase_if_ready(&mut self) -> Option<MatchPhase> {
        let elapsed = self.created_at.elapsed().as_secs();
        match self.phase {
            MatchPhase::WaitingIsland if elapsed >= self.island_duration_secs => {
                self.phase = MatchPhase::InPlane;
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
                if elapsed >= self.island_duration_secs + PLANE_FLIGHT_SECS as u64 =>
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
        let elapsed_in_plane =
            (self.created_at.elapsed().as_secs_f32() - self.island_duration_secs as f32).max(0.0);
        let t = (elapsed_in_plane / self.plane_route.duration_secs.max(1.0)).clamp(0.0, 1.0);
        let x = self.plane_route.start_x + (self.plane_route.end_x - self.plane_route.start_x) * t;
        let z = self.plane_route.start_z + (self.plane_route.end_z - self.plane_route.start_z) * t;
        (x, self.plane_route.altitude, z, t)
    }

    /// Advance 49-bot simulation by `dt` seconds (called at ~5 Hz from game_server).
    pub fn step_simulation(&mut self, dt: f32) {
        let (px, py, pz, plane_t) = self.plane_position();
        let phase = self.phase;

        for (idx, p) in self.participants.iter_mut().enumerate() {
            if !p.is_bot || !p.alive {
                continue;
            }
            match phase {
                MatchPhase::WaitingIsland => {
                    // Jog lively around WaitingIsland within [-22m..+22m]
                    let dx = p.target_x - p.pos_x;
                    let dz = p.target_z - p.pos_z;
                    let dist = (dx * dx + dz * dz).sqrt();
                    if dist < 2.0 {
                        let angle = ((idx as f32) * 2.399 + self.created_at.elapsed().as_secs_f32() * 0.4)
                            % std::f32::consts::TAU;
                        let r = 6.0 + ((idx * 7) % 16) as f32;
                        p.target_x = angle.cos() * r;
                        p.target_z = angle.sin() * r;
                    } else {
                        let speed = 4.5f32;
                        let nx = dx / dist;
                        let nz = dz / dist;
                        p.vel_x = nx * speed;
                        p.vel_y = 0.0;
                        p.vel_z = nz * speed;
                        p.pos_x += p.vel_x * dt;
                        p.pos_z += p.vel_z * dt;
                        p.yaw_deg = nx.atan2(nz).to_degrees();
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
                            // Spread landing target away from the flight line
                            let side = if idx % 2 == 0 { 1.0 } else { -1.0 };
                            let spread = 45.0 + ((idx * 13) % 180) as f32;
                            p.target_x = (px + side * spread * ((idx as f32).cos())).clamp(-420.0, 420.0);
                            p.target_z = (pz + side * spread * ((idx as f32).sin())).clamp(-420.0, 420.0);
                        }
                    } else if p.physx_state == PHYSX_SKYDIVING || p.physx_state == PHYSX_PARACHUTING {
                        let descent = if p.physx_state == PHYSX_SKYDIVING { 38.0 } else { 14.0 };
                        let horiz_speed = if p.physx_state == PHYSX_SKYDIVING { 22.0 } else { 11.0 };
                        let dx = p.target_x - p.pos_x;
                        let dz = p.target_z - p.pos_z;
                        let dist = (dx * dx + dz * dz).sqrt().max(0.01);
                        p.vel_x = (dx / dist) * horiz_speed;
                        p.vel_z = (dz / dist) * horiz_speed;
                        p.vel_y = -descent;
                        p.pos_x += p.vel_x * dt;
                        p.pos_z += p.vel_z * dt;
                        p.pos_y = (p.pos_y - descent * dt).max(12.0);
                        p.yaw_deg = p.vel_x.atan2(p.vel_z).to_degrees();

                        if p.pos_y <= 85.0 && p.physx_state == PHYSX_SKYDIVING {
                            p.physx_state = PHYSX_PARACHUTING;
                        }
                        if p.pos_y <= 12.0 {
                            p.pos_y = 12.0;
                            p.vel_y = 0.0;
                            p.physx_state = PHYSX_WALKING;
                        }
                    } else {
                        // Landed on Bermuda: roam toward safe zone center (0, 0) with waypoint jitter
                        let dx = p.target_x - p.pos_x;
                        let dz = p.target_z - p.pos_z;
                        let dist = (dx * dx + dz * dz).sqrt();
                        if dist < 4.0 {
                            let angle = ((idx as f32) * 1.618 + self.created_at.elapsed().as_secs_f32() * 0.15)
                                % std::f32::consts::TAU;
                            let r = 30.0 + ((idx * 17) % 240) as f32;
                            p.target_x = angle.cos() * r;
                            p.target_z = angle.sin() * r;
                        } else {
                            let speed = 5.2f32;
                            let nx = dx / dist;
                            let nz = dz / dist;
                            p.vel_x = nx * speed;
                            p.vel_y = 0.0;
                            p.vel_z = nz * speed;
                            p.pos_x += p.vel_x * dt;
                            p.pos_z += p.vel_z * dt;
                            p.yaw_deg = nx.atan2(nz).to_degrees();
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
    // Bermuda playable bounds approx [-450, 450] on X/Z
    let angle = rng.f32_unit() * std::f32::consts::TAU;
    let radius = 620.0f32;
    let sx = angle.cos() * radius;
    let sz = angle.sin() * radius;
    // Slight offset so route does not always cross dead-center
    let offset_x = (rng.f32_unit() - 0.5) * 180.0;
    let offset_z = (rng.f32_unit() - 0.5) * 180.0;
    PlaneRoute {
        start_x: sx + offset_x,
        start_z: sz + offset_z,
        end_x: -sx + offset_x,
        end_z: -sz + offset_z,
        altitude: 420.0,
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
        let sx = angle.cos() * radius;
        let sz = angle.sin() * radius;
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
            pos_y: 12.0,
            pos_z: sz,
            vel_x: 0.0,
            vel_y: 0.0,
            vel_z: 0.0,
            yaw_deg: 0.0,
            physx_state: PHYSX_WALKING,
            target_x: sx,
            target_z: sz,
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
        pos_y: 12.0,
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
        }
    }
}
