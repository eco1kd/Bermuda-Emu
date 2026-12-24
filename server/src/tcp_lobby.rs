use bytes::{Buf, BytesMut};
use prost::Message;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::bots::{self, MatchRegistry};
use crate::db::{self, Db};
use crate::http_auth::{aes128_cbc_decrypt_pkcs7, MAIN_IV, MAIN_KEY};

const PROTO_INIT: u8 = 1;
const PROTO_HEARTBEAT: u8 = 2;
const PROTO_MATCHMAKING: u8 = 3;

const MM_START: u32 = 1;
const MM_CANCEL: u32 = 2;
const MM_GROUPSTART: u32 = 3;
const MM_GROUPCANCEL: u32 = 4;
const MM_SUSS_NTF: u32 = 5;
const MM_GAMEOPENINGINFO: u32 = 7;
const MM_START_NTF: u32 = 11;
const MM_STOP_NTF: u32 = 14;

const DEFAULT_GAME_SERVER_ADDR: &str = "192.168.240.1:9100";

#[derive(Clone, PartialEq, Message)]
struct ProtoReq {
    #[prost(uint32, tag = "1")]
    cmd: u32,
    #[prost(bytes = "vec", tag = "2")]
    data: Vec<u8>,
}

#[derive(Clone, PartialEq, Message)]
struct MessageNotify {
    #[prost(uint64, tag = "1")]
    account_id: u64,
    #[prost(uint32, tag = "2")]
    protocol: u32,
    #[prost(uint32, tag = "3")]
    ret: u32,
    #[prost(uint32, tag = "4")]
    cmd: u32,
    #[prost(bytes = "vec", tag = "5")]
    content: Vec<u8>,
}

#[derive(Clone, PartialEq, Message)]
struct MatchmakingStartReq {
    #[prost(uint32, repeated, tag = "1")]
    map_ids: Vec<u32>,
    #[prost(uint32, tag = "2")]
    game_mode: u32,
    #[prost(uint32, tag = "3")]
    difficulty: u32,
    #[prost(uint32, tag = "6")]
    match_mode: u32,
}

#[derive(Clone, PartialEq, Message)]
struct MatchmakingSussNtf {
    #[prost(uint64, tag = "1")]
    match_id: u64,
    #[prost(string, tag = "2")]
    server_addr: String,
    #[prost(string, tag = "3")]
    secret: String,
    #[prost(string, tag = "4")]
    prepare_token: String,
    #[prost(uint32, tag = "5")]
    sleep_ms: u32,
    #[prost(uint32, tag = "6")]
    map_id: u32,
    #[prost(uint32, tag = "7")]
    game_mode: u32,
    #[prost(uint32, tag = "8")]
    match_mode: u32,
    #[prost(bool, tag = "9")]
    use_cache: bool,
}

#[derive(Clone, PartialEq, Message)]
struct EmptySubMsg {}

#[derive(Clone, PartialEq, Message)]
struct GameOpeningInfoDesc {
    #[prost(uint32, tag = "1")]
    map_id: u32,
    #[prost(string, tag = "2")]
    name: String,
    #[prost(string, tag = "3")]
    start_time: String,
    #[prost(string, tag = "4")]
    end_time: String,
    #[prost(uint32, tag = "6")]
    game_mode: u32,
    #[prost(uint32, tag = "7")]
    match_mode: u32,
}

#[derive(Clone, PartialEq, Message)]
struct GameOpeningInfoDescList {
    #[prost(message, repeated, tag = "1")]
    game_opening_infos: Vec<GameOpeningInfoDesc>,
}

#[derive(Clone, PartialEq, Message)]
struct GameOpeningInfoRes {
    #[prost(message, optional, tag = "1")]
    opening_info_list: Option<GameOpeningInfoDescList>,
    #[prost(int64, tag = "2")]
    timezone_offset_secs: i64,
    #[prost(message, optional, tag = "3")]
    game_mode_name_list: Option<EmptySubMsg>,
    #[prost(message, optional, tag = "4")]
    mode_level_limit_list: Option<EmptySubMsg>,
    #[prost(message, optional, tag = "5")]
    ranking_level_limit_list: Option<EmptySubMsg>,
    #[prost(message, optional, tag = "6")]
    game_mode_integrate_list: Option<EmptySubMsg>,
}

