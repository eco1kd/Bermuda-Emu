use axum::{
    body::Body,
    extract::{Query, State},
    http::{header::CONTENT_TYPE, HeaderMap, Request, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use bytes::Bytes;
use prost::Message;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::db::{self, Db};

const MAIN_KEY: [u8; 16] = *b"Yg&tc%DEuh6%Zc^8";
const MAIN_IV: [u8; 16] = *b"6oyZDr22E3ychjM%";
const DEFAULT_LOBBY_ADDR: &str = "192.168.240.1:9000";

pub fn router(db: Db) -> Router {
    Router::new()
        .route("/", post(root_post))
        .route("/auth", get(login))
        .route("/config", get(config))
        .route("/live/ver.php", get(live_ver))
        .route("/oauth/guest/register", post(oauth_guest_register))
        .route("/oauth/guest/token/grant", post(oauth_guest_token_grant))
        .route("/oauth/token/inspect", get(oauth_token_inspect))
        .route("/MajorLogin", post(major_login))
        .route("/MajorLogin/", post(major_login))
        .route("/majorlogin", post(major_login))
        .route("/majorlogin/", post(major_login))
        .route("/MajorRegister", post(major_register))
        .route("/MajorRegister/", post(major_register))
        .route("/majorregister", post(major_register))
        .route("/majorregister/", post(major_register))
        .route("/GetLoginData", post(get_login_data))
        .route("/GetLoginData/", post(get_login_data))
        .route("/getlogindata", post(get_login_data))
        .route("/getlogindata/", post(get_login_data))
        .route("/LoginGetDesc", post(login_get_desc))
        .route("/LoginGetDesc/", post(login_get_desc))
        .route("/logingetdesc", post(login_get_desc))
        .route("/logingetdesc/", post(login_get_desc))
        .route("/LoginGetProfile", post(login_get_profile))
        .route("/LoginGetProfile/", post(login_get_profile))
        .route("/SelectProfile", post(select_profile))
        .route("/SelectProfile/", post(select_profile))
        .route("/GetPlayerPersonalShow", post(get_player_personal_show))
        .route("/GetPlayerPersonalShow/", post(get_player_personal_show))
        .route("/LoginGetSplash", post(login_get_splash))
        .route("/LoginGetSplash/", post(login_get_splash))
        .route("/GetAttendance", post(get_attendance))
        .route("/GetAttendance/", post(get_attendance))
        .fallback(fallback)
        .with_state(db)
}

async fn login() -> Json<Value> {
    Json(json!({ "token": "dev-token", "player_id": 1 }))
}

async fn config() -> Json<Value> {
    Json(json!({
        "version": "1.0.0",
        "servers": [{ "host": "127.0.0.1", "port": 9000 }]
    }))
}

#[derive(Debug, Deserialize)]
pub struct VerParams {
    pub version: Option<String>,
    pub lang: Option<String>,
    pub device: Option<String>,
    pub channel: Option<String>,
    pub appstore: Option<String>,
    pub region: Option<String>,
}

// --- Protobuf schemas from protos/proto_api/Proto/MajorLogin.proto ---

#[derive(Clone, PartialEq, Message)]
pub struct MajorLoginRequest {
    #[prost(uint64, tag = "1")]
    pub account_id: u64,
    #[prost(string, tag = "2")]
    pub game_server_id: String,
    #[prost(string, tag = "3")]
    pub event_time: String,
    #[prost(string, tag = "4")]
    pub game_id: String,
    #[prost(uint32, tag = "5")]
    pub plat_id: u32,
    #[prost(uint32, tag = "6")]
    pub zone_area_id: u32,
    #[prost(string, tag = "7")]
    pub client_version: String,
    #[prost(string, tag = "8")]
    pub system_software: String,
    #[prost(string, tag = "9")]
    pub system_hardware: String,
    #[prost(string, tag = "19")]
    pub device_id: String,
    #[prost(string, tag = "20")]
    pub client_ip: String,
    #[prost(string, tag = "21")]
    pub language: String,
    #[prost(string, tag = "22")]
    pub open_id: String,
    #[prost(string, tag = "23")]
    pub open_id_type: String,
    #[prost(string, tag = "24")]
    pub device_type: String,
    #[prost(string, tag = "25")]
    pub device_model: String,
    #[prost(string, tag = "26")]
    pub region: String,
    #[prost(string, tag = "27")]
    pub ip_region: String,
    #[prost(string, tag = "29")]
    pub login_token: String,
    #[prost(uint32, tag = "30")]
    pub platform_sdk_id: u32,
    #[prost(string, tag = "99")]
    pub platform: String,
    #[prost(string, tag = "100")]
    pub main_active_platform: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct LoginQueueInfo {
    #[prost(bool, tag = "1")]
    pub allow: bool,
    #[prost(uint32, tag = "2")]
    pub queue_position: u32,
    #[prost(uint32, tag = "3")]
    pub need_wait_secs: u32,
    #[prost(bool, tag = "4")]
    pub queue_is_full: bool,
}

#[derive(Clone, PartialEq, Message)]
pub struct BlacklistInfoRes {
    #[prost(int32, tag = "1")]
    pub ban_reason: i32,
    #[prost(uint32, tag = "2")]
    pub expire_duration: u32,
    #[prost(uint32, tag = "3")]
    pub ban_time: u32,
}

#[derive(Clone, PartialEq, Message)]
pub struct MajorLoginResponse {
    #[prost(uint64, tag = "1")]
    pub account_id: u64,
    #[prost(string, tag = "2")]
    pub lock_region: String,
    #[prost(string, tag = "3")]
    pub noti_region: String,
    #[prost(string, tag = "4")]
    pub ip_region: String,
    #[prost(string, tag = "5")]
    pub agora_environment: String,
    #[prost(string, tag = "6")]
    pub new_active_region: String,
    #[prost(string, repeated, tag = "7")]
    pub recommend_regions: Vec<String>,
    #[prost(string, tag = "8")]
    pub token: String,
    #[prost(uint32, tag = "9")]
    pub ttl: u32,
    #[prost(string, tag = "10")]
    pub server_url: String,
    #[prost(uint32, tag = "11")]
    pub emulator_score: u32,
    #[prost(message, optional, tag = "12")]
    pub blacklist: Option<BlacklistInfoRes>,
    #[prost(message, optional, tag = "13")]
    pub queue_info: Option<LoginQueueInfo>,
    #[prost(string, tag = "14")]
    pub tp_url: String,
    #[prost(uint32, tag = "15")]
    pub app_server_id: u32,
    #[prost(int64, tag = "21")]
    pub timestamp: i64,
    #[prost(bytes = "vec", tag = "22")]
    pub key: Vec<u8>,
    #[prost(bytes = "vec", tag = "23")]
    pub iv: Vec<u8>,
}

// --- Protobuf schema from protos/proto_guest_api/ff_proto/register_req.proto ---

#[derive(Clone, PartialEq, Message)]
pub struct PlatformRegisterReq {
    #[prost(string, tag = "1")]
    pub nickname: String,
    #[prost(string, tag = "2")]
    pub access_token: String,
    #[prost(string, tag = "3")]
    pub open_id: String,
    #[prost(string, tag = "4")]
    pub region: String,
    #[prost(uint32, tag = "5")]
    pub avatar_id: u32,
    #[prost(uint32, tag = "6")]
    pub platform_type: u32,
    #[prost(uint32, tag = "7")]
    pub platform_sdk_id: u32,
    #[prost(int32, tag = "13")]
    pub using_version: i32,
    #[prost(bytes = "vec", tag = "14")]
    pub platform_register_info: Vec<u8>,
    #[prost(string, tag = "15")]
    pub language: String,
    #[prost(uint32, tag = "16")]
    pub unknown_16: u32,
    #[prost(uint32, tag = "17")]
    pub unknown_17: u32,
}

// --- Protobuf schema from protos/proto_tcpbot_ob54/Pb2/PorTs_pb2.py + 1.94.1 Assembly-CSharp.cs (proto.LoginRes) ---

#[derive(Clone, PartialEq, Message)]
pub struct EmptyMsg {}

#[derive(Clone, PartialEq, Message)]
pub struct AbTestChoice {
    #[prost(uint32, tag = "1")]
    pub r#type: u32,
    #[prost(uint32, tag = "2")]
    pub val: u32,
}

#[derive(Clone, PartialEq, Message)]
pub struct AbTestChoices {
    #[prost(message, repeated, tag = "1")]
    pub choices: Vec<AbTestChoice>,
}

#[derive(Clone, PartialEq, Message)]
pub struct GetLoginDataRes {
    #[prost(uint64, tag = "1")]
    pub account_id: u64,
    #[prost(uint32, tag = "2")]
    pub account_type: u32,
    #[prost(string, tag = "3")]
    pub region: String,
    #[prost(string, tag = "4")]
    pub nickname: String,
    #[prost(uint64, tag = "5")]
    pub create_at: u64,
    #[prost(uint32, tag = "6")]
    pub level: u32,
    #[prost(uint32, tag = "7")]
    pub exp: u32,
    #[prost(uint32, tag = "8")]
    pub chat_server: u32,
    #[prost(uint32, tag = "9")]
    pub coins: u32,
    #[prost(int32, tag = "10")]
    pub gems: i32,
    #[prost(string, tag = "14")]
    pub notification_channel: String,
    #[prost(uint64, tag = "20")]
    pub clan_id: u64,
    #[prost(uint64, tag = "21")]
    pub server_time: u64,
    #[prost(string, tag = "22")]
    pub noti_region: String,
    #[prost(string, tag = "32")]
    pub chat_addr: String,
    #[prost(bool, tag = "33")]
    pub show_rank: bool,
    #[prost(message, optional, tag = "34")]
    pub elite_pass_basic_info: Option<EmptyMsg>,
    #[prost(message, optional, tag = "35")]
    pub rank_info: Option<EmptyMsg>,
    #[prost(message, optional, tag = "48")]
    pub ab_test_choices: Option<AbTestChoices>,
    #[prost(string, tag = "55")]
    pub clan_channel_secret: String,
}

async fn live_ver(headers: HeaderMap, Query(p): Query<VerParams>) -> impl IntoResponse {
    let hdrs = format_headers(&headers);
    tracing::info!(
        "GET /live/ver.php version={:?} lang={:?} device={:?} channel={:?} appstore={:?} region={:?}",
        p.version, p.lang, p.device, p.channel, p.appstore, p.region
    );
    tracing::info!("  headers: [{}]", hdrs);

    let ver = p.version.as_deref().unwrap_or("1.94.1");
    let region = match p.region.as_deref() {
        Some(r) if !r.is_empty() && r != "DEFAULT" => r,
        _ => "RU",
    };

    #[derive(Serialize)]
    struct ServerEntry<'a> {
        name: &'a str,
        region: &'a str,
        url: &'a str,
        server_url: &'a str,
        host: &'a str,
        port: u16,
    }

    #[derive(Serialize)]
    struct VerConfig<'a> {
        code: i32,
        is_server_open: bool,
        is_firewall_open: bool,
        is_review_server: bool,
        latest_release_version: &'a str,
        remote_version: &'a str,
        remote_option_version: &'a str,
        server_url: &'a str,
        url: &'a str,
        ggp_url: &'a str,
        cdn_url: &'a str,
        backup_cdn_url: &'a str,
        abhotupdate_cdn_url: &'a str,
        abhotupdate_check: &'a str,
        img_cdn_url: &'a str,
        login_download_optionalpack: &'a str,
        need_track_hotupdate: bool,
        should_check_ab_load: bool,
        force_refresh_restype: &'a str,
        use_login_optional_download: bool,
        use_background_download: bool,
        use_background_download_lobby: bool,
        min_hint_size: u32,
        patch_url: &'a str,
        patch_version: &'a str,
        hotfix_url: &'a str,
        hotfix_version: &'a str,
        notice_url: &'a str,
        billboard_msg: &'a str,
        web_url: &'a str,
        max_store: &'a str,
        max_web: &'a str,
        gdpr_version: u32,
        client_ip: &'a str,
        country_code: &'a str,
        maintain_region: Vec<&'a str>,
        white_list: Vec<&'a str>,
        server_list: Vec<ServerEntry<'a>>,
    }

    let cfg = VerConfig {
        code: 0,
        is_server_open: true,
        is_firewall_open: false,
        is_review_server: false,
        latest_release_version: "OB37",
        remote_version: ver,
        remote_option_version: ver,
        server_url: "https://loginbp.ggblueshark.com/",
        url: "https://loginbp.ggblueshark.com/",
        ggp_url: "https://100067.connect.garena.com/",
        cdn_url: "https://client.freefiremobile.com/",
        backup_cdn_url: "https://client.freefiremobile.com/",
        abhotupdate_cdn_url: "https://client.freefiremobile.com/live/ABHotUpdates/",
        abhotupdate_check: "",
        img_cdn_url: "https://client.freefiremobile.com/",
        login_download_optionalpack: "",
        need_track_hotupdate: false,
        should_check_ab_load: false,
        force_refresh_restype: "",
        use_login_optional_download: false,
        use_background_download: false,
        use_background_download_lobby: false,
        min_hint_size: 1,
        patch_url: "https://client.freefiremobile.com/patch/",
        patch_version: ver,
        hotfix_url: "https://client.freefiremobile.com/hotfix/",
        hotfix_version: ver,
        notice_url: "",
        billboard_msg: "",
        web_url: "",
        max_store: "",
        max_web: "",
        gdpr_version: 0,
        client_ip: "127.0.0.1",
        country_code: region,
        maintain_region: vec![],
        white_list: vec![],
        server_list: vec![ServerEntry {
            name: "Bermuda Local",
            region,
            url: "https://loginbp.ggblueshark.com/",
            server_url: "https://loginbp.ggblueshark.com/",
            host: "127.0.0.1",
            port: 9000,
        }],
    };

    (
        StatusCode::OK,
        [(CONTENT_TYPE, "application/json; charset=utf-8")],
        serde_json::to_string(&cfg).unwrap_or_else(|_| "{}".to_string()),
    )
}

fn parse_form_urlencoded(body: &[u8]) -> HashMap<String, String> {
    let text = String::from_utf8_lossy(body);
    let mut map = HashMap::new();
    for pair in text.split('&') {
        if pair.is_empty() {
            continue;
        }
        let mut parts = pair.splitn(2, '=');
        let k = url_decode(parts.next().unwrap_or(""));
        let v = url_decode(parts.next().unwrap_or(""));
        map.insert(k, v);
    }
    map
}

fn url_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                    if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                        out.push(val);
                        i += 3;
                        continue;
                    }
                }
                out.push(b'%');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_700_000_000)
}

