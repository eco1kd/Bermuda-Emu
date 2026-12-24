use rusqlite::{params, Connection, OptionalExtension, Result};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;

pub type Db = Arc<Mutex<Connection>>;

#[derive(Debug, Clone)]
pub struct GuestAccount {
    pub uid: u64,
    #[allow(dead_code)]
    pub password: String,
    pub open_id: String,
    pub access_token: String,
    pub refresh_token: String,
}

#[derive(Debug, Clone)]
pub struct PlayerProfile {
    pub uid: u64,
    pub nickname: String,
    pub level: u32,
    pub exp: u32,
    pub coins: u32,
    pub diamonds: i32,
    pub avatar_id: u32,
    pub skin_color: u32,
    pub clothes: Vec<u32>,
    pub banner_id: u32,
    pub head_pic: u32,
    pub slots: Vec<u32>,
    pub shows: Vec<u32>,
    pub game_bag_show: u32,
    pub emotes: Vec<(u32, u32)>,
}

pub fn default_unlocked_avatars() -> Vec<u32> {
    // Classic OB37 characters: Ford, Olivia, Kelly, Andrew, Nikita, Misha, Primis, Nulla, Maxim, Kla, Paloma, Miguel, Caroline, Antonio, Hayato
    (102000001..=102000015).collect()
}

pub fn init(path: &str) -> Result<Db> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS players (
            id INTEGER PRIMARY KEY,
            nickname TEXT NOT NULL,
            level INTEGER NOT NULL DEFAULT 30,
            diamonds INTEGER NOT NULL DEFAULT 99999,
            unlocked_items TEXT NOT NULL DEFAULT '[]'
        );
        CREATE TABLE IF NOT EXISTS avatar_clothes (
            uid INTEGER NOT NULL,
            avatar_id INTEGER NOT NULL,
            clothes TEXT NOT NULL DEFAULT '[]',
            skin_color INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (uid, avatar_id)
        );
        CREATE TABLE IF NOT EXISTS unlocked_avatars (
            uid INTEGER NOT NULL,
            avatar_id INTEGER NOT NULL,
            PRIMARY KEY (uid, avatar_id)
        );
        CREATE TABLE IF NOT EXISTS guests (
            uid INTEGER PRIMARY KEY,
            password TEXT NOT NULL UNIQUE,
            open_id TEXT NOT NULL,
            access_token TEXT NOT NULL,
            refresh_token TEXT NOT NULL
        );",
    )?;

    // Idempotent migrations for existing bermuda.db files
    let migrations = [
        "ALTER TABLE players ADD COLUMN coins INTEGER NOT NULL DEFAULT 999999",
        "ALTER TABLE players ADD COLUMN exp INTEGER NOT NULL DEFAULT 15000",
        "ALTER TABLE players ADD COLUMN avatar_id INTEGER NOT NULL DEFAULT 102000007",
        "ALTER TABLE players ADD COLUMN skin_color INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE players ADD COLUMN clothes TEXT NOT NULL DEFAULT '[]'",
        "ALTER TABLE players ADD COLUMN banner_id INTEGER NOT NULL DEFAULT 901000001",
        "ALTER TABLE players ADD COLUMN head_pic INTEGER NOT NULL DEFAULT 902000001",
        "ALTER TABLE players ADD COLUMN slots TEXT NOT NULL DEFAULT '[]'",
        "ALTER TABLE players ADD COLUMN shows TEXT NOT NULL DEFAULT '[]'",
        "ALTER TABLE players ADD COLUMN game_bag_show INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE players ADD COLUMN emotes TEXT NOT NULL DEFAULT '[]'",
    ];
    for sql in migrations {
        let _ = conn.execute(sql, []);
    }

    Ok(Arc::new(Mutex::new(conn)))
}

fn parse_u32_list(json_str: &str) -> Vec<u32> {
    serde_json::from_str::<Vec<u32>>(json_str).unwrap_or_default()
}