fn build_game_opening_info() -> GameOpeningInfoRes {
    GameOpeningInfoRes {
        opening_info_list: Some(GameOpeningInfoDescList {
            game_opening_infos: vec![GameOpeningInfoDesc {
                map_id: 1,
                name: "BERMUDA".to_string(),
                start_time: "2020-01-01 00:00:00".to_string(),
                end_time: "2035-12-31 23:59:59".to_string(),
                game_mode: 1,
                match_mode: 1,
            }],
        }),
        timezone_offset_secs: 0,
        game_mode_name_list: Some(EmptySubMsg {}),
        mode_level_limit_list: Some(EmptySubMsg {}),
        ranking_level_limit_list: Some(EmptySubMsg {}),
        game_mode_integrate_list: Some(EmptySubMsg {}),
    }
}

fn game_server_addr() -> String {
    std::env::var("BERMUDA_GAME_ADDR").unwrap_or_else(|_| DEFAULT_GAME_SERVER_ADDR.to_string())
}

/// Server -> Client TCP frame format (TCPMsgPacket.Unserialize):
/// 5-byte header: [cmd: u8][length: u32 BE] + raw unencrypted protobuf payload
fn build_server_frame(cmd: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(5 + payload.len());
    out.push(cmd);
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload);
    out
}

fn build_notify_frame(account_id: u64, protocol: u8, ret: u32, cmd: u32, content: Vec<u8>) -> Vec<u8> {
    let ntf = MessageNotify {
        account_id,
        protocol: protocol as u32,
        ret,
        cmd,
        content,
    };
    let encoded = ntf.encode_to_vec();
    build_server_frame(protocol, &encoded)
}

async fn launch_bermuda_match(
    socket: &mut tokio::net::TcpStream,
    db: &Db,
    matches: &MatchRegistry,
    account_id: u64,
    map_id: u32,
    game_mode: u32,
    match_mode: u32,
) -> std::io::Result<()> {
    // 1. Ack Proto_START (cmd=1, ret=0) so client sets IsMatchMaking=true
    let start_ack = build_notify_frame(account_id, PROTO_MATCHMAKING, 0, MM_START, vec![]);
    socket.write_all(&start_ack).await?;
    // 2. Notify matchmaking started (cmd=11, ret=0)
    let start_ntf = build_notify_frame(account_id, PROTO_MATCHMAKING, 0, MM_START_NTF, vec![]);
    socket.write_all(&start_ntf).await?;
    tracing::info!("  -> sent MM_START (cmd=1) + MM_START_NTF (cmd=11)");

    let (nickname, avatar_id, head_pic, banner_id, clothes) = match db::get_or_create_player(db, account_id).await {
        Ok(p) => (p.nickname, p.avatar_id, p.head_pic, p.banner_id, p.clothes),
        Err(_) => (
            "BermudaPlayer".to_string(),
            102000015,
            902000001,
            901000001,
            vec![],
        ),
    };

    let room = bots::create_bermuda_match(
        matches,
        account_id,
        nickname,
        avatar_id,
        head_pic,
        banner_id,
        clothes,
        map_id,
        game_mode,
        match_mode,
    )
    .await;

    // Wait 1.2s so client finishes entering MatchMaking state before MM_SUSS_NTF arrives
    tokio::time::sleep(Duration::from_millis(1200)).await;

    let gs_addr = game_server_addr();
    let suss = MatchmakingSussNtf {
        match_id: room.match_id,
        server_addr: gs_addr.clone(),
        secret: room.secret.clone(),
        prepare_token: room.prepare_token.clone(),
        sleep_ms: 0,
        map_id: room.map_id,
        game_mode: room.game_mode,
        match_mode: room.match_mode,
        use_cache: false,
    };
    let suss_bytes = suss.encode_to_vec();
    let suss_frame = build_notify_frame(
        account_id,
        PROTO_MATCHMAKING,
        0,
        MM_SUSS_NTF,
        suss_bytes,
    );
    socket.write_all(&suss_frame).await?;
    let hex: String = suss_frame
        .iter()
        .take(48)
        .map(|b| format!("{:02x}", b))
        .collect::<Vec<_>>()
        .join(" ");
    tracing::info!(
        "  -> sent MM_SUSS_NTF (match_id={}, players=1+{}bots, server={}, map={}, frame_len={}, hex={})",
        room.match_id,
        room.bot_count(),
        gs_addr,
        room.map_id,
        suss_frame.len(),
        hex
    );
    Ok(())
}