fn lobby_addr() -> String {
    std::env::var("LOBBY_ADDR").unwrap_or_else(|_| DEFAULT_LOBBY_ADDR.to_string())
}

async fn oauth_guest_register(State(db): State<Db>, req: Request<Body>) -> impl IntoResponse {
    let body = log_request("oauth/guest/register", req).await;
    let form = parse_form_urlencoded(&body);

    let password = form
        .get("password")
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| format!("guest-{}", now_unix_secs()));

    match db::register_guest(&db, &password).await {
        Ok(acc) => {
            tracing::info!(
                "oauth/guest/register saved guest uid={} open_id={}",
                acc.uid,
                acc.open_id
            );
            (
                StatusCode::OK,
                Json(json!({
                    "uid": acc.uid.to_string()
                })),
            )
        }
        Err(e) => {
            tracing::error!("oauth/guest/register db error: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "db_error" })),
            )
        }
    }
}

async fn oauth_guest_token_grant(State(db): State<Db>, req: Request<Body>) -> impl IntoResponse {
    let body = log_request("oauth/guest/token/grant", req).await;
    let form = parse_form_urlencoded(&body);

    let uid = form.get("uid").and_then(|s| s.parse::<u64>().ok());
    let password = form.get("password").map(|s| s.as_str());

    match db::grant_guest_token(&db, uid, password).await {
        Ok(acc) => {
            let expiry = now_unix_secs() + 86_400 * 30;
            tracing::info!(
                "oauth/guest/token/grant issued token for uid={} open_id={}",
                acc.uid,
                acc.open_id
            );
            (
                StatusCode::OK,
                Json(json!({
                    "uid": acc.uid,
                    "open_id": acc.open_id,
                    "access_token": acc.access_token,
                    "refresh_token": acc.refresh_token,
                    "platform": 4,
                    "main_active_platform": 4,
                    "expiry_time": expiry,
                    "refresh_expiry_time": expiry,
                    "scope": ["all"]
                })),
            )
        }
        Err(e) => {
            tracing::error!("oauth/guest/token/grant db error: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "db_error" })),
            )
        }
    }
}