fn parse_emotes(json_str: &str) -> Vec<(u32, u32)> {
    serde_json::from_str::<Vec<(u32, u32)>>(json_str).unwrap_or_default()
}

fn row_to_player(r: &rusqlite::Row<'_>) -> Result<PlayerProfile> {
    let clothes_str: String = r.get(8)?;
    // The `unlocked_items` column is legacy: ownership is always the full OB37 catalog.
    let _legacy_items: String = r.get(11)?;
    let slots_str: String = r.get(12)?;
    let shows_str: String = r.get(13)?;
    let game_bag_show: i64 = r.get(14)?;
    let emotes_str: String = r.get(15)?;
    Ok(PlayerProfile {
        uid: r.get::<_, i64>(0)? as u64,
        nickname: r.get(1)?,
        level: r.get::<_, i64>(2)? as u32,
        exp: r.get::<_, i64>(3)? as u32,
        coins: r.get::<_, i64>(4)? as u32,
        diamonds: r.get::<_, i64>(5)? as i32,
        avatar_id: r.get::<_, i64>(6)? as u32,
        skin_color: r.get::<_, i64>(7)? as u32,
        clothes: parse_u32_list(&clothes_str),
        banner_id: r.get::<_, i64>(9)? as u32,
        head_pic: r.get::<_, i64>(10)? as u32,
        slots: parse_u32_list(&slots_str),
        shows: parse_u32_list(&shows_str),
        game_bag_show: game_bag_show as u32,
        emotes: parse_emotes(&emotes_str),
    })
}

/// Replace `p.clothes`/`p.skin_color` with the outfit stored for the *currently selected* avatar.
/// (Legacy rows without a per-avatar entry keep the old global `players.clothes` value.)
fn apply_avatar_override(conn: &Connection, p: &mut PlayerProfile) {
    if let Some((clothes, skin)) = load_avatar_clothes(conn, p.uid, p.avatar_id) {
        p.clothes = clothes;
        p.skin_color = skin;
    }
}

fn load_avatar_clothes(conn: &Connection, uid: u64, avatar_id: u32) -> Option<(Vec<u32>, u32)> {
    conn.query_row(
        "SELECT clothes, skin_color FROM avatar_clothes WHERE uid = ?1 AND avatar_id = ?2",
        params![uid as i64, avatar_id as i64],
        |r| {
            let c: String = r.get(0)?;
            Ok((parse_u32_list(&c), r.get::<_, i64>(1)? as u32))
        },
    )
    .optional()
    .ok()
    .flatten()
}

/// Outfit (clothes + skin color) saved for every avatar of the account.
pub async fn get_avatar_clothes_map(db: &Db, uid: u64) -> Result<HashMap<u32, (Vec<u32>, u32)>> {
    let conn = db.lock().await;
    let mut stmt =
        conn.prepare("SELECT avatar_id, clothes, skin_color FROM avatar_clothes WHERE uid = ?1")?;
    let rows = stmt.query_map(params![uid as i64], |r| {
        let avatar: i64 = r.get(0)?;
        let c: String = r.get(1)?;
        let skin: i64 = r.get(2)?;
        Ok((avatar as u32, (parse_u32_list(&c), skin as u32)))
    })?;
    let mut map = HashMap::new();
    for row in rows {
        let (k, v) = row?;
        map.insert(k, v);
    }
    Ok(map)
}