pub async fn run(addr: &str, db: Db, matches: MatchRegistry) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr).await?;
    tracing::info!("TCP lobby listening on {}", addr);

    loop {
        let (mut socket, peer) = listener.accept().await?;
        let db = db.clone();
        let matches = matches.clone();
        tracing::info!("TCP client connected: {}", peer);

        tokio::spawn(async move {
            let mut buf = BytesMut::with_capacity(8192);
            let account_id: u64 = 100000001;
            let connected_at = Instant::now();
            let mut mm_packets_seen: u32 = 0;

            loop {
                // Parse complete frames: Client -> Server is 6-byte header [cmd:u8, region:u8, len:u32 BE] + payload
                while buf.len() >= 6 {
                    let cmd = buf[0];
                    let region = buf[1];
                    let payload_len = u32::from_be_bytes([buf[2], buf[3], buf[4], buf[5]]) as usize;
                    if payload_len > 1024 * 1024 {
                        tracing::warn!(
                            "TCP {} invalid frame len={} (cmd=0x{:02x}), dropping buffer",
                            peer,
                            payload_len,
                            cmd
                        );
                        buf.clear();
                        break;
                    }
                    if buf.len() < 6 + payload_len {
                        break;
                    }

                    buf.advance(6);
                    let raw_payload = buf.split_to(payload_len);

                    let decrypted = if raw_payload.is_empty() {
                        Some(Vec::new())
                    } else {
                        aes128_cbc_decrypt_pkcs7(&MAIN_KEY, &MAIN_IV, &raw_payload)
                    };
                    let payload_slice = decrypted.as_deref().unwrap_or(&raw_payload);
                    let was_aes = decrypted.is_some() && !raw_payload.is_empty();

                    match cmd {
                        PROTO_INIT => {
                            let preview = String::from_utf8_lossy(
                                &payload_slice[..payload_slice.len().min(48)],
                            );
                            tracing::info!(
                                "TCP [INIT] {} region={} aes={} len={} preview={:?}",
                                peer,
                                region,
                                was_aes,
                                payload_slice.len(),
                                preview
                            );
                            // 5-byte confirmation frame -> triggers OnServerConfirmed!
                            let ack = build_server_frame(PROTO_INIT, &[]);
                            if let Err(e) = socket.write_all(&ack).await {
                                tracing::warn!("TCP INIT ack write error {}: {}", peer, e);
                                return;
                            }
                            tracing::info!("TCP -> sent INIT confirm (5 bytes) to {}", peer);
                        }
                        PROTO_HEARTBEAT => {
                            let ack = build_server_frame(PROTO_HEARTBEAT, &[]);
                            if let Err(e) = socket.write_all(&ack).await {
                                tracing::warn!("TCP HEARTBEAT write error {}: {}", peer, e);
                                return;
                            }
                        }
                        PROTO_MATCHMAKING => {
                            match ProtoReq::decode(payload_slice) {
                                Ok(req) => {
                                    tracing::info!(
                                        "TCP [MATCHMAKING] {} sub_cmd={} data_len={} (aes={})",
                                        peer,
                                        req.cmd,
                                        req.data.len(),
                                        was_aes
                                    );
                                    if req.cmd == MM_START || req.cmd == MM_GROUPSTART {
                                        let mm = MatchmakingStartReq::decode(req.data.as_slice())
                                            .unwrap_or_default();
                                        let map_id = mm.map_ids.first().copied().unwrap_or(1);
                                        let game_mode = if mm.game_mode != 0 { mm.game_mode } else { 1 };
                                        let match_mode = if mm.match_mode != 0 { mm.match_mode } else { 1 };
                                        tracing::info!(
                                            "  MatchmakingStartReq: map_ids={:?} game_mode={} match_mode={} difficulty={}",
                                            mm.map_ids,
                                            game_mode,
                                            match_mode,
                                            mm.difficulty
                                        );

                                        if let Err(e) = launch_bermuda_match(
                                            &mut socket,
                                            &db,
                                            &matches,
                                            account_id,
                                            map_id,
                                            game_mode,
                                            match_mode,
                                        )
                                        .await
                                        {
                                            tracing::warn!("TCP launch_bermuda_match error: {}", e);
                                            return;
                                        }
                                    } else if req.cmd == MM_CANCEL || req.cmd == MM_GROUPCANCEL {
                                        let stop_ntf = build_notify_frame(
                                            account_id,
                                            PROTO_MATCHMAKING,
                                            0,
                                            MM_STOP_NTF,
                                            vec![],
                                        );
                                        let _ = socket.write_all(&stop_ntf).await;
                                        tracing::info!("  -> sent MM_STOP_NTF");
                                    }
                                }
                                Err(_e) => {
                                    mm_packets_seen += 1;
                                    let elapsed = connected_at.elapsed().as_secs_f32();
                                    // Known OB37 encrypted MATCHMAKING payloads (TCPSession.CreateAes):
                                    // - 09 1e b7 4e ... = Proto_CANCEL (cancel matchmaking X button)
                                    // - 20 ac 35 e8 ... = Proto_GAMEOPENINGINFO / login check
                                    // - 78 76 b4 1e ... = Proto_START (START button)
                                    let is_cancel = raw_payload.as_ref()
                                        == [0x09, 0x1e, 0xb7, 0x4e, 0xef, 0x39, 0xb7, 0x57, 0x4e, 0x35, 0x96, 0x02, 0xb0, 0x67, 0x0c, 0xa8];
                                    let is_start = raw_payload.as_ref()
                                        == [0x78, 0x76, 0xb4, 0x1e, 0x9d, 0xe8, 0x36, 0x07, 0x61, 0x84, 0x90, 0xc1, 0x5c, 0xd3, 0x3c, 0x27];
                                    let is_opening_info = !is_start
                                        && (elapsed < 3.0
                                            || raw_payload.as_ref()
                                                == [0x20, 0xac, 0x35, 0xe8, 0x3f, 0x27, 0xa3, 0x0e, 0x07, 0x68, 0x03, 0x32, 0x80, 0xa4, 0x79, 0xce]);

                                    let label = if is_cancel {
                                        "Proto_CANCEL"
                                    } else if is_start {
                                        "Proto_START"
                                    } else if is_opening_info {
                                        "Proto_GAMEOPENINGINFO"
                                    } else {
                                        "Proto_UNKNOWN"
                                    };
                                    tracing::info!(
                                        "TCP [MATCHMAKING] {} #{} (+{:.1}s) -> {} (len={})",
                                        peer,
                                        mm_packets_seen,
                                        elapsed,
                                        label,
                                        raw_payload.len()
                                    );

                                    if is_cancel {
                                        let cancel_ack = build_notify_frame(
                                            account_id,
                                            PROTO_MATCHMAKING,
                                            0,
                                            MM_CANCEL,
                                            vec![],
                                        );
                                        let _ = socket.write_all(&cancel_ack).await;
                                        let stop_ntf = build_notify_frame(
                                            account_id,
                                            PROTO_MATCHMAKING,
                                            0,
                                            MM_STOP_NTF,
                                            vec![],
                                        );
                                        let _ = socket.write_all(&stop_ntf).await;
                                        tracing::info!("  -> sent MM_CANCEL + MM_STOP_NTF");
                                    } else if is_opening_info {
                                        let open_info = build_game_opening_info();
                                        let open_frame = build_notify_frame(
                                            account_id,
                                            PROTO_MATCHMAKING,
                                            0,
                                            MM_GAMEOPENINGINFO,
                                            open_info.encode_to_vec(),
                                        );
                                        if let Err(err) = socket.write_all(&open_frame).await {
                                            tracing::warn!("TCP MM_GAMEOPENINGINFO write error: {}", err);
                                            return;
                                        }
                                        tracing::info!("  -> sent MM_GAMEOPENINGINFO (Bermuda BR Casual open)");
                                    } else {
                                        if let Err(err) = launch_bermuda_match(
                                            &mut socket,
                                            &db,
                                            &matches,
                                            account_id,
                                            bots::BERMUDA_MAP_ID,
                                            bots::BR_GAME_MODE,
                                            bots::BR_CASUAL_MATCH_MODE,
                                        )
                                        .await
                                        {
                                            tracing::warn!("TCP fallback launch_bermuda_match error: {}", err);
                                            return;
                                        }
                                    }
                                }
                            }
                        }
                        other => {
                            let sub_info = ProtoReq::decode(payload_slice)
                                .map(|r| format!("sub_cmd={} data_len={}", r.cmd, r.data.len()))
                                .unwrap_or_else(|_| format!("raw_len={}", payload_slice.len()));
                            tracing::info!(
                                "TCP [proto={}] {} region={} aes={} {}",
                                other,
                                peer,
                                region,
                                was_aes,
                                sub_info
                            );
                        }
                    }
                }

                match socket.read_buf(&mut buf).await {
                    Ok(0) => {
                        tracing::info!("TCP client disconnected: {}", peer);
                        break;
                    }
                    Ok(_) => {}
                    Err(e) => {
                        tracing::warn!("TCP read error {}: {}", peer, e);
                        break;
                    }
                }
            }
        });
    }
}