#[derive(Debug, Deserialize)]
struct TokenInspectParams {
    token: Option<String>,
}

async fn oauth_token_inspect(
    State(db): State<Db>,
    headers: HeaderMap,
    Query(p): Query<TokenInspectParams>,
) -> impl IntoResponse {
    let token = p.token.as_deref().unwrap_or("");
    tracing::info!("GET /oauth/token/inspect token={:?}", token);
    tracing::info!("  headers: [{}]", format_headers(&headers));

    let expiry = now_unix_secs() + 86_400 * 30;
    match db::find_guest_by_token(&db, token).await {
        Ok(Some(acc)) => (
            StatusCode::OK,
            Json(json!({
                "open_id": acc.open_id,
                "uid": acc.uid,
                "platform": 4,
                "main_active_platform": 4,
                "expiry_time": expiry,
                "scope": ["all"],
                "app_id": 100067
            })),
        ),
        _ => (
            StatusCode::OK,
            Json(json!({
                "open_id": "00000000000000000000000000000001",
                "uid": 100000001u64,
                "platform": 4,
                "main_active_platform": 4,
                "expiry_time": expiry,
                "scope": ["all"],
                "app_id": 100067
            })),
        ),
    }
}

async fn root_post(State(db): State<Db>, req: Request<Body>) -> impl IntoResponse {
    let x_ga = req
        .headers()
        .get("x-ga")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let auth = req
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_string();

    let has_bearer_token = auth
        .strip_prefix("Bearer")
        .map(|rest| !rest.trim().is_empty())
        .unwrap_or(false);

    if has_bearer_token {
        tracing::info!(
            "POST / dispatched to GetLoginData (x-ga={:?}, has_bearer=true)",
            x_ga
        );
        get_login_data(State(db), req).await.into_response()
    } else {
        tracing::info!(
            "POST / dispatched to MajorLogin (x-ga={:?}, has_bearer=false)",
            x_ga
        );
        major_login(State(db), req).await.into_response()
    }
}