pub async fn get_or_create_player(db: &Db, uid: u64) -> Result<PlayerProfile> {
    let conn = db.lock().await;
    if let Some(p) = conn
        .query_row(
            "SELECT id, nickname, level, exp, coins, diamonds, avatar_id, skin_color, clothes, banner_id, head_pic, unlocked_items, slots, shows, game_bag_show, emotes
             FROM players WHERE id = ?1",
            params![uid as i64],
            row_to_player,
        )
        .optional()?
    {
        let mut p = p;
        apply_avatar_override(&conn, &mut p);
        return Ok(p);
    }

    conn.execute(
        "INSERT INTO players (id, nickname, level, exp, coins, diamonds, avatar_id, skin_color, clothes, banner_id, head_pic, unlocked_items, slots, shows, game_bag_show, emotes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        params![
            uid as i64,
            "BermudaPlayer",
            30i64,
            15000i64,
            999999i64,
            99999i64,
            102000007i64,
            0i64,
            "[]",
            901000001i64,
            902000001i64,
            "[]",
            "[]",
            "[]",
            0i64,
            "[]"
        ],
    )?;

    Ok(PlayerProfile {
        uid,
        nickname: "BermudaPlayer".to_string(),
        level: 30,
        exp: 15000,
        coins: 999999,
        diamonds: 99999,
        avatar_id: 102000007,
        skin_color: 0,
        clothes: vec![],
        banner_id: 901000001,
        head_pic: 902000001,
        slots: vec![],
        shows: vec![],
        game_bag_show: 0,
        emotes: vec![],
    })
}

pub async fn update_player_nickname(db: &Db, uid: u64, nickname: &str) -> Result<()> {
    let _ = get_or_create_player(db, uid).await?;
    let conn = db.lock().await;
    conn.execute(
        "UPDATE players SET nickname = ?1 WHERE id = ?2",
        params![nickname, uid as i64],
    )?;
    Ok(())
}

pub async fn update_player_avatar(db: &Db, uid: u64, avatar_id: u32) -> Result<PlayerProfile> {
    let mut p = get_or_create_player(db, uid).await?;
    if avatar_id != 0 && avatar_id != p.avatar_id {
        let conn = db.lock().await;
        // Every avatar keeps its own outfit: load the saved one (or start naked/default).
        let (clothes, skin) = load_avatar_clothes(&conn, uid, avatar_id).unwrap_or((vec![], 0));
        let clothes_json = serde_json::to_string(&clothes).unwrap_or_else(|_| "[]".to_string());
        conn.execute(
            "UPDATE players SET avatar_id = ?1, clothes = ?2, skin_color = ?3 WHERE id = ?4",
            params![avatar_id as i64, clothes_json, skin as i64, uid as i64],
        )?;
        p.avatar_id = avatar_id;
        p.clothes = clothes;
        p.skin_color = skin;
    }
    Ok(p)
}

pub async fn update_player_clothes(
    db: &Db,
    uid: u64,
    avatar_id: u32,
    clothes: &[u32],
    skin_color: u32,
) -> Result<PlayerProfile> {
    let mut p = get_or_create_player(db, uid).await?;
    let new_avatar = if avatar_id != 0 { avatar_id } else { p.avatar_id };
    let clothes_json = serde_json::to_string(clothes).unwrap_or_else(|_| "[]".to_string());
    let conn = db.lock().await;
    conn.execute(
        "INSERT INTO avatar_clothes (uid, avatar_id, clothes, skin_color) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(uid, avatar_id) DO UPDATE SET clothes = excluded.clothes, skin_color = excluded.skin_color",
        params![uid as i64, new_avatar as i64, clothes_json, skin_color as i64],
    )?;
    conn.execute(
        "UPDATE players SET avatar_id = ?1, clothes = ?2, skin_color = ?3 WHERE id = ?4",
        params![new_avatar as i64, clothes_json, skin_color as i64, uid as i64],
    )?;
    p.avatar_id = new_avatar;
    p.clothes = clothes.to_vec();
    p.skin_color = skin_color;
    Ok(p)
}

