use rusqlite::{params, Connection, OptionalExtension, Result};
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

pub fn init(path: &str) -> Result<Db> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS players (
            id INTEGER PRIMARY KEY,
            nickname TEXT NOT NULL,
            level INTEGER NOT NULL DEFAULT 1,
            diamonds INTEGER NOT NULL DEFAULT 0,
            unlocked_items TEXT NOT NULL DEFAULT '[]'
        );
        CREATE TABLE IF NOT EXISTS guests (
            uid INTEGER PRIMARY KEY,
            password TEXT NOT NULL UNIQUE,
            open_id TEXT NOT NULL,
            access_token TEXT NOT NULL,
            refresh_token TEXT NOT NULL
        );",
    )?;

    let count: i64 = conn.query_row("SELECT COUNT(*) FROM players", [], |r| r.get(0))?;
    if count == 0 {
        conn.execute(
            "INSERT INTO players (id, nickname, level, diamonds, unlocked_items)
             VALUES (1, 'TestPlayer', 10, 500, '[\"sword\",\"shield\"]')",
            [],
        )?;
        tracing::info!("created test profile id=1");
    }

    Ok(Arc::new(Mutex::new(conn)))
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