async fn major_login(State(db): State<Db>, req: Request<Body>) -> impl IntoResponse {
    let body = log_request("MajorLogin", req).await;

    let decoded = decode_encrypted_or_raw::<MajorLoginRequest>(&body);
    let (account_id, region, open_id, client_version) = match &decoded {
        Ok((msg, encrypted)) => {
            tracing::info!(
                "MajorLogin decoded (aes={}): account_id={} open_id={:?} open_id_type={:?} client_version={:?} region={:?} language={:?} platform={:?} device_model={:?}",
                encrypted,
                msg.account_id,
                msg.open_id,
                msg.open_id_type,
                msg.client_version,
                msg.region,
                msg.language,
                msg.platform,
                msg.device_model,
            );
            let uid = if msg.account_id != 0 {
                msg.account_id
            } else if let Ok(Some(g)) = db::find_guest_by_open_id(&db, &msg.open_id).await {
                g.uid
            } else {
                100000001
            };
            let reg = if !msg.region.is_empty() {
                msg.region.clone()
            } else {
                "RU".to_string()
            };
            let ver = if !msg.client_version.is_empty() {
                msg.client_version.clone()
            } else {
                "1.94.1".to_string()
            };
            (uid, reg, msg.open_id.clone(), ver)
        }
        Err(e) => {
            tracing::warn!("MajorLogin protobuf decode failed: {}", e);
            (100000001, "RU".to_string(), String::new(), "1.94.1".to_string())
        }
    };

    let resp = build_login_response(account_id, &region, &open_id, &client_version);
    let encoded = resp.encode_to_vec();
    tracing::info!(
        "MajorLogin responding with {} bytes (raw protobuf, account_id={}, region={}, server_url={})",
        encoded.len(),
        resp.account_id,
        resp.lock_region,
        resp.server_url
    );

    (
        StatusCode::OK,
        [(CONTENT_TYPE, "application/octet-stream")],
        encoded,
    )
}

async fn get_login_data(State(db): State<Db>, req: Request<Body>) -> impl IntoResponse {
    let body = log_request("GetLoginData", req).await;

    let decoded = decode_encrypted_or_raw::<MajorLoginRequest>(&body);
    let (account_uid, region, account_name) = match &decoded {
        Ok((msg, encrypted)) => {
            tracing::info!(
                "GetLoginData decoded (aes={}): account_id={} open_id={:?} region={:?}",
                encrypted,
                msg.account_id,
                msg.open_id,
                msg.region,
            );
            let uid = if msg.account_id != 0 {
                msg.account_id
            } else if let Ok(Some(g)) = db::find_guest_by_open_id(&db, &msg.open_id).await {
                g.uid
            } else {
                100000001
            };
            let reg = if !msg.region.is_empty() {
                msg.region.clone()
            } else {
                "RU".to_string()
            };
            (uid, reg, "BermudaPlayer".to_string())
        }
        Err(e) => {
            tracing::warn!("GetLoginData protobuf decode failed: {}", e);
            (100000001, "RU".to_string(), "BermudaPlayer".to_string())
        }
    };

    let lobby = lobby_addr();
    let now = now_unix_secs();
    let resp = GetLoginDataRes {
        account_id: account_uid,
        account_type: 1,
        region: region.clone(),
        nickname: account_name,
        create_at: now.saturating_sub(86_400),
        level: 10,
        exp: 1000,
        chat_server: 1,
        coins: 10000,
        gems: 500,
        notification_channel: lobby.clone(),
        clan_id: 0,
        server_time: now,
        noti_region: region,
        chat_addr: lobby.clone(),
        show_rank: true,
        elite_pass_basic_info: Some(EmptyMsg {}),
        rank_info: Some(EmptyMsg {}),
        ab_test_choices: Some(AbTestChoices { choices: vec![] }),
        clan_channel_secret: String::new(),
    };
    let encoded = resp.encode_to_vec();
    tracing::info!(
        "GetLoginData responding with {} bytes (uid={}, lobby={}, server_time={})",
        encoded.len(),
        resp.account_id,
        lobby,
        resp.server_time
    );

    (
        StatusCode::OK,
        [(CONTENT_TYPE, "application/octet-stream")],
        encoded,
    )
}

async fn major_register(req: Request<Body>) -> impl IntoResponse {
    let body = log_request("MajorRegister", req).await;

    let decoded = decode_encrypted_or_raw::<PlatformRegisterReq>(&body);
    let region = match &decoded {
        Ok((msg, encrypted)) => {
            tracing::info!(
                "MajorRegister decoded (aes={}): nickname={:?} open_id={:?} region={:?} avatar_id={} platform_type={} platform_sdk_id={} using_version={} language={:?}",
                encrypted,
                msg.nickname,
                msg.open_id,
                msg.region,
                msg.avatar_id,
                msg.platform_type,
                msg.platform_sdk_id,
                msg.using_version,
                msg.language,
            );
            if !msg.region.is_empty() {
                msg.region.clone()
            } else if !msg.language.is_empty() && msg.language.len() <= 3 {
                msg.language.to_uppercase()
            } else {
                "RU".to_string()
            }
        }
        Err(e) => {
            tracing::warn!("MajorRegister protobuf decode failed: {}", e);
            "RU".to_string()
        }
    };

    let resp = build_login_response(100000001, &region, "", "1.94.1");
    let encoded = resp.encode_to_vec();
    tracing::info!(
        "MajorRegister responding with {} bytes (account_id={}, region={})",
        encoded.len(),
        resp.account_id,
        resp.lock_region
    );

    (
        StatusCode::OK,
        [(CONTENT_TYPE, "application/octet-stream")],
        encoded,
    )
}