/// Default characters + everything the client asked to unlock via `UnlockProfile`.
pub async fn get_unlocked_avatars(db: &Db, uid: u64) -> Result<Vec<u32>> {
    let conn = db.lock().await;
    let mut stmt = conn.prepare("SELECT avatar_id FROM unlocked_avatars WHERE uid = ?1")?;
    let rows = stmt.query_map(params![uid as i64], |r| Ok(r.get::<_, i64>(0)? as u32))?;
    let mut ids = default_unlocked_avatars();
    for row in rows {
        let id = row?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids.sort_unstable();
    Ok(ids)
}

pub async fn unlock_avatar(db: &Db, uid: u64, avatar_id: u32) -> Result<()> {
    let conn = db.lock().await;
    conn.execute(
        "INSERT OR IGNORE INTO unlocked_avatars (uid, avatar_id) VALUES (?1, ?2)",
        params![uid as i64, avatar_id as i64],
    )?;
    Ok(())
}

pub async fn update_player_banner(db: &Db, uid: u64, banner_id: u32) -> Result<()> {
    let _ = get_or_create_player(db, uid).await?;
    let conn = db.lock().await;
    conn.execute(
        "UPDATE players SET banner_id = ?1 WHERE id = ?2",
        params![banner_id as i64, uid as i64],
    )?;
    Ok(())
}

pub async fn update_player_head_pic(db: &Db, uid: u64, head_pic: u32) -> Result<()> {
    let _ = get_or_create_player(db, uid).await?;
    let conn = db.lock().await;
    conn.execute(
        "UPDATE players SET head_pic = ?1 WHERE id = ?2",
        params![head_pic as i64, uid as i64],
    )?;
    Ok(())
}

pub async fn update_player_slots(db: &Db, uid: u64, slots: &[u32]) -> Result<()> {
    let _ = get_or_create_player(db, uid).await?;
    let json_str = serde_json::to_string(slots).unwrap_or_else(|_| "[]".to_string());
    let conn = db.lock().await;
    conn.execute(
        "UPDATE players SET slots = ?1 WHERE id = ?2",
        params![json_str, uid as i64],
    )?;
    Ok(())
}

pub async fn update_player_shows(db: &Db, uid: u64, shows: &[u32]) -> Result<()> {
    let _ = get_or_create_player(db, uid).await?;
    let json_str = serde_json::to_string(shows).unwrap_or_else(|_| "[]".to_string());
    let conn = db.lock().await;
    conn.execute(
        "UPDATE players SET shows = ?1 WHERE id = ?2",
        params![json_str, uid as i64],
    )?;
    Ok(())
}

pub async fn update_player_game_bag_show(db: &Db, uid: u64, game_bag_id: u32) -> Result<()> {
    let _ = get_or_create_player(db, uid).await?;
    let conn = db.lock().await;
    conn.execute(
        "UPDATE players SET game_bag_show = ?1 WHERE id = ?2",
        params![game_bag_id as i64, uid as i64],
    )?;
    Ok(())
}

pub async fn update_player_emote(db: &Db, uid: u64, slot_id: u32, emote_id: u32) -> Result<()> {
    let mut p = get_or_create_player(db, uid).await?;
    p.emotes.retain(|(s, _)| *s != slot_id);
    if emote_id != 0 {
        p.emotes.push((slot_id, emote_id));
    }
    p.emotes.sort_by_key(|(s, _)| *s);
    let json_str = serde_json::to_string(&p.emotes).unwrap_or_else(|_| "[]".to_string());
    let conn = db.lock().await;
    conn.execute(
        "UPDATE players SET emotes = ?1 WHERE id = ?2",
        params![json_str, uid as i64],
    )?;
    Ok(())
}

fn make_hex_token(seed: u64, salt: &str, len: usize) -> String {
    let mut out = String::with_capacity(len);
    let mut h: u64 = seed ^ 0xcbf29ce484222325;
    for b in salt.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    while out.len() < len {
        h = h.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        out.push_str(&format!("{:016x}", h));
    }
    out.truncate(len);
    out
}

pub async fn register_guest(db: &Db, password: &str) -> Result<GuestAccount> {
    let conn = db.lock().await;
    if let Some(existing) = conn
        .query_row(
            "SELECT uid, password, open_id, access_token, refresh_token FROM guests WHERE password = ?1",
            params![password],
            |r| {
                Ok(GuestAccount {
                    uid: r.get::<_, i64>(0)? as u64,
                    password: r.get(1)?,
                    open_id: r.get(2)?,
                    access_token: r.get(3)?,
                    refresh_token: r.get(4)?,
                })
            },
        )
        .optional()?
    {
        return Ok(existing);
    }

    let next_uid: u64 = conn
        .query_row(
            "SELECT COALESCE(MAX(uid), 100000000) + 1 FROM guests",
            [],
            |r| r.get::<_, i64>(0),
        )? as u64;

    let open_id = make_hex_token(next_uid, password, 32);
    let access_token = make_hex_token(next_uid ^ 0xA5A5, password, 64);
    let refresh_token = make_hex_token(next_uid ^ 0x5A5A, password, 64);

    conn.execute(
        "INSERT INTO guests (uid, password, open_id, access_token, refresh_token)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![next_uid as i64, password, open_id, access_token, refresh_token],
    )?;

    Ok(GuestAccount {
        uid: next_uid,
        password: password.to_string(),
        open_id,
        access_token,
        refresh_token,
    })
}

pub async fn grant_guest_token(
    db: &Db,
    uid: Option<u64>,
    password: Option<&str>,
) -> Result<GuestAccount> {
    let conn = db.lock().await;

    if let Some(u) = uid {
        if let Some(acc) = conn
            .query_row(
                "SELECT uid, password, open_id, access_token, refresh_token FROM guests WHERE uid = ?1",
                params![u as i64],
                |r| {
                    Ok(GuestAccount {
                        uid: r.get::<_, i64>(0)? as u64,
                        password: r.get(1)?,
                        open_id: r.get(2)?,
                        access_token: r.get(3)?,
                        refresh_token: r.get(4)?,
                    })
                },
            )
            .optional()?
        {
            return Ok(acc);
        }
    }

    if let Some(pw) = password {
        if let Some(acc) = conn
            .query_row(
                "SELECT uid, password, open_id, access_token, refresh_token FROM guests WHERE password = ?1",
                params![pw],
                |r| {
                    Ok(GuestAccount {
                        uid: r.get::<_, i64>(0)? as u64,
                        password: r.get(1)?,
                        open_id: r.get(2)?,
                        access_token: r.get(3)?,
                        refresh_token: r.get(4)?,
                    })
                },
            )
            .optional()?
        {
            return Ok(acc);
        }
    }

    drop(conn);
    let fallback_pw = password.unwrap_or("default-guest-password");
    register_guest(db, fallback_pw).await
}

pub async fn find_guest_by_open_id(db: &Db, open_id: &str) -> Result<Option<GuestAccount>> {
    if open_id.is_empty() {
        return Ok(None);
    }
    let conn = db.lock().await;
    conn.query_row(
        "SELECT uid, password, open_id, access_token, refresh_token FROM guests WHERE open_id = ?1",
        params![open_id],
        |r| {
            Ok(GuestAccount {
                uid: r.get::<_, i64>(0)? as u64,
                password: r.get(1)?,
                open_id: r.get(2)?,
                access_token: r.get(3)?,
                refresh_token: r.get(4)?,
            })
        },
    )
    .optional()
}

pub async fn find_guest_by_token(db: &Db, token: &str) -> Result<Option<GuestAccount>> {
    let conn = db.lock().await;
    if !token.is_empty() {
        if let Some(acc) = conn
            .query_row(
                "SELECT uid, password, open_id, access_token, refresh_token FROM guests WHERE access_token = ?1",
                params![token],
                |r| {
                    Ok(GuestAccount {
                        uid: r.get::<_, i64>(0)? as u64,
                        password: r.get(1)?,
                        open_id: r.get(2)?,
                        access_token: r.get(3)?,
                        refresh_token: r.get(4)?,
                    })
                },
            )
            .optional()?
        {
            return Ok(Some(acc));
        }
    }
    conn.query_row(
        "SELECT uid, password, open_id, access_token, refresh_token FROM guests ORDER BY uid DESC LIMIT 1",
        [],
        |r| {
            Ok(GuestAccount {
                uid: r.get::<_, i64>(0)? as u64,
                password: r.get(1)?,
                open_id: r.get(2)?,
                access_token: r.get(3)?,
                refresh_token: r.get(4)?,
            })
        },
    )
    .optional()
}