fn base64url_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((input.len() * 4 + 2) / 3);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        }
    }
    out
}

fn build_jwt_token(account_id: u64, region: &str, open_id: &str, client_version: &str) -> String {
    let now = now_unix_secs();
    let header = r#"{"alg":"HS256","svr":"1","typ":"JWT"}"#;
    let payload = json!({
        "account_id": account_id,
        "nickname": "BermudaPlayer",
        "noti_region": region,
        "lock_region": region,
        "external_id": open_id,
        "external_type": 4,
        "plat_id": 1,
        "client_version": client_version,
        "emulator_score": 0,
        "is_emulator": false,
        "country_code": region,
        "external_uid": account_id,
        "reg_avatar": 102000007,
        "source": 0,
        "lock_region_time": now,
        "client_type": 2,
        "using_version": 1,
        "release_channel": "googleplay",
        "release_version": "OB37",
        "exp": now + 86_400 * 30
    });
    let h = base64url_encode(header.as_bytes());
    let p = base64url_encode(payload.to_string().as_bytes());
    let sig = base64url_encode(b"bermuda-emu-dev-signature-012345");
    format!("{}.{}.{}", h, p, sig)
}

fn build_login_response(
    account_id: u64,
    region: &str,
    open_id: &str,
    client_version: &str,
) -> MajorLoginResponse {
    let now = now_unix_secs() as i64;
    let token = build_jwt_token(account_id, region, open_id, client_version);
    MajorLoginResponse {
        account_id,
        lock_region: region.to_string(),
        noti_region: region.to_string(),
        ip_region: region.to_string(),
        agora_environment: String::new(),
        new_active_region: String::new(),
        recommend_regions: vec![],
        token,
        ttl: 86400,
        server_url: "https://clientbp.ggblueshark.com".to_string(),
        emulator_score: 0,
        blacklist: None,
        queue_info: None,
        tp_url: String::new(),
        app_server_id: 0,
        timestamp: now,
        key: MAIN_KEY.to_vec(),
        iv: MAIN_IV.to_vec(),
    }
}

fn encode_empty_submessages(tags: impl IntoIterator<Item = u32>) -> Vec<u8> {
    let mut encoded = Vec::new();
    for tag in tags {
        let key = (tag << 3) | 2;
        prost::encoding::encode_varint(key as u64, &mut encoded);
        encoded.push(0);
    }
    encoded
}

async fn login_get_desc(req: Request<Body>) -> impl IntoResponse {
    log_request("LoginGetDesc", req).await;

    // proto.LoginDescRes: sub-messages on 1..=31 and 37..=58 (skip 32..=36 for int64 weapon_skin_system_time).
    // DiamondCostRes (#22, uint32 field 1) sits at tag 25 or 26 (must stay empty 0 bytes).
    // cs_ranking_res (#24, CSRankingSeasonInfoDesc field 1) sits at tag 27 or 28.
    let mut encoded = Vec::with_capacity(256);
    for tag in (1u32..=31).chain(37u32..=58) {
        let key = (tag << 3) | 2;
        prost::encoding::encode_varint(key as u64, &mut encoded);
        if tag == 5 || tag == 27 || tag == 28 {
            encoded.push(2); // length = 2 bytes
            encoded.push(0x0a); // field 1 (season_info), wire type 2
            encoded.push(0x00); // empty sub-message
        } else {
            encoded.push(0);
        }
    }
    tracing::info!("  -> LoginGetDesc OK ({} bytes)", encoded.len());

    (
        StatusCode::OK,
        [(CONTENT_TYPE, "application/octet-stream")],
        encoded,
    )
}

#[derive(Clone, PartialEq, Message)]
pub struct AvatarProfileMsg {
    #[prost(uint32, tag = "1")]
    pub avatar_id: u32,
    #[prost(uint32, tag = "2")]
    pub unlocked_level: u32,
    #[prost(uint32, tag = "3")]
    pub skin_color: u32,
    #[prost(bool, tag = "6")]
    pub is_selected: bool,
}

#[derive(Clone, PartialEq, Message)]
pub struct CsGetProfileListRes {
    #[prost(message, repeated, tag = "1")]
    pub profiles: Vec<AvatarProfileMsg>,
}

#[derive(Clone, PartialEq, Message)]
pub struct CsGetSkillListRes {
    #[prost(uint64, tag = "1")]
    pub account_id: u64,
    #[prost(uint32, repeated, tag = "2")]
    pub skills: Vec<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct LoginProfileResMsg {
    #[prost(message, optional, tag = "1")]
    pub profile_res: Option<CsGetProfileListRes>,
    #[prost(message, optional, tag = "2")]
    pub skill_res: Option<CsGetSkillListRes>,
    #[prost(message, optional, tag = "3")]
    pub pet_info: Option<EmptyMsg>,
}

#[derive(Clone, PartialEq, Message)]
pub struct CsSelectProfileRes {
    #[prost(message, optional, tag = "1")]
    pub profile: Option<AvatarProfileMsg>,
}

#[derive(Clone, PartialEq, Message)]
pub struct AccountInfoBasicMsg {
    #[prost(uint64, tag = "1")]
    pub account_id: u64,
    #[prost(uint32, tag = "2")]
    pub account_type: u32,
    #[prost(string, tag = "3")]
    pub nickname: String,
    #[prost(string, tag = "5")]
    pub region: String,
    #[prost(uint32, tag = "6")]
    pub level: u32,
    #[prost(uint32, tag = "7")]
    pub exp: u32,
}

#[derive(Clone, PartialEq, Message)]
pub struct PlayerPersonalShowRes {
    #[prost(message, optional, tag = "1")]
    pub basic_info: Option<AccountInfoBasicMsg>,
    #[prost(message, optional, tag = "2")]
    pub profile_info: Option<AvatarProfileMsg>,
    #[prost(message, optional, tag = "6")]
    pub clan_basic_info: Option<EmptyMsg>,
    #[prost(message, optional, tag = "8")]
    pub pet_info: Option<EmptyMsg>,
    #[prost(message, optional, tag = "9")]
    pub social_info: Option<EmptyMsg>,
    #[prost(message, optional, tag = "10")]
    pub diamond_cost_res: Option<EmptyMsg>,
    #[prost(message, optional, tag = "11")]
    pub credit_score_info: Option<EmptyMsg>,
}

fn default_avatar_profile() -> AvatarProfileMsg {
    AvatarProfileMsg {
        avatar_id: 102000007,
        unlocked_level: 1,
        skin_color: 0,
        is_selected: true,
    }
}

async fn login_get_profile(req: Request<Body>) -> impl IntoResponse {
    log_request("LoginGetProfile", req).await;

    let resp = LoginProfileResMsg {
        profile_res: Some(CsGetProfileListRes {
            profiles: vec![default_avatar_profile()],
        }),
        skill_res: Some(CsGetSkillListRes {
            account_id: 100000001,
            skills: vec![],
        }),
        pet_info: Some(EmptyMsg {}),
    };
    let encoded = resp.encode_to_vec();
    tracing::info!("  -> LoginGetProfile OK ({} bytes)", encoded.len());

    (
        StatusCode::OK,
        [(CONTENT_TYPE, "application/octet-stream")],
        encoded,
    )
}

async fn select_profile(req: Request<Body>) -> impl IntoResponse {
    log_request("SelectProfile", req).await;

    let resp = CsSelectProfileRes {
        profile: Some(default_avatar_profile()),
    };
    let encoded = resp.encode_to_vec();
    tracing::info!("  -> SelectProfile OK ({} bytes)", encoded.len());

    (
        StatusCode::OK,
        [(CONTENT_TYPE, "application/octet-stream")],
        encoded,
    )
}

async fn get_player_personal_show(req: Request<Body>) -> impl IntoResponse {
    log_request("GetPlayerPersonalShow", req).await;

    let resp = PlayerPersonalShowRes {
        basic_info: Some(AccountInfoBasicMsg {
            account_id: 100000001,
            account_type: 1,
            nickname: "BermudaPlayer".to_string(),
            region: "RU".to_string(),
            level: 10,
            exp: 1000,
        }),
        profile_info: Some(default_avatar_profile()),
        clan_basic_info: Some(EmptyMsg {}),
        pet_info: Some(EmptyMsg {}),
        social_info: Some(EmptyMsg {}),
        diamond_cost_res: Some(EmptyMsg {}),
        credit_score_info: Some(EmptyMsg {}),
    };
    let encoded = resp.encode_to_vec();
    tracing::info!("  -> GetPlayerPersonalShow OK ({} bytes)", encoded.len());

    (
        StatusCode::OK,
        [(CONTENT_TYPE, "application/octet-stream")],
        encoded,
    )
}

async fn login_get_splash(req: Request<Body>) -> impl IntoResponse {
    log_request("LoginGetSplash", req).await;

    // proto.LoginSplashRes: 1=accouncement_res, 2=splash_res, 3=activity_info_res
    let encoded = encode_empty_submessages(1u32..=3);
    tracing::info!("  -> LoginGetSplash OK ({} bytes)", encoded.len());

    (
        StatusCode::OK,
        [(CONTENT_TYPE, "application/octet-stream")],
        encoded,
    )
}

async fn get_attendance(req: Request<Body>) -> impl IntoResponse {
    log_request("GetAttendance", req).await;

    // proto.GetAttendanceRes: 1..=5 sub-messages
    let encoded = encode_empty_submessages(1u32..=5);
    tracing::info!("  -> GetAttendance OK ({} bytes)", encoded.len());

    (
        StatusCode::OK,
        [(CONTENT_TYPE, "application/octet-stream")],
        encoded,
    )
}

async fn fallback(req: Request<Body>) -> impl IntoResponse {
    let is_proto = req.headers().contains_key("x-ga");
    log_request("fallback", req).await;
    if is_proto {
        (
            StatusCode::OK,
            [(CONTENT_TYPE, "application/octet-stream")],
            Vec::<u8>::new(),
        )
            .into_response()
    } else {
        (StatusCode::OK, Json(json!({}))).into_response()
    }
}

fn format_headers(headers: &HeaderMap) -> String {
    headers
        .iter()
        .map(|(k, v)| format!("{}={}", k, v.to_str().unwrap_or("<bin>")))
        .collect::<Vec<_>>()
        .join(", ")
}

async fn log_request(tag: &str, req: Request<Body>) -> Bytes {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let query = req.uri().query().unwrap_or("").to_string();

    let body = axum::body::to_bytes(req.into_body(), usize::MAX)
        .await
        .unwrap_or_default();

    let q = if query.is_empty() {
        String::new()
    } else {
        format!("?{}", query)
    };

    tracing::info!("[{}] {} {}{} ({} bytes)", tag, method, path, q, body.len());

    body
}

fn decode_encrypted_or_raw<T: Message + Default>(data: &[u8]) -> Result<(T, bool), String> {
    if data.is_empty() {
        return Ok((T::default(), false));
    }
    if let Some(plain) = aes128_cbc_decrypt_pkcs7(&MAIN_KEY, &MAIN_IV, data) {
        return T::decode(plain.as_slice())
            .map(|msg| (msg, true))
            .map_err(|e| format!("protobuf decode after AES-128-CBC failed: {}", e));
    }
    tracing::warn!(
        "  aes128-cbc decrypt/unpad failed (len={}), trying raw protobuf",
        data.len()
    );
    T::decode(data)
        .map(|msg| (msg, false))
        .map_err(|e| format!("raw protobuf decode failed: {}", e))
}

// --- Minimal pure-Rust AES-128-CBC (FIPS 197) for decrypting client protobuf payloads ---

const SBOX: [u8; 256] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
];

const INV_SBOX: [u8; 256] = [
    0x52, 0x09, 0x6a, 0xd5, 0x30, 0x36, 0xa5, 0x38, 0xbf, 0x40, 0xa3, 0x9e, 0x81, 0xf3, 0xd7, 0xfb,
    0x7c, 0xe3, 0x39, 0x82, 0x9b, 0x2f, 0xff, 0x87, 0x34, 0x8e, 0x43, 0x44, 0xc4, 0xde, 0xe9, 0xcb,
    0x54, 0x7b, 0x94, 0x32, 0xa6, 0xc2, 0x23, 0x3d, 0xee, 0x4c, 0x95, 0x0b, 0x42, 0xfa, 0xc3, 0x4e,
    0x08, 0x2e, 0xa1, 0x66, 0x28, 0xd9, 0x24, 0xb2, 0x76, 0x5b, 0xa2, 0x49, 0x6d, 0x8b, 0xd1, 0x25,
    0x72, 0xf8, 0xf6, 0x64, 0x86, 0x68, 0x98, 0x16, 0xd4, 0xa4, 0x5c, 0xcc, 0x5d, 0x65, 0xb6, 0x92,
    0x6c, 0x70, 0x48, 0x50, 0xfd, 0xed, 0xb9, 0xda, 0x5e, 0x15, 0x46, 0x57, 0xa7, 0x8d, 0x9d, 0x84,
    0x90, 0xd8, 0xab, 0x00, 0x8c, 0xbc, 0xd3, 0x0a, 0xf7, 0xe4, 0x58, 0x05, 0xb8, 0xb3, 0x45, 0x06,
    0xd0, 0x2c, 0x1e, 0x8f, 0xca, 0x3f, 0x0f, 0x02, 0xc1, 0xaf, 0xbd, 0x03, 0x01, 0x13, 0x8a, 0x6b,
    0x3a, 0x91, 0x11, 0x41, 0x4f, 0x67, 0xdc, 0xea, 0x97, 0xf2, 0xcf, 0xce, 0xf0, 0xb4, 0xe6, 0x73,
    0x96, 0xac, 0x74, 0x22, 0xe7, 0xad, 0x35, 0x85, 0xe2, 0xf9, 0x37, 0xe8, 0x1c, 0x75, 0xdf, 0x6e,
    0x47, 0xf1, 0x1a, 0x71, 0x1d, 0x29, 0xc5, 0x89, 0x6f, 0xb7, 0x62, 0x0e, 0xaa, 0x18, 0xbe, 0x1b,
    0xfc, 0x56, 0x3e, 0x4b, 0xc6, 0xd2, 0x79, 0x20, 0x9a, 0xdb, 0xc0, 0xfe, 0x78, 0xcd, 0x5a, 0xf4,
    0x1f, 0xdd, 0xa8, 0x33, 0x88, 0x07, 0xc7, 0x31, 0xb1, 0x12, 0x10, 0x59, 0x27, 0x80, 0xec, 0x5f,
    0x60, 0x51, 0x7f, 0xa9, 0x19, 0xb5, 0x4a, 0x0d, 0x2d, 0xe5, 0x7a, 0x9f, 0x93, 0xc9, 0x9c, 0xef,
    0xa0, 0xe0, 0x3b, 0x4d, 0xae, 0x2a, 0xf5, 0xb0, 0xc8, 0xeb, 0xbb, 0x3c, 0x83, 0x53, 0x99, 0x61,
    0x17, 0x2b, 0x04, 0x7e, 0xba, 0x77, 0xd6, 0x26, 0xe1, 0x69, 0x14, 0x63, 0x55, 0x21, 0x0c, 0x7d,
];

const RCON: [u8; 10] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36];

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if b & 1 != 0 {
            p ^= a;
        }
        let hi = a & 0x80;
        a <<= 1;
        if hi != 0 {
            a ^= 0x1b;
        }
        b >>= 1;
    }
    p
}

fn aes128_expand_key(key: &[u8; 16]) -> [[u8; 16]; 11] {
    let mut rk = [[0u8; 16]; 11];
    rk[0] = *key;
    for r in 1..=10 {
        let prev = rk[r - 1];
        let mut cur = [0u8; 16];
        cur[0] = prev[0] ^ SBOX[prev[13] as usize] ^ RCON[r - 1];
        cur[1] = prev[1] ^ SBOX[prev[14] as usize];
        cur[2] = prev[2] ^ SBOX[prev[15] as usize];
        cur[3] = prev[3] ^ SBOX[prev[12] as usize];
        for i in 4..16 {
            cur[i] = prev[i] ^ cur[i - 4];
        }
        rk[r] = cur;
    }
    rk
}

fn aes128_decrypt_block(rk: &[[u8; 16]; 11], block: &[u8; 16]) -> [u8; 16] {
    let mut s = *block;
    for i in 0..16 {
        s[i] ^= rk[10][i];
    }
    for r in (1..10).rev() {
        // InvShiftRows
        let t = s;
        s[1] = t[13];
        s[5] = t[1];
        s[9] = t[5];
        s[13] = t[9];
        s[2] = t[10];
        s[6] = t[14];
        s[10] = t[2];
        s[14] = t[6];
        s[3] = t[7];
        s[7] = t[11];
        s[11] = t[15];
        s[15] = t[3];
        // InvSubBytes
        for b in &mut s {
            *b = INV_SBOX[*b as usize];
        }
        // AddRoundKey
        for i in 0..16 {
            s[i] ^= rk[r][i];
        }
        // InvMixColumns
        for c in 0..4 {
            let i = c * 4;
            let (s0, s1, s2, s3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
            s[i] = gf_mul(s0, 14) ^ gf_mul(s1, 11) ^ gf_mul(s2, 13) ^ gf_mul(s3, 9);
            s[i + 1] = gf_mul(s0, 9) ^ gf_mul(s1, 14) ^ gf_mul(s2, 11) ^ gf_mul(s3, 13);
            s[i + 2] = gf_mul(s0, 13) ^ gf_mul(s1, 9) ^ gf_mul(s2, 14) ^ gf_mul(s3, 11);
            s[i + 3] = gf_mul(s0, 11) ^ gf_mul(s1, 13) ^ gf_mul(s2, 9) ^ gf_mul(s3, 14);
        }
    }
    // Final round
    let t = s;
    s[1] = t[13];
    s[5] = t[1];
    s[9] = t[5];
    s[13] = t[9];
    s[2] = t[10];
    s[6] = t[14];
    s[10] = t[2];
    s[14] = t[6];
    s[3] = t[7];
    s[7] = t[11];
    s[11] = t[15];
    s[15] = t[3];
    for b in &mut s {
        *b = INV_SBOX[*b as usize];
    }
    for i in 0..16 {
        s[i] ^= rk[0][i];
    }
    s
}

fn aes128_cbc_decrypt_pkcs7(key: &[u8; 16], iv: &[u8; 16], data: &[u8]) -> Option<Vec<u8>> {
    if data.is_empty() || data.len() % 16 != 0 {
        return None;
    }
    let rk = aes128_expand_key(key);
    let mut out = Vec::with_capacity(data.len());
    let mut prev = *iv;
    for chunk in data.chunks_exact(16) {
        let block: [u8; 16] = chunk.try_into().ok()?;
        let mut dec = aes128_decrypt_block(&rk, &block);
        for i in 0..16 {
            dec[i] ^= prev[i];
        }
        out.extend_from_slice(&dec);
        prev = block;
    }
    let pad = *out.last()? as usize;
    if pad == 0 || pad > 16 || pad > out.len() {
        return None;
    }
    if !out[out.len() - pad..].iter().all(|&b| b as usize == pad) {
        return None;
    }
    out.truncate(out.len() - pad);
    Some(out)
}

#[allow(dead_code)]
fn aes128_encrypt_block(rk: &[[u8; 16]; 11], block: &[u8; 16]) -> [u8; 16] {
    let mut s = *block;
    for i in 0..16 {
        s[i] ^= rk[0][i];
    }
    for r in 1..10 {
        for b in &mut s {
            *b = SBOX[*b as usize];
        }
        let t = s;
        s[1] = t[5];
        s[5] = t[9];
        s[9] = t[13];
        s[13] = t[1];
        s[2] = t[10];
        s[6] = t[14];
        s[10] = t[2];
        s[14] = t[6];
        s[3] = t[15];
        s[7] = t[3];
        s[11] = t[7];
        s[15] = t[11];
        for c in 0..4 {
            let i = c * 4;
            let (s0, s1, s2, s3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
            s[i] = gf_mul(s0, 2) ^ gf_mul(s1, 3) ^ s2 ^ s3;
            s[i + 1] = s0 ^ gf_mul(s1, 2) ^ gf_mul(s2, 3) ^ s3;
            s[i + 2] = s0 ^ s1 ^ gf_mul(s2, 2) ^ gf_mul(s3, 3);
            s[i + 3] = gf_mul(s0, 3) ^ s1 ^ s2 ^ gf_mul(s3, 2);
        }
        for i in 0..16 {
            s[i] ^= rk[r][i];
        }
    }
    for b in &mut s {
        *b = SBOX[*b as usize];
    }
    let t = s;
    s[1] = t[5];
    s[5] = t[9];
    s[9] = t[13];
    s[13] = t[1];
    s[2] = t[10];
    s[6] = t[14];
    s[10] = t[2];
    s[14] = t[6];
    s[3] = t[15];
    s[7] = t[3];
    s[11] = t[7];
    s[15] = t[11];
    for i in 0..16 {
        s[i] ^= rk[10][i];
    }
    s
}

#[allow(dead_code)]
fn aes128_cbc_encrypt_pkcs7(key: &[u8; 16], iv: &[u8; 16], data: &[u8]) -> Vec<u8> {
    let rk = aes128_expand_key(key);
    let pad = 16 - (data.len() % 16);
    let mut padded = Vec::with_capacity(data.len() + pad);
    padded.extend_from_slice(data);
    padded.resize(data.len() + pad, pad as u8);

    let mut out = Vec::with_capacity(padded.len());
    let mut prev = *iv;
    for chunk in padded.chunks_exact(16) {
        let mut block = [0u8; 16];
        for i in 0..16 {
            block[i] = chunk[i] ^ prev[i];
        }
        let enc = aes128_encrypt_block(&rk, &block);
        out.extend_from_slice(&enc);
        prev = enc;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aes128_cbc_matches_openssl() {
        let ct: [u8; 32] = [
            0x1a, 0xaa, 0x4e, 0x67, 0x97, 0x5c, 0xf4, 0x0f,
            0x3b, 0x9a, 0x76, 0x63, 0x37, 0x71, 0x9d, 0xa2,
            0x0f, 0x47, 0xa6, 0x98, 0xd9, 0x09, 0xd2, 0xca,
            0x90, 0xfc, 0x8f, 0x5e, 0xd8, 0xe2, 0x0c, 0x34,
        ];
        let enc = aes128_cbc_encrypt_pkcs7(&MAIN_KEY, &MAIN_IV, b"hello world 1234");
        assert_eq!(enc.as_slice(), &ct);
        let pt = aes128_cbc_decrypt_pkcs7(&MAIN_KEY, &MAIN_IV, &ct).expect("decrypt");
        assert_eq!(pt, b"hello world 1234");
    }
}
