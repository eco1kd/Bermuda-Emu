use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, UdpSocket};

use crate::bots::{MatchParticipant, MatchPhase, MatchRegistry, MatchRoom};

pub const UDP_MSG_KEY: u8 = 108; // 0x6C

pub const SEND_OPT_NONE: u8 = 0;
pub const SEND_OPT_HELLO: u8 = 1;
pub const SEND_OPT_RELIABLE: u8 = 2;
#[allow(dead_code)]
pub const SEND_OPT_BYEBYE: u8 = 3;
#[allow(dead_code)]
pub const SEND_OPT_VAR: u8 = 4;
pub const SEND_OPT_VAR_RELIABLE: u8 = 5;

pub const CMD_UDP_HELLO: u16 = 1;
pub const CMD_UDP_ACK: u16 = 2;
pub const CMD_UDP_PING: u16 = 3;
pub const CMD_UDP_BYEBYE: u16 = 4;
pub const CMD_UDP_LONGTIMENOSEE: u16 = 5;

/// OB37 RUDP Battle Commands (`OPNCEEBBMJH` in Assembly-CSharp.cs).
pub const CMD_RUDP_JOIN_MATCH: u16 = 100;
pub const CMD_RUDP_PLAYER_JOIN: u16 = 101;
pub const CMD_RUDP_START_FIRE: u16 = 104;
pub const CMD_RUDP_STOP_FIRE: u16 = 105;
pub const CMD_RUDP_TAKE_DAMAGE: u16 = 106;
pub const CMD_RUDP_DEAD: u16 = 107;
pub const CMD_RUDP_BATTLE_START: u16 = 110;
pub const CMD_RUDP_ADD_PICKUP: u16 = 114;
pub const CMD_RUDP_SYNC_SCENE_INFO: u16 = 116;
pub const CMD_RUDP_SAFE_ZONE_CHANGE: u16 = 117;
pub const CMD_RUDP_BIND_PRI: u16 = 118;
pub const CMD_RUDP_JOIN_MATCH_FINISHED: u16 = 130;
pub const CMD_RUDP_CLIENT_CLOTHES: u16 = 309;
pub const CMD_RUDP_MANUAL_ZONE_ENTEROREXIT: u16 = 323;
pub const CMD_RUDP_SEND_ANOINFO: u16 = 431;
pub const CMD_RUDP_JOIN_MATCH_POST: u16 = 448;
pub const CMD_RUDP_SEND_ANOINFOEXT: u16 = 453;
pub const CMD_RUDP_VAR_SYNC_PRI_DATA: u16 = 1900;
pub const CMD_RUDP_VAR_SYNC_GRI_DATA: u16 = 1901;
pub const CMD_UDP_SYNC_SERVER_TIME: u16 = 2000;
pub const CMD_UDP_PLAYER_STATE_SYNC: u16 = 2001;

/// Pack OB37 `struct IHAAMHPPLMG` (`0x1f04268`: `bfi w19, w20, #24, #8`):
/// top byte = `team_id` (1..=50 in Solo), lower 24 bits = `slot` (1..=50).
#[inline]
pub fn pack_player_id(team_id: u8, slot: u32) -> u32 {
    ((team_id as u32) << 24) | (slot & 0x00ff_ffff)
}

pub const UDP_FLAG_ENCRYPTION: u8 = 1;
#[allow(dead_code)]
pub const UDP_FLAG_ZIP: u8 = 2;

const TEA_DELTA: u32 = 0x9E37_79B9;
const TEA_ROUNDS: usize = 16;

/// Decode a 32-char hex secret (from MatchmakingSussNtf.secret) into a 16-byte TEA key.
pub fn hex_to_key16(hex: &str) -> Option<[u8; 16]> {
    let bytes = hex.as_bytes();
    if bytes.len() < 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for i in 0..16 {
        let hi = (bytes[i * 2] as char).to_digit(16)?;
        let lo = (bytes[i * 2 + 1] as char).to_digit(16)?;
        out[i] = ((hi << 4) | lo) as u8;
    }
    Some(out)
}

fn tea_decrypt_block_le(v: [u8; 8], key: &[u8; 16]) -> [u8; 8] {
    let mut y = u32::from_le_bytes([v[0], v[1], v[2], v[3]]);
    let mut z = u32::from_le_bytes([v[4], v[5], v[6], v[7]]);
    let k0 = u32::from_le_bytes([key[0], key[1], key[2], key[3]]);
    let k1 = u32::from_le_bytes([key[4], key[5], key[6], key[7]]);
    let k2 = u32::from_le_bytes([key[8], key[9], key[10], key[11]]);
    let k3 = u32::from_le_bytes([key[12], key[13], key[14], key[15]]);
    let mut sum = TEA_DELTA.wrapping_mul(TEA_ROUNDS as u32);
    for _ in 0..TEA_ROUNDS {
        z = z.wrapping_sub(
            ((y << 4).wrapping_add(k2)) ^ y.wrapping_add(sum) ^ ((y >> 5).wrapping_add(k3)),
        );
        y = y.wrapping_sub(
            ((z << 4).wrapping_add(k0)) ^ z.wrapping_add(sum) ^ ((z >> 5).wrapping_add(k1)),
        );
        sum = sum.wrapping_sub(TEA_DELTA);
    }
    let mut out = [0u8; 8];
    out[0..4].copy_from_slice(&y.to_le_bytes());
    out[4..8].copy_from_slice(&z.to_le_bytes());
    out
}

#[allow(dead_code)]
fn tea_encrypt_block_le(v: [u8; 8], key: &[u8; 16]) -> [u8; 8] {
    let mut y = u32::from_le_bytes([v[0], v[1], v[2], v[3]]);
    let mut z = u32::from_le_bytes([v[4], v[5], v[6], v[7]]);
    let k0 = u32::from_le_bytes([key[0], key[1], key[2], key[3]]);
    let k1 = u32::from_le_bytes([key[4], key[5], key[6], key[7]]);
    let k2 = u32::from_le_bytes([key[8], key[9], key[10], key[11]]);
    let k3 = u32::from_le_bytes([key[12], key[13], key[14], key[15]]);
    let mut sum = 0u32;
    for _ in 0..TEA_ROUNDS {
        sum = sum.wrapping_add(TEA_DELTA);
        y = y.wrapping_add(
            ((z << 4).wrapping_add(k0)) ^ z.wrapping_add(sum) ^ ((z >> 5).wrapping_add(k1)),
        );
        z = z.wrapping_add(
            ((y << 4).wrapping_add(k2)) ^ y.wrapping_add(sum) ^ ((y >> 5).wrapping_add(k3)),
        );
    }
    let mut out = [0u8; 8];
    out[0..4].copy_from_slice(&y.to_le_bytes());
    out[4..8].copy_from_slice(&z.to_le_bytes());
    out
}

/// 16-round little-endian QQ TEA-CBC decrypt matching OB37 `NetworkCryptologyUtil.TeaDecrypt`.
pub fn qq_tea_decrypt(data: &[u8], key: &[u8; 16]) -> Option<Vec<u8>> {
    if data.len() < 16 || data.len() % 8 != 0 {
        return None;
    }
    let mut plain = Vec::with_capacity(data.len());
    let mut pre_crypt = [0u8; 8];
    pre_crypt.copy_from_slice(&data[0..8]);
    let mut pre_plain = tea_decrypt_block_le(pre_crypt, key);
    plain.extend_from_slice(&pre_plain);

    for chunk in data[8..].chunks_exact(8) {
        let mut cur_crypt = [0u8; 8];
        cur_crypt.copy_from_slice(chunk);
        let mut xored = [0u8; 8];
        for i in 0..8 {
            xored[i] = cur_crypt[i] ^ pre_plain[i];
        }
        let dec = tea_decrypt_block_le(xored, key);
        let mut out_blk = [0u8; 8];
        for i in 0..8 {
            out_blk[i] = dec[i] ^ pre_crypt[i];
        }
        plain.extend_from_slice(&out_blk);
        pre_plain = dec;
        pre_crypt = cur_crypt;
    }

    // Verify 7-byte zero trailer (ZERO_LEN = 7)
    if plain.len() < 10 || !plain[plain.len() - 7..].iter().all(|&b| b == 0) {
        return None;
    }
    let pad_len = (plain[0] & 0x07) as usize;
    let start = 1 + pad_len + 2; // 1 header byte + pad + 2 salt bytes
    let end = plain.len() - 7;
    if start > end {
        return None;
    }
    Some(plain[start..end].to_vec())
}

/// 16-round little-endian QQ TEA-CBC encrypt matching OB37 `NetworkCryptologyUtil.TeaEncrypt`.
#[allow(dead_code)]
pub fn qq_tea_encrypt(plaintext: &[u8], key: &[u8; 16]) -> Vec<u8> {
    let n = plaintext.len();
    let pad_len = (8 - ((n + 10) % 8)) % 8;
    let mut buf = Vec::with_capacity(1 + pad_len + 2 + n + 7);
    buf.push((pad_len as u8) & 0x07);
    buf.resize(1 + pad_len + 2, 0);
    buf.extend_from_slice(plaintext);
    buf.extend_from_slice(&[0u8; 7]);

    let mut out = Vec::with_capacity(buf.len());
    let mut pre_plain = [0u8; 8];
    let mut pre_crypt = [0u8; 8];
    for chunk in buf.chunks_exact(8) {
        let mut blk = [0u8; 8];
        for i in 0..8 {
            blk[i] = chunk[i] ^ pre_crypt[i];
        }
        let enc = tea_encrypt_block_le(blk, key);
        let mut cur_crypt = [0u8; 8];
        for i in 0..8 {
            cur_crypt[i] = enc[i] ^ pre_plain[i];
        }
        out.extend_from_slice(&cur_crypt);
        pre_plain = blk;
        pre_crypt = cur_crypt;
    }
    out
}

/// Standard CRC-7 (poly 0x09, MSB-first, 7-bit value).
pub fn crc7(data: &[u8]) -> u8 {
    let mut crc: u8 = 0;
    for &byte in data {
        let mut b = byte;
        for _ in 0..8 {
            crc <<= 1;
            if ((b ^ crc) & 0x80) != 0 {
                crc ^= 0x09;
            }
            b <<= 1;
        }
    }
    crc & 0x7f
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UdpMsgPacket {
    pub msg_key: u8,
    pub crc7: u8,
    pub send_option: u8,
    pub cmd: u16,
    pub sequence_id: u16,
    pub order_id: u16,
    pub flags: u8,
    pub data: Vec<u8>,
}

impl UdpMsgPacket {
    /// Matches OB37 `UDPMsgPacket.IsReliable(uint cmd, byte sendOption)` @ 0x3eac278:
    /// `cmd != UDP_ACK && (sendOption == HELLO || sendOption == RELIABLE || sendOption == VAR_RELIABLE)`.
    pub fn is_reliable(cmd: u16, send_option: u8) -> bool {
        if cmd == CMD_UDP_ACK {
            return false;
        }
        matches!(
            send_option,
            SEND_OPT_HELLO | SEND_OPT_RELIABLE | SEND_OPT_VAR_RELIABLE
        )
    }

    pub fn parse(raw: &[u8]) -> Option<Self> {
        if raw.len() < 5 || raw[0] != UDP_MSG_KEY {
            return None;
        }
        let msg_key = raw[0];
        let pkt_crc = raw[1];
        let send_option = raw[2];
        let cmd = u16::from_le_bytes([raw[3], raw[4]]);

        if Self::is_reliable(cmd, send_option) {
            if raw.len() < 12 {
                return None;
            }
            let sequence_id = u16::from_le_bytes([raw[5], raw[6]]);
            let order_id = u16::from_le_bytes([raw[7], raw[8]]);
            let flags = raw[9];
            let len = u16::from_le_bytes([raw[10], raw[11]]) as usize;
            let end = (12 + len).min(raw.len());
            Some(Self {
                msg_key,
                crc7: pkt_crc,
                send_option,
                cmd,
                sequence_id,
                order_id,
                flags,
                data: raw[12..end].to_vec(),
            })
        } else if raw.len() >= 8 {
            let flags = raw[5];
            let len = u16::from_le_bytes([raw[6], raw[7]]) as usize;
            let end = (8 + len).min(raw.len());
            Some(Self {
                msg_key,
                crc7: pkt_crc,
                send_option,
                cmd,
                sequence_id: 0,
                order_id: 0,
                flags,
                data: raw[8..end].to_vec(),
            })
        } else {
            Some(Self {
                msg_key,
                crc7: pkt_crc,
                send_option,
                cmd,
                sequence_id: 0,
                order_id: 0,
                flags: 0,
                data: raw[5..].to_vec(),
            })
        }
    }

    pub fn serialize(&self) -> Vec<u8> {
        let reliable = Self::is_reliable(self.cmd, self.send_option);
        let header_len = if reliable { 12 } else { 8 };
        let mut out = Vec::with_capacity(header_len + self.data.len());
        out.push(UDP_MSG_KEY);
        out.push(0); // CRC7 placeholder
        out.push(self.send_option);
        out.extend_from_slice(&self.cmd.to_le_bytes());
        if reliable {
            out.extend_from_slice(&self.sequence_id.to_le_bytes());
            out.extend_from_slice(&self.order_id.to_le_bytes());
        }
        out.push(self.flags);
        out.extend_from_slice(&(self.data.len() as u16).to_le_bytes());
        out.extend_from_slice(&self.data);
        out[1] = crc7(&out[2..]);
        out
    }
}

/// Matches OB37 `S2C_Hello_Res.UnSerialize(BinaryReader)` @ 0x3e9c0dc:
/// `i32 len` + `UTF-8 bytes` (SessionKey) + `u16 OrderID` + `u16 RequiredID` + `bool EnableFastProto`.
fn build_hello_res(session_key: &str, order_id: u16, required_id: u16) -> Vec<u8> {
    let mut payload = Vec::with_capacity(4 + session_key.len() + 5);
    payload.extend_from_slice(&(session_key.len() as i32).to_le_bytes());
    payload.extend_from_slice(session_key.as_bytes());
    payload.extend_from_slice(&order_id.to_le_bytes());
    payload.extend_from_slice(&required_id.to_le_bytes());
    payload.push(0); // EnableFastProto = false

    UdpMsgPacket {
        msg_key: UDP_MSG_KEY,
        crc7: 0,
        send_option: SEND_OPT_HELLO,
        cmd: CMD_UDP_HELLO,
        sequence_id: 0,
        order_id: 0,
        flags: 0, // UDPMsgPacket.Unserialize @ 0x3eac02c skips ZIP & TEA when Flags == 0
        data: payload,
    }
    .serialize()
}

fn build_ack_res(ack: u16, ack_bits: u32) -> Vec<u8> {
    let mut payload = Vec::with_capacity(6);
    payload.extend_from_slice(&ack.to_le_bytes());
    payload.extend_from_slice(&ack_bits.to_le_bytes());

    UdpMsgPacket {
        msg_key: UDP_MSG_KEY,
        crc7: 0,
        send_option: SEND_OPT_NONE,
        cmd: CMD_UDP_ACK,
        sequence_id: 0,
        order_id: 0,
        flags: 0,
        data: payload,
    }
    .serialize()
}

fn build_ping_res(send_tick_count: i32) -> Vec<u8> {
    UdpMsgPacket {
        msg_key: UDP_MSG_KEY,
        crc7: 0,
        send_option: SEND_OPT_NONE,
        cmd: CMD_UDP_PING,
        sequence_id: 0,
        order_id: 0,
        flags: 0,
        data: send_tick_count.to_le_bytes().to_vec(),
    }
    .serialize()
}

struct PeerSession {
    match_id: u64,
    session_key: String,
    tea_key: Option<[u8; 16]>,
    last_seq: u16,
    next_server_seq: u16,
    next_server_order: u16,
    next_state_sync_seq: u32,
    joined: bool,
    scene_synced: bool,
    logged_2001_phase: Option<MatchPhase>,
}

impl PeerSession {
    fn make_reliable_packet_with_opt(
        &mut self,
        cmd: u16,
        send_option: u8,
        payload: &[u8],
    ) -> Vec<u8> {
        let seq = self.next_server_seq;
        let ord = self.next_server_order;
        self.next_server_seq = self.next_server_seq.wrapping_add(1);
        self.next_server_order = self.next_server_order.wrapping_add(1);

        let (flags, data) = if let Some(key) = self.tea_key {
            (UDP_FLAG_ENCRYPTION, qq_tea_encrypt(payload, &key))
        } else {
            (0, payload.to_vec())
        };

        UdpMsgPacket {
            msg_key: UDP_MSG_KEY,
            crc7: 0,
            send_option,
            cmd,
            sequence_id: seq,
            order_id: ord,
            flags,
            data,
        }
        .serialize()
    }

    fn make_reliable_packet(&mut self, cmd: u16, payload: &[u8]) -> Vec<u8> {
        self.make_reliable_packet_with_opt(cmd, SEND_OPT_RELIABLE, payload)
    }

    fn make_var_reliable_packet(&mut self, cmd: u16, payload: &[u8]) -> Vec<u8> {
        self.make_reliable_packet_with_opt(cmd, SEND_OPT_VAR_RELIABLE, payload)
    }

    /// Build an unreliable 8-byte-header UDP packet (`SEND_OPT_NONE = 0`, used by `2000` and `2001`),
    /// encrypted with the session QQ TEA key (`UDP_FLAG_ENCRYPTION = 1`, verified in `UDPMsgPacket.Unserialize @ 0x3eac114`).
    fn make_unreliable_packet(&self, cmd: u16, payload: &[u8]) -> Vec<u8> {
        let (flags, data) = if let Some(key) = self.tea_key {
            (UDP_FLAG_ENCRYPTION, qq_tea_encrypt(payload, &key))
        } else {
            (0, payload.to_vec())
        };

        UdpMsgPacket {
            msg_key: UDP_MSG_KEY,
            crc7: 0,
            send_option: SEND_OPT_NONE,
            cmd,
            sequence_id: 0,
            order_id: 0,
            flags,
            data,
        }
        .serialize()
    }
}

fn write_i32_string(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as i32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn write_vec3i(out: &mut Vec<u8>, x: i32, y: i32, z: i32) {
    out.extend_from_slice(&x.to_le_bytes());
    out.extend_from_slice(&y.to_le_bytes());
    out.extend_from_slice(&z.to_le_bytes());
}

fn write_vec3s(out: &mut Vec<u8>, x: i16, y: i16, z: i16) {
    out.extend_from_slice(&x.to_le_bytes());
    out.extend_from_slice(&y.to_le_bytes());
    out.extend_from_slice(&z.to_le_bytes());
}

fn write_u32_list(out: &mut Vec<u8>, items: &[u32]) {
    out.extend_from_slice(&(items.len() as i16).to_le_bytes());
    for &v in items {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

/// Exact binary layout of OB37 `message.LGIGCGIDOKP` (`CMD_RUDP_JOIN_MATCH = 100`),
/// verified instruction-by-instruction against `LGIGCGIDOKP.UnSerialize` @ 0x3fd5560.
pub fn serialize_join_match_res(room: &MatchRoom, local_player_id: u32) -> Vec<u8> {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(1_796_824_000);

    let mut out = Vec::with_capacity(160);
    out.extend_from_slice(&0u32.to_le_bytes()); // PHIFIIFMJKP: ERR_NONE = 0
    out.extend_from_slice(&room.match_id.to_le_bytes()); // DGCJANAMDBJ: match_id
    out.extend_from_slice(&0u64.to_le_bytes()); // LKNFCCLNBCO: match elapsed ms = 0
    out.extend_from_slice(&0u64.to_le_bytes()); // KLGIHHCLFII
    out.extend_from_slice(&(room.map_id as i32).to_le_bytes()); // EGOMKONIBMP: map_id (1 = Bermuda)
    let match_state: u8 = match room.phase {
        MatchPhase::WaitingIsland => 0,
        MatchPhase::InPlane => 1,
        MatchPhase::Battle => 2,
    };
    out.push(match_state); // KHEFHJNNLIL: match state (0 = WaitingIsland, 1 = InPlane, 2 = Battle)
    out.extend_from_slice(&local_player_id.to_le_bytes()); // HINHHMCOFLD: packed local player_id
    out.extend_from_slice(&(room.island_duration_secs as u16).to_le_bytes()); // FMMDBCOBGDM: countdown
    out.extend_from_slice(&now_secs.to_le_bytes()); // EOKOPECMPDF: server unix timestamp
    out.extend_from_slice(&0u32.to_le_bytes()); // BIOFIHHONMO: ECUSTOMROOM_ROLE_NONE
    out.extend_from_slice(&0u32.to_le_bytes()); // JFDAPOOOPIO: ECUSTOMROOM_TYPE_NONE

    // Inline PGKJDKIJGJD (PlaneRoute -> AirtransportParams.Init @ 0x1d1abb4):
    //   NBIGPDPIAML (i16) -> StartJump = NBIGPDPIAML / distance (-100 => StartJump < 0 so CanJump() `t > StartJump` is true immediately!)
    //   OAFIILGIPNI (f32) -> EndJump / EndJumpMax ratio (0.90 => ~36s across Bermuda at Duration=40s)
    //   FIENEODBPNI (f32) -> EndJumpDeltaMin ratio (0.05 => EndJumpMin = 0.85)
    out.extend_from_slice(&(-100i16).to_le_bytes()); // NBIGPDPIAML
    write_vec3i(
        &mut out,
        (room.plane_route.start_x * 100.0) as i32,
        (room.plane_route.altitude * 100.0) as i32,
        (room.plane_route.start_z * 100.0) as i32,
    );
    write_vec3i(
        &mut out,
        (room.plane_route.end_x * 100.0) as i32,
        (room.plane_route.altitude * 100.0) as i32,
        (room.plane_route.end_z * 100.0) as i32,
    );
    out.extend_from_slice(&0.90f32.to_le_bytes()); // OAFIILGIPNI (EndJump ratio)
    out.extend_from_slice(&0.05f32.to_le_bytes()); // FIENEODBPNI (EndJumpDeltaMin ratio)

    out.extend_from_slice(&0i16.to_le_bytes()); // List<int> GJGPMHJJOCE (empty)
    out.extend_from_slice(&0i16.to_le_bytes()); // List<uint> KBCPCCKGGBE (empty)
    out.extend_from_slice(&0i16.to_le_bytes()); // List<KELMCBLFFDC> (empty)

    out.extend_from_slice(&0u32.to_le_bytes()); // GPKHLEAADHL
    out.extend_from_slice(&0u32.to_le_bytes()); // OJIHIKIAFAI
    out.push(0); // FEAMHOEGDAG
    out.push(0); // OEFEABKDIFM
    out.push(0); // NBFOFDCIFOG
    out.push(0); // EHFODNFPJMM
    out.push(0); // PLGGBGOCBCK
    out.extend_from_slice(&0u32.to_le_bytes()); // DFEIAPMNJCK
    out.push(0); // ECAGPHCIFFB
    out.push(0); // NNMLDEJEJIM
    out.push(0); // NALEHBGHPOP

    // Inline EKHEMGJLHDC
    write_i32_string(&mut out, ""); // FKIDJAAGHPB
    write_i32_string(&mut out, ""); // LADBKNJHAJF
    out.push(0); // CLFLMMPGPGP
    out.extend_from_slice(&0i16.to_le_bytes()); // List<byte> LCECHEFDEDI (empty)

    out.push(0); // GHEACGCMOHK
    out.push(0); // IHCCLCALHMF
    out.push(0); // IENGJPDGBPA
    out
}

/// Exact binary layout of OB37 `message.GKBDLJFGGMI` (`CMD_RUDP_PLAYER_JOIN = 101`),
/// verified against `GKBDLJFGGMI.UnSerialize` @ 0x41cdf28, `OGJKHJAFNHB` @ 0x414fb14,
/// and `PKPAMKEDCDC` @ 0x415daf8.
pub fn serialize_player_join(
    p: &MatchParticipant,
    packed_pid: u32,
    team_slot: u8,
    pos_cm: (i32, i32, i32),
    physx_state: u8,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(280);

    // 1. Inline OGJKHJAFNHB (PlayerBasicInfo)
    out.extend_from_slice(&p.account_id.to_le_bytes()); // MIJOCMKONAD: account_id
    out.extend_from_slice(&(team_slot as u64).to_le_bytes()); // PAJPAJAJKAF: team_id (solo = 1..50)
    out.extend_from_slice(&packed_pid.to_le_bytes()); // IHAAMHPPLMG: packed (team_id << 24) | slot
    write_i32_string(&mut out, &p.nickname); // GCJBNAHBGMD: nickname
    write_vec3i(&mut out, pos_cm.0, pos_cm.1, pos_cm.2); // CCIKDFGDBAM: position (DEACEIFBHJK)
    write_vec3s(&mut out, 0, 0, 100); // CCDDHEBKMGD: upright forward unit vector (0, 0, +1.0) for LookRotation
    out.extend_from_slice(&p.hp.to_le_bytes()); // IABJNDBNDBK: hp (200)
    out.push(if p.is_bot { 1 } else { 0 }); // CBAAEJPGJHB (0x4a): isAI (verified @ 0x1b9673c)
    out.push(physx_state); // GHGCGGOLKIP: physx state (0 = WALKING, 3 = ONBOARD)
    out.push(0); // KIFHHPBIOHK: byte
    out.extend_from_slice(&0i16.to_le_bytes()); // List<JOLBCNEHKLJ> BPGLMCIMGJG (empty)
    out.push(team_slot); // CPDNBJNLAIM (0x58): Solo team slot (1..50)
    out.extend_from_slice(&p.level.to_le_bytes()); // PJBNKKBLEBB: level
    out.extend_from_slice(&200u32.to_le_bytes()); // ELLLMKJCGCD: max_hp
    out.push(0); // AAEJAPCDKFG: byte
    out.extend_from_slice(&0u16.to_le_bytes()); // DOOOGCFLAOG: ushort
    out.push(0); // KIHEIBKPGOB: byte
    out.extend_from_slice(&0u32.to_le_bytes()); // MGFPABPGMCA: uint
    out.push(if p.is_bot { 1 } else { 0 }); // JAKEIPJNLJK: byte
    out.push(0); // EODDKBKMIHI: bool
    out.extend_from_slice(&0u32.to_le_bytes()); // DJJCMAJHBOG: uint
    out.extend_from_slice(&0u16.to_le_bytes()); // LJJJLIDKLDC: ushort
    out.extend_from_slice(&0u16.to_le_bytes()); // KCGJHECIDBA: ushort
    out.extend_from_slice(&0u32.to_le_bytes()); // HBIFDLKGJEI: uint
    out.extend_from_slice(&0u32.to_le_bytes()); // JDBMDHFFAHL: uint
    out.push(0); // GPOFBNCDLCD: byte
    write_i32_string(&mut out, ""); // BKELBEFMJPF: clan/guild name
    out.extend_from_slice(&(team_slot as u64).to_le_bytes()); // DBBDCBDBDIG (0x90): serviceGroupID / team_id (1=player, 2..50=bots)
    out.extend_from_slice(&0u32.to_le_bytes()); // KFMJKFECHGI: uint
    out.extend_from_slice(&0u16.to_le_bytes()); // LLHLOCCAJGA: ushort
    out.push(0); // JHKDNBCFKMN: bool

    // 2. CEDJCPLOLNE: uint — initial server simulation tick (0u32)!
    //    Verified in libil2cpp.so:
    //    - OFEBIEPAIKH @ 0x1b965f4/0x1b96680 passes GKBDLJFGGMI.CEDJCPLOLNE -> KPDKKHAINBH(uint),
    //      which sets KOMMANDCOCL = m_TickCount - CEDJCPLOLNE so CurrentServerTime() starts at 0.0s
    //      (AirTransporter.OnFixedUpdate divides CurrentServerTime() by Duration=40.0f).
    //    - Also seeds each player's last_sync_seq ([player + 0xefc]), checked in
    //      PushPlayerSyncedStateData (0x21a5960) & LBCGDBDLEKI (0x21a4e44) against 2001's CEDJCPLOLNE!
    out.extend_from_slice(&0u32.to_le_bytes());

    // 3. Inline PKPAMKEDCDC (PlayerAvatarAndClothes)
    out.extend_from_slice(&p.avatar_id.to_le_bytes()); // NIDNCDNNGME: avatar_id
    out.extend_from_slice(&0u32.to_le_bytes()); // FJNBPPGHKEO: skin_color
    write_u32_list(&mut out, &p.clothes); // COPDEIABDCP: clothes
    write_u32_list(&mut out, &[]); // MCPGFPHMOGM: weapon skins
    out.extend_from_slice(&p.head_pic.to_le_bytes()); // GFAAFGKJNCN: head_pic
    out.extend_from_slice(&p.banner_id.to_le_bytes()); // HNMAFLDDGOK: banner_id
    write_i32_string(&mut out, ""); // IAGGMHCJINB
    out.extend_from_slice(&0u32.to_le_bytes()); // FIGHLIMBFAB
    out.extend_from_slice(&0u64.to_le_bytes()); // ALPLJCJJCFI
    out.extend_from_slice(&0u32.to_le_bytes()); // GKEJIDBNKKN
    out.extend_from_slice(&0u32.to_le_bytes()); // AMOLNHICINI
    out.extend_from_slice(&0u32.to_le_bytes()); // BNMIJIJLBLD
    write_u32_list(&mut out, &[]); // CLJLCLADHNP
    out.push(0); // HGOLHAJOKNI: bool
    out.extend_from_slice(&0u32.to_le_bytes()); // PGBDNENMCGB
    out.extend_from_slice(&0u32.to_le_bytes()); // CFOEDHFJKCJ
    out.extend_from_slice(&0u32.to_le_bytes()); // NBDEAJJACBM
    out.push(0); // AKGKHJLNBHK: bool
    write_u32_list(&mut out, &[]); // IOPNKHPNDDH
    write_i32_string(&mut out, ""); // MFLBOPEBOKE
    write_i32_string(&mut out, ""); // AIBGAEMOLAN
    out.extend_from_slice(&0u32.to_le_bytes()); // LGFOLJMCMFH
    write_u32_list(&mut out, &[]); // OJENBEIOBGL
    write_u32_list(&mut out, &[]); // GLHCLEMMLDN
    out.extend_from_slice(&0u32.to_le_bytes()); // MDDDNKCOMDF
    out.extend_from_slice(&0u32.to_le_bytes()); // FHMMPDFIPMJ
    out.extend_from_slice(&0u32.to_le_bytes()); // ALELGKLAAOK
    out.extend_from_slice(&0u32.to_le_bytes()); // PAPFCAJCNPO
    out.extend_from_slice(&0u32.to_le_bytes()); // LJPHJJLJHBA
    out.push(0); // DKBKPCANCAA: byte
    out.extend_from_slice(&0u16.to_le_bytes()); // ECKPKEMKIIM: ushort
    out.push(0); // HMGOIMBHEAG: bool
    out.extend_from_slice(&0u32.to_le_bytes()); // GJBAMJFMEFN
    out.extend_from_slice(&0u32.to_le_bytes()); // CPDNBJNLAIM
    out.extend_from_slice(&0u32.to_le_bytes()); // BJJKFGBHDEL
    out.extend_from_slice(&0u32.to_le_bytes()); // IPLCJCLJBEF
    out.extend_from_slice(&0u32.to_le_bytes()); // OFMHDEEEGFN
    write_u32_list(&mut out, &[]); // JMGHBLOLOOL
    write_u32_list(&mut out, &[]); // HNJNEGBBLEJ

    // 4. Tail fields of GKBDLJFGGMI
    out.extend_from_slice(&0i32.to_le_bytes()); // NKINFDBFNGJ
    out.extend_from_slice(&0i32.to_le_bytes()); // GPIPIFLLOGN
    out.push(0); // FBCCMPIJBNC
    out
}

/// Exact binary layout of OB37 `message.LGBENPIAFIN` (`CMD_RUDP_JOIN_MATCH_FINISHED = 130`),
/// verified against `LGBENPIAFIN.UnSerialize` @ 0x3fd45bc (`[ReadBoolean, ReadBoolean, ReadBoolean]`).
pub fn serialize_join_match_finished() -> Vec<u8> {
    vec![0u8, 0u8, 0u8]
}

/// Exact binary layout of OB37 `message.DEELDAEOOPN` (`CMD_UDP_SYNC_SERVER_TIME = 2000`, in seconds).
pub fn serialize_sync_server_time(elapsed_secs: u32) -> Vec<u8> {
    elapsed_secs.to_le_bytes().to_vec()
}

/// Exact binary layout of OB37 `message.JAKKPBMHLAI` (`CMD_RUDP_BATTLE_START = 110`),
/// verified against `JAKKPBMHLAI.UnSerialize` @ 0x422f620 (`[ReadString, ReadUInt64, ReadUInt64]`)
/// and `FAAJCNCINNK` @ 0x1ba981c (`LogLeaveWaitingIslandBattleStarted(true)` + plane boarding).
pub fn serialize_battle_start(match_id: u64, start_time_ms: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(24);
    write_i32_string(&mut out, ""); // BNDLDFLHGIF
    out.extend_from_slice(&match_id.to_le_bytes()); // DGCJANAMDBJ
    out.extend_from_slice(&start_time_ms.to_le_bytes()); // FBDKEAHAEGO
    out
}

/// Exact binary layout of OB37 `RUDP_VAR_SYNC_GRI_DATA = 1901` (`SEND_OPT_VAR_RELIABLE = 5`),
/// verified instruction-by-instruction against `ReplicationDataPool.SyncReplicationData` @ 0x3f5779c:
/// `u16 payload_bytes = 3` (NO `var_count`!) + `u8 group_id (1=UINT8)` + `u8 var_id (0=ALIVE_PLAYERCOUNT)` + `u8 alive`.
pub fn serialize_gri_alive_count(alive_count: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(5);
    out.extend_from_slice(&3u16.to_le_bytes()); // payload_bytes = 3 (1+1+1)
    out.push(1u8); // EReplicationInfoGroup::UINT8 = 1
    out.push(0u8); // EGRI_ALIVE_PLAYERCOUNT = 0
    out.push(alive_count);
    out
}

/// Exact binary layout of OB37 `message.IJFFCCLHLHK` (`CMD_RUDP_BIND_PRI = 118`),
/// verified against `JPBEOILPAAA` @ 0x1bb14c4 and `FJAMLLEPEKN.UnSerialize` @ 0x420c3f8:
/// `i16 count` + `count * (u32 rep_id, u8 entity_tag [1 = EPRI_ENTITY_TAG_PLAYER], u32 player_id)`.
pub fn serialize_bind_pri(entries: &[(u32, u8, u32)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + entries.len() * 9);
    out.extend_from_slice(&(entries.len() as i16).to_le_bytes());
    for &(rep_id, entity_tag, player_id) in entries {
        out.extend_from_slice(&rep_id.to_le_bytes()); // HLKLDEKEKOJ (0x14): replication_id
        out.push(entity_tag); // FDMALNPFPOE (0x18): AAAIAPOBKND (1 = EPRI_ENTITY_TAG_PLAYER)
        out.extend_from_slice(&player_id.to_le_bytes()); // HMGDLNDJNIM (0x1c): packed IHAAMHPPLMG
    }
    out
}

/// Exact binary layout of OB37 `RUDP_VAR_SYNC_PRI_DATA = 1900` (`SEND_OPT_VAR_RELIABLE = 5`),
/// verified instruction-by-instruction against `DNCBMEDLPGP` @ 0x1bb29ac,
/// `SyncReplicationData` @ 0x3f5779c, and `Player.get_CurHP`/`get_MaxHP` @ 0x1b13b88/0x1b13c8c
/// (`IRepDataPool` slot 13 = `GetDataUInt16`, i.e. `EReplicationInfoGroup::UINT16 = 3`!):
/// `u32 entity_id` + `u16 payload_bytes = 8` +
/// `(UINT16=3, EPRI_PLAYER_CUR_HP=0, cur_hp: u16)` + `(UINT16=3, EPRI_PLAYER_MAX_HP=1, max_hp: u16)`.
pub fn serialize_pri_player_hp(entity_id: u32, cur_hp: u16, max_hp: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(14);
    out.extend_from_slice(&entity_id.to_le_bytes()); // ReplicationEntity ID (bound via CMD_RUDP_BIND_PRI)
    out.extend_from_slice(&8u16.to_le_bytes()); // payload_bytes = 2 * (1 + 1 + 2) = 8
    out.push(3u8); // EReplicationInfoGroup::UINT16 = 3
    out.push(0u8); // EPRI_PLAYER_CUR_HP = 0
    out.extend_from_slice(&cur_hp.to_le_bytes());
    out.push(3u8); // EReplicationInfoGroup::UINT16 = 3
    out.push(1u8); // EPRI_PLAYER_MAX_HP = 1
    out.extend_from_slice(&max_hp.to_le_bytes());
    out
}

async fn send_pri_gri_sync(
    sess: &mut PeerSession,
    room: &MatchRoom,
    udp_sock: &UdpSocket,
    peer: SocketAddr,
    include_all_bots: bool,
) {
    let total = room.participants.len();
    let limit = if include_all_bots { total } else { total.min(1) };

    // Bind Player ReplicationEntity IDs (CMD_RUDP_BIND_PRI = 118) before syncing PRI vars (1900)
    if include_all_bots && total > 0 {
        let mut bindings = Vec::with_capacity(total);
        for idx in 0..total {
            let slot = (idx as u32) + 1;
            let packed_pid = pack_player_id(slot as u8, slot);
            bindings.push((packed_pid, 1u8, packed_pid)); // 1 = EPRI_ENTITY_TAG_PLAYER
        }
        let bind_pkt = sess.make_reliable_packet(CMD_RUDP_BIND_PRI, &serialize_bind_pri(&bindings));
        let _ = udp_sock.send_to(&bind_pkt, peer).await;
    }

    for idx in 0..limit {
        let slot = (idx as u32) + 1;
        let packed_pid = pack_player_id(slot as u8, slot);
        let hp = room.participants[idx].hp;
        let pri_pkt = sess.make_var_reliable_packet(
            CMD_RUDP_VAR_SYNC_PRI_DATA,
            &serialize_pri_player_hp(packed_pid, hp, 200),
        );
        let _ = udp_sock.send_to(&pri_pkt, peer).await;
    }
    let alive_now = room.participants.iter().filter(|p| p.alive).count() as u8;
    let gri_pkt = sess.make_var_reliable_packet(
        CMD_RUDP_VAR_SYNC_GRI_DATA,
        &serialize_gri_alive_count(alive_now),
    );
    let _ = udp_sock.send_to(&gri_pkt, peer).await;

    // Activate 3D scene entities for ALL 50 players (human + 49 bots) via CMD_RUDP_SYNC_SCENE_INFO (116)
    if include_all_bots {
        for idx in 0..total {
            let slot = (idx as u32) + 1;
            let packed_pid = pack_player_id(slot as u8, slot);
            let sc_pkt = sess.make_reliable_packet(
                CMD_RUDP_SYNC_SCENE_INFO,
                &serialize_sync_scene_info(packed_pid, true),
            );
            let _ = udp_sock.send_to(&sc_pkt, peer).await;
        }
    }
}

/// Exact binary layout of OB37 `message.OOAFJKADHIK` (`CMD_RUDP_SYNC_SCENE_INFO = 116`):
/// `u32 player_id` + `bool active`.
pub fn serialize_sync_scene_info(player_id: u32, active: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(5);
    out.extend_from_slice(&player_id.to_le_bytes());
    out.push(if active { 1 } else { 0 });
    out
}

/// Exact binary layout of OB37 `message.KGOHADAMBLI` (`CMD_RUDP_SAFE_ZONE_CHANGE = 117`),
/// verified against `0x3fca82c`.
pub fn serialize_safe_zone_change(
    stage: u8,
    cur_center_cm: (i32, i32),
    cur_radius_cm: u32,
    next_center_cm: (i32, i32),
    next_radius_cm: u32,
    state: u8,
    start_time_s: u32,
    duration_s: u32,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(36);
    out.push(stage);
    out.extend_from_slice(&cur_center_cm.0.to_le_bytes());
    out.extend_from_slice(&cur_center_cm.1.to_le_bytes());
    out.extend_from_slice(&cur_radius_cm.to_le_bytes());
    out.extend_from_slice(&next_center_cm.0.to_le_bytes());
    out.extend_from_slice(&next_center_cm.1.to_le_bytes());
    out.extend_from_slice(&next_radius_cm.to_le_bytes());
    out.push(state);
    out.extend_from_slice(&start_time_s.to_le_bytes());
    out.extend_from_slice(&duration_s.to_le_bytes());
    out.push(0); // AMKLNAFHBBC
    out.push(0); // EEHCBPBCLPB
    out
}

/// Exact binary layout of OB37 `message.CEJMAIHOFMM` (`CMD_UDP_PLAYER_STATE_SYNC = 2001` S2C Batch),
/// verified against `CEJMAIHOFMM.UnSerialize` @ `0x43284e8`, `CIBBLFMOMLK.UnSerialize` @ `0x432b8b8`,
/// `PushPlayerSyncedStateData` @ `0x21a581c`, and `Player.LBCGDBDLEKI` @ `0x21a4d68`:
/// - `DHJHFGKPCMC` (`u8`) = 8-bit player slot (`PHAFNFOFFDB`, matches `MatchGame.NIEBEGJADLC` key `2..=50`)
/// - `CCDDHEBKMGD` (`HJLNLDIMIMK`, `/ 100.0f`) = unit horizontal **forward vector** `(sin(yaw), 0, cos(yaw))`
///   passed directly into `Quaternion.LookRotation(forward, Vector3.up)` @ `0x21a5a34`!
/// - `BPAOAHJCOKA` (`NIMNMPMEICG`, `/ 100.0f`) = horizontal movement vector `(vx, vz)` driving running leg animation
/// - `GHGCGGOLKIP` (`u8`) = `PKCEFACBDMP` (`0 = EPHYSXSTATE_WALKING`, `2 = PARACHUTING`, `3 = ONBOARD`, `4 = SKYDIVING`)
/// - `KIFHHPBIOHK` (`u8`) = `FBCAHNCLMDC` (`0 = EPHYSXPOSE_STANDING`)
/// - `IABJNDBNDBK` (`u16`) = `LevelMovePlatform` ObjectID (`0` = world-space movement)
/// - `CEDJCPLOLNE` (`u32`) = strictly increasing sequence number (dropped at `0x21a4e40` if `<= last_seq`)
pub fn serialize_player_state_batch(
    server_tick: i32,
    seq: u32,
    bots: &[(u8, &MatchParticipant)],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(11 + bots.len() * 39);
    out.extend_from_slice(&server_tick.to_le_bytes()); // EGOMKONIBMP
    out.extend_from_slice(&(bots.len() as i16).to_le_bytes()); // List<CIBBLFMOMLK> count
    for &(pid, p) in bots {
        out.push(pid); // DHJHFGKPCMC: player_id slot (u8, 2..=50)
        write_vec3i(
            &mut out,
            (p.pos_x * 100.0) as i32,
            (p.pos_y * 100.0) as i32,
            (p.pos_z * 100.0) as i32,
        );
        // Unit horizontal forward vector scaled by 100 (IBJEJADAJMN divides by 100.0f @ 0x5312768)
        let rad = p.yaw_deg.to_radians();
        let fwd_x = (rad.sin() * 100.0).round() as i16;
        let fwd_z = (rad.cos() * 100.0).round() as i16;
        write_vec3s(&mut out, fwd_x, 0, fwd_z); // CCDDHEBKMGD: upright forward vector for LookRotation
        // Horizontal movement vector scaled by 100 (OFALLPCEHGF divides by 100.0f @ 0x5312768)
        let move_x = (p.vel_x * 100.0).clamp(-30000.0, 30000.0) as i16;
        let move_z = (p.vel_z * 100.0).clamp(-30000.0, 30000.0) as i16;
        out.extend_from_slice(&move_x.to_le_bytes()); // BPAOAHJCOKA.x (NIMNMPMEICG)
        out.extend_from_slice(&move_z.to_le_bytes()); // BPAOAHJCOKA.z (NIMNMPMEICG)
        write_vec3s(
            &mut out,
            move_x,
            (p.vel_y * 100.0).clamp(-30000.0, 30000.0) as i16,
            move_z,
        ); // LMNBBBCKMGB: velocity
        out.push(p.physx_state); // GHGCGGOLKIP: EPHYSXSTATE_*
        out.push(0); // KIFHHPBIOHK: EPHYSXPOSE_STANDING = 0
        write_vec3s(&mut out, fwd_x, 0, fwd_z); // NOHHMEBGHKK: upright aim forward vector
        out.extend_from_slice(&0u16.to_le_bytes()); // IABJNDBNDBK: LevelMovePlatform ObjectID (0 = world space)
    }
    out.push(0); // CIILMLJIDBJ
    out.extend_from_slice(&seq.to_le_bytes()); // CEDJCPLOLNE
    out
}

/// Exact binary layout of OB37 `message.INMIMMDMPFM` (`CMD_RUDP_ADD_PICKUP = 114`)
/// with inline `HDKLAINPKEP`.
pub fn serialize_add_pickup(
    pickup_uid: u32,
    item_id: u32,
    count: u32,
    pos_cm: (i32, i32, i32),
) -> Vec<u8> {
    let mut out = Vec::with_capacity(48);
    // Inline HDKLAINPKEP
    out.extend_from_slice(&pickup_uid.to_le_bytes()); // DGLCOGJJFMI
    out.extend_from_slice(&item_id.to_le_bytes()); // PIAAFCGBIAA
    out.extend_from_slice(&count.to_le_bytes()); // HFPGENNDGME
    out.extend_from_slice(&0u16.to_le_bytes()); // KMDFKJNCDNI
    out.extend_from_slice(&0u16.to_le_bytes()); // KFCDGPFPBEO
    out.extend_from_slice(&0u32.to_le_bytes()); // ADCFAEPFDND
    out.push(0); // KGAJJIFBBGD
    out.extend_from_slice(&0u32.to_le_bytes()); // GIFELBMJIBA
    // Position & tail of INMIMMDMPFM
    write_vec3i(&mut out, pos_cm.0, pos_cm.1, pos_cm.2);
    out.push(0); // LFNKFFLPPFF
    out.push(0); // MJHGNJLONGO
    out.extend_from_slice(&0u16.to_le_bytes()); // IABJNDBNDBK
    out.extend_from_slice(&0u32.to_le_bytes()); // JIPJFMNJIKM
    out
}

/// Exact binary layout of OB37 `message.OGCHKCGKGKN` (`CMD_RUDP_DEAD = 107`).
pub fn serialize_player_dead(
    victim_id: u32,
    killer_id: u32,
    killer_name: &str,
    weapon_id: i32,
    death_pos_cm: (i32, i32, i32),
) -> Vec<u8> {
    let mut out = Vec::with_capacity(72 + killer_name.len());
    out.extend_from_slice(&victim_id.to_le_bytes()); // IHAAMHPPLMG
    out.extend_from_slice(&killer_id.to_le_bytes()); // MINLJOJIILD
    write_i32_string(&mut out, killer_name); // KHMNHFPKMBH
    out.extend_from_slice(&weapon_id.to_le_bytes()); // PIAMIOFEBKF
    out.push(0); // ODCJPCEJHPK (hit_part)
    write_vec3i(&mut out, death_pos_cm.0, death_pos_cm.1, death_pos_cm.2);
    out.extend_from_slice(&0u32.to_le_bytes()); // CLOBKOJFKFK
    out.extend_from_slice(&0u16.to_le_bytes()); // IFIDKJLBGBH
    out.push(0); // BPHMFOOLLLP
    out.extend_from_slice(&0u32.to_le_bytes()); // GAPBDHBOCBE
    out.push(0); // EODDKBKMIHI
    out.push(0); // KMOPGGEBJEF
    out.extend_from_slice(&[0u8; 6]); // JPIGJLIALFD..OKNJMHMBDNB
    out.extend_from_slice(&0u32.to_le_bytes()); // IAGFEBNBHLI
    out.extend_from_slice(&0u32.to_le_bytes()); // NPLIINOLPLI
    out.extend_from_slice(&0u32.to_le_bytes()); // JMKNNLFHFJC
    out.push(0); // LCGMJMHJLNA
    out.extend_from_slice(&0i32.to_le_bytes()); // HPIEGIAICML
    out.extend_from_slice(&0i16.to_le_bytes()); // List<FMOBGPBJGGG> (empty)
    out
}

fn hex_preview(data: &[u8], max: usize) -> String {
    let mut s = data
        .iter()
        .take(max)
        .map(|b| format!("{:02x}", b))
        .collect::<Vec<_>>()
        .join(" ");
    if data.len() > max {
        s.push_str(" ...");
    }
    s
}

pub async fn run(addr: &str, matches: MatchRegistry) -> std::io::Result<()> {
    let udp = Arc::new(UdpSocket::bind(addr).await?);
    let tcp = TcpListener::bind(addr).await?;
    tracing::info!("Game server listening on UDP+TCP {}", addr);

    let udp_matches = matches.clone();
    let udp_sock = udp.clone();
    let udp_task = tokio::spawn(async move {
        let mut buf = [0u8; 4096];
        let mut sessions: HashMap<SocketAddr, PeerSession> = HashMap::new();
        // 20 Hz (50ms) simulation & 2001 state broadcast for smooth remote bot interpolation
        let mut sim_interval = tokio::time::interval(Duration::from_millis(50));
        let mut sim_tick: u32 = 0;

        loop {
            tokio::select! {
                _ = sim_interval.tick() => {
                    sim_tick = sim_tick.wrapping_add(1);
                    if sessions.is_empty() {
                        continue;
                    }
                    let mut map = udp_matches.lock().await;
                    let mut transitioned: Vec<(u64, MatchPhase)> = Vec::new();
                    for room in map.values_mut() {
                        if let Some(new_phase) = room.advance_phase_if_ready() {
                            match new_phase {
                                MatchPhase::InPlane => {
                                    tracing::info!(
                                        "[Match {}] Phase -> InPlane (50 players boarding, route ({:.0},{:.0}) -> ({:.0},{:.0}) alt={:.0}m)",
                                        room.match_id,
                                        room.plane_route.start_x,
                                        room.plane_route.start_z,
                                        room.plane_route.end_x,
                                        room.plane_route.end_z,
                                        room.plane_route.altitude
                                    );
                                }
                                MatchPhase::Battle => {
                                    tracing::info!(
                                        "[Match {}] Phase -> Battle (plane finished, {} bots deployed across Bermuda)",
                                        room.match_id,
                                        room.bot_count()
                                    );
                                }
                                MatchPhase::WaitingIsland => {}
                            }
                            transitioned.push((room.match_id, new_phase));
                        }
                        room.step_simulation(0.05);
                    }

                    // Push phase transitions, 20Hz bot movement batches, and 1Hz PRI/GRI refresh
                    for (&peer, sess) in sessions.iter_mut() {
                        if !sess.joined {
                            continue;
                        }
                        let Some(room) = map.get(&sess.match_id) else {
                            continue;
                        };

                        // Phase transition packets
                        for &(mid, new_phase) in &transitioned {
                            if mid != sess.match_id {
                                continue;
                            }
                            match new_phase {
                                MatchPhase::InPlane => {
                                    let bs_payload = serialize_battle_start(room.match_id, 0);
                                    let bs_pkt = sess.make_reliable_packet(
                                        CMD_RUDP_BATTLE_START,
                                        &bs_payload,
                                    );
                                    let _ = udp_sock.send_to(&bs_pkt, peer).await;

                                    let sc_pkt = sess.make_reliable_packet(
                                        CMD_RUDP_SYNC_SCENE_INFO,
                                        &serialize_sync_scene_info(pack_player_id(1, 1), true),
                                    );
                                    let _ = udp_sock.send_to(&sc_pkt, peer).await;

                                    let alive_now = room.participants.iter().filter(|p| p.alive).count() as u8;
                                    let gri_pkt = sess.make_var_reliable_packet(
                                        CMD_RUDP_VAR_SYNC_GRI_DATA,
                                        &serialize_gri_alive_count(alive_now),
                                    );
                                    let _ = udp_sock.send_to(&gri_pkt, peer).await;

                                    let sz_pkt = sess.make_reliable_packet(
                                        CMD_RUDP_SAFE_ZONE_CHANGE,
                                        &serialize_safe_zone_change(
                                            1,
                                            (0, 0),
                                            70_000,
                                            (0, 0),
                                            45_000,
                                            0,
                                            room.created_at.elapsed().as_secs() as u32,
                                            120,
                                        ),
                                    );
                                    let _ = udp_sock.send_to(&sz_pkt, peer).await;

                                    // Spawn starter ground loot across Bermuda POIs (AK, M4A1, MP40, Medkit, Vest)
                                    let loot_table: &[(u32, u32, (i32, i32, i32))] = &[
                                        (101001, 1, (500, 1200, 500)),
                                        (101002, 1, (-800, 1200, 600)),
                                        (102001, 1, (1200, 1200, -400)),
                                        (200001, 3, (300, 1200, -500)),
                                        (202001, 1, (-400, 1200, -700)),
                                    ];
                                    for (i, &(item_id, cnt, pos)) in loot_table.iter().enumerate() {
                                        let lp = serialize_add_pickup(1000 + i as u32, item_id, cnt, pos);
                                        let pkt = sess.make_reliable_packet(CMD_RUDP_ADD_PICKUP, &lp);
                                        let _ = udp_sock.send_to(&pkt, peer).await;
                                    }
                                    tracing::info!(
                                        "[GameUDP] -> InPlane packets sent (BATTLE_START + SYNC_SCENE_INFO + SAFE_ZONE + {} pickups)",
                                        loot_table.len()
                                    );
                                }
                                MatchPhase::Battle => {
                                    let sz_pkt = sess.make_reliable_packet(
                                        CMD_RUDP_SAFE_ZONE_CHANGE,
                                        &serialize_safe_zone_change(
                                            1,
                                            (0, 0),
                                            70_000,
                                            (0, 0),
                                            45_000,
                                            1, // shrinking
                                            room.created_at.elapsed().as_secs() as u32,
                                            90,
                                        ),
                                    );
                                    let _ = udp_sock.send_to(&sz_pkt, peer).await;
                                }
                                MatchPhase::WaitingIsland => {}
                            }
                        }

                        // Note: Do NOT spam CMD_UDP_SYNC_SERVER_TIME (2000) during InPlane/Battle!
                        // GLNOINIGEOO @ 0x1b97e2c calls KPDKKHAINBH(OPOOLADONDN), which overwrites
                        // KOMMANDCOCL = TimeService.m_TickCount - OPOOLADONDN. Initial KPDKKHAINBH(0)
                        // on RUDP_PLAYER_JOIN (101) already anchors CurrentServerTime() = 0.0s, and
                        // TimeService.UpdateTime() advances m_TickCount smoothly every FixedUpdate frame.
                        // 1 Hz PRI/GRI refresh (every 20 ticks at 20 Hz)
                        if sim_tick % 20 == 0 {
                            send_pri_gri_sync(sess, room, &udp_sock, peer, false).await;
                        }

                        // 20 Hz bot movement broadcast in batches of 16 (CMD_UDP_PLAYER_STATE_SYNC = 2001)
                        let alive_bots: Vec<(u8, &MatchParticipant)> = room
                            .participants
                            .iter()
                            .enumerate()
                            .skip(1) // skip local human player (idx 0)
                            .filter(|(_, p)| p.alive)
                            .map(|(idx, p)| ((idx + 1) as u8, p))
                            .collect();
                        let match_time_secs = room.battle_elapsed_secs() as i32;
                        let sync_seq = sess.next_state_sync_seq;
                        sess.next_state_sync_seq = sess.next_state_sync_seq.wrapping_add(1).max(1);
                        if sess.logged_2001_phase != Some(room.phase) {
                            sess.logged_2001_phase = Some(room.phase);
                            if let Some(&(bid, b)) = alive_bots.first() {
                                tracing::info!(
                                    "[GameUDP] -> Streaming 20Hz 2001 batches to {} (phase={:?}, tea={}, seq={}, bots={}, sample bot #{} at ({:.1},{:.1},{:.1}) state={})",
                                    peer,
                                    room.phase,
                                    sess.tea_key.is_some(),
                                    sync_seq,
                                    alive_bots.len(),
                                    bid,
                                    b.pos_x,
                                    b.pos_y,
                                    b.pos_z,
                                    b.physx_state
                                );
                            }
                        }
                        for chunk in alive_bots.chunks(16) {
                            let batch = serialize_player_state_batch(match_time_secs, sync_seq, chunk);
                            let pkt = sess.make_unreliable_packet(CMD_UDP_PLAYER_STATE_SYNC, &batch);
                            let _ = udp_sock.send_to(&pkt, peer).await;
                        }
                    }
                }
                recv = udp_sock.recv_from(&mut buf) => match recv {
                Ok((n, peer)) => {
                    let raw = &buf[..n];
                    let Some(pkt) = UdpMsgPacket::parse(raw) else {
                        tracing::info!(
                            "[GameUDP] raw {} ({} bytes): {}",
                            peer,
                            n,
                            hex_preview(raw, 48)
                        );
                        continue;
                    };

                    match pkt.cmd {
                        CMD_UDP_HELLO => {
                            let calc_crc = crc7(&raw[2..]);
                            // Bind peer to the most recently created Bermuda match room (or default)
                            let (match_id, secret, bot_count) = {
                                let map = udp_matches.lock().await;
                                if let Some(room) =
                                    map.values().max_by_key(|r| r.created_at)
                                {
                                    (room.match_id, room.secret.clone(), room.bot_count())
                                } else {
                                    (
                                        100001,
                                        "0123456789abcdef00000000000186a1".to_string(),
                                        49,
                                    )
                                }
                            };
                            let tea_key = hex_to_key16(&secret);
                            let dec_info = if (pkt.flags & UDP_FLAG_ENCRYPTION) != 0 {
                                match tea_key.and_then(|k| qq_tea_decrypt(&pkt.data, &k)) {
                                    Some(plain) => format!(
                                        "tea_ok({}B: {})",
                                        plain.len(),
                                        hex_preview(&plain, 32)
                                    ),
                                    None => "tea_fail".to_string(),
                                }
                            } else {
                                format!("plain({}B)", pkt.data.len())
                            };
                            tracing::info!(
                                "[GameUDP] HELLO from {} ({}B): crc=0x{:02x}(calc=0x{:02x}) opt={} cmd={} seq={} ord={} flags=0x{:02x} data={}B [{}]",
                                peer,
                                raw.len(),
                                pkt.crc7,
                                calc_crc,
                                pkt.send_option,
                                pkt.cmd,
                                pkt.sequence_id,
                                pkt.order_id,
                                pkt.flags,
                                pkt.data.len(),
                                dec_info
                            );

                            // Replace any stale UDP socket (e.g. WaitingIsland 1st socket) bound to this match
                            sessions.retain(|&addr, s| addr == peer || s.match_id != match_id);
                            sessions.insert(
                                peer,
                                PeerSession {
                                    match_id,
                                    session_key: secret.clone(),
                                    tea_key,
                                    last_seq: 0,
                                    next_server_seq: 1,
                                    next_server_order: 0, // UDPReliableTracking.m_RequiredOrderID starts at 0!
                                    next_state_sync_seq: 1,
                                    joined: false,
                                    scene_synced: false,
                                    logged_2001_phase: None,
                                },
                            );
                            let res = build_hello_res(&secret, 0, 0);
                            let _ = udp_sock.send_to(&res, peer).await;
                            tracing::info!(
                                "[GameUDP] -> S2C_Hello_Res ({}B, match_id={}, players=1+{}bots): {}",
                                res.len(),
                                match_id,
                                bot_count,
                                hex_preview(&res, res.len())
                            );
                        }
                        CMD_UDP_PING => {
                            let plain = if (pkt.flags & UDP_FLAG_ENCRYPTION) != 0 {
                                sessions
                                    .get(&peer)
                                    .and_then(|s| s.tea_key)
                                    .and_then(|k| qq_tea_decrypt(&pkt.data, &k))
                                    .unwrap_or_else(|| pkt.data.clone())
                            } else {
                                pkt.data.clone()
                            };
                            let tick = if plain.len() >= 4 {
                                i32::from_le_bytes([plain[0], plain[1], plain[2], plain[3]])
                            } else {
                                0
                            };
                            let res = build_ping_res(tick);
                            let _ = udp_sock.send_to(&res, peer).await;
                            tracing::trace!(
                                "[GameUDP] PING from {} tick={} flags=0x{:02x} -> PONG",
                                peer,
                                tick,
                                pkt.flags
                            );
                        }
                        CMD_UDP_ACK => {
                            let (ack, bits) = if pkt.data.len() >= 6 {
                                (
                                    u16::from_le_bytes([pkt.data[0], pkt.data[1]]),
                                    u32::from_le_bytes([
                                        pkt.data[2],
                                        pkt.data[3],
                                        pkt.data[4],
                                        pkt.data[5],
                                    ]),
                                )
                            } else {
                                (0, 0)
                            };
                            tracing::trace!(
                                "[GameUDP] ACK from {} ack={} bits=0x{:08x}",
                                peer,
                                ack,
                                bits
                            );
                        }
                        CMD_UDP_BYEBYE => {
                            if let Some(sess) = sessions.remove(&peer) {
                                tracing::info!(
                                    "[GameUDP] BYEBYE from {} (match_id={}, key={})",
                                    peer,
                                    sess.match_id,
                                    sess.session_key
                                );
                            }
                        }
                        CMD_UDP_LONGTIMENOSEE => {
                            tracing::info!("[GameUDP] LONGTIMENOSEE from {}", peer);
                        }
                        CMD_RUDP_JOIN_MATCH_POST => {
                            let ack = build_ack_res(pkt.sequence_id, 1);
                            let _ = udp_sock.send_to(&ack, peer).await;

                            let plain = if (pkt.flags & UDP_FLAG_ENCRYPTION) != 0 {
                                sessions
                                    .get(&peer)
                                    .and_then(|s| s.tea_key)
                                    .and_then(|k| qq_tea_decrypt(&pkt.data, &k))
                                    .unwrap_or_else(|| pkt.data.clone())
                            } else {
                                pkt.data.clone()
                            };

                            let req_account_id = if plain.len() >= 8 {
                                u64::from_le_bytes(plain[0..8].try_into().unwrap())
                            } else {
                                100000001
                            };
                            let req_match_id = if plain.len() >= 16 {
                                u64::from_le_bytes(plain[8..16].try_into().unwrap())
                            } else {
                                sessions.get(&peer).map(|s| s.match_id).unwrap_or(100001)
                            };

                            tracing::info!(
                                "[GameUDP] JOIN_MATCH_POST (cmd=448) from {} seq={} ord={} account_id={} match_id={} plain={}B",
                                peer,
                                pkt.sequence_id,
                                pkt.order_id,
                                req_account_id,
                                req_match_id,
                                plain.len()
                            );

                            let already_joined = sessions.get(&peer).map(|s| s.joined).unwrap_or(false);
                            if !already_joined {
                                let room_opt = {
                                    let mut map = udp_matches.lock().await;
                                    let key = if map.contains_key(&req_match_id) {
                                        Some(req_match_id)
                                    } else {
                                        map.values().max_by_key(|r| r.created_at).map(|r| r.match_id)
                                    };
                                    key.and_then(|k| {
                                        let r = map.get_mut(&k)?;
                                        // When the 2nd UDP socket joins the Battle scene in InPlane,
                                        // reset the plane timer to t=0 so the plane starts at route start!
                                        if r.phase == MatchPhase::InPlane {
                                            r.reset_battle_timer();
                                        }
                                        Some(r.clone())
                                    })
                                };

                                if let (Some(sess), Some(room)) = (sessions.get_mut(&peer), room_opt) {
                                    sess.last_seq = pkt.sequence_id;
                                    sess.joined = true;

                                    // 1. Send CMD_RUDP_JOIN_MATCH (100) — LGIGCGIDOKP
                                    let local_pid = pack_player_id(1, 1);
                                    let join_payload = serialize_join_match_res(&room, local_pid);
                                    let join_pkt = sess.make_reliable_packet(
                                        CMD_RUDP_JOIN_MATCH,
                                        &join_payload,
                                    );
                                    let _ = udp_sock.send_to(&join_pkt, peer).await;
                                    tracing::info!(
                                        "[GameUDP] -> RUDP_JOIN_MATCH (cmd=100, phase={:?}, local_pid=0x{:08x}, match_id={}, map={}, plane=({:.0},{:.0})->({:.0},{:.0}))",
                                        room.phase,
                                        local_pid,
                                        room.match_id,
                                        room.map_id,
                                        room.plane_route.start_x,
                                        room.plane_route.start_z,
                                        room.plane_route.end_x,
                                        room.plane_route.end_z
                                    );

                                    // 2. Send CMD_RUDP_PLAYER_JOIN (101) — GKBDLJFGGMI for all 50 players
                                    let total = room.participants.len();
                                    let in_plane = room.phase != MatchPhase::WaitingIsland;
                                    let (px, py, pz, _) = room.plane_position();
                                    for (idx, part) in room.participants.iter().enumerate() {
                                        let slot = (idx as u32) + 1;
                                        let team_slot = slot as u8;
                                        let packed_pid = pack_player_id(team_slot, slot);
                                        let (pos_cm, physx) = if in_plane {
                                            (
                                                (
                                                    (px * 100.0) as i32,
                                                    (py * 100.0) as i32,
                                                    (pz * 100.0) as i32,
                                                ),
                                                crate::bots::PHYSX_ONBOARD,
                                            )
                                        } else {
                                            (
                                                (
                                                    (part.pos_x * 100.0) as i32,
                                                    (part.pos_y * 100.0) as i32,
                                                    (part.pos_z * 100.0) as i32,
                                                ),
                                                crate::bots::PHYSX_WALKING,
                                            )
                                        };

                                        let mut p_copy = part.clone();
                                        if idx == 0 && req_account_id != 0 {
                                            p_copy.account_id = req_account_id;
                                        }
                                        let p_payload = serialize_player_join(
                                            &p_copy,
                                            packed_pid,
                                            team_slot,
                                            pos_cm,
                                            physx,
                                        );
                                        let p_pkt = sess.make_reliable_packet(
                                            CMD_RUDP_PLAYER_JOIN,
                                            &p_payload,
                                        );
                                        let _ = udp_sock.send_to(&p_pkt, peer).await;
                                    }
                                    tracing::info!(
                                        "[GameUDP] -> RUDP_PLAYER_JOIN (cmd=101) sent for {} players (1 human + {} bots, in_plane={})",
                                        total,
                                        room.bot_count(),
                                        in_plane
                                    );

                                    // 3. Send CMD_RUDP_JOIN_MATCH_FINISHED (130) — LGBENPIAFIN (fires JOIN_MATCH_FINISHED = 10)
                                    let fin_payload = serialize_join_match_finished();
                                    let fin_pkt = sess.make_reliable_packet(
                                        CMD_RUDP_JOIN_MATCH_FINISHED,
                                        &fin_payload,
                                    );
                                    let _ = udp_sock.send_to(&fin_pkt, peer).await;

                                    // 4-5. Send BIND_PRI (118) + PRI HP 200/200 (1900) + GRI AlivePlayerCount (1901) + SYNC_SCENE_INFO (116 x50)
                                    send_pri_gri_sync(sess, &room, &udp_sock, peer, true).await;

                                    // 6. Send initial server time sync (2000, initial tick = 0, TEA-encrypted) & safe zone (117)
                                    let time_pkt = sess.make_unreliable_packet(
                                        CMD_UDP_SYNC_SERVER_TIME,
                                        &serialize_sync_server_time(0),
                                    );
                                    let _ = udp_sock.send_to(&time_pkt, peer).await;

                                    let sz_pkt = sess.make_reliable_packet(
                                        CMD_RUDP_SAFE_ZONE_CHANGE,
                                        &serialize_safe_zone_change(
                                            1,
                                            (0, 0),
                                            70_000,
                                            (0, 0),
                                            45_000,
                                            0,
                                            0,
                                            120,
                                        ),
                                    );
                                    let _ = udp_sock.send_to(&sz_pkt, peer).await;

                                    tracing::info!(
                                        "[GameUDP] -> FINISHED (130) + PRI_HP=200/200 (1900 x{}) + GRI_ALIVE={} (1901) + SYNC_TIME (2000) + SAFE_ZONE (117)",
                                        total,
                                        total
                                    );
                                }
                            }
                        }
                        CMD_UDP_SYNC_SERVER_TIME => {
                            tracing::trace!("[GameUDP] C2S SYNC_SERVER_TIME ({}B)", pkt.data.len());
                        }
                        CMD_RUDP_CLIENT_CLOTHES | CMD_RUDP_MANUAL_ZONE_ENTEROREXIT => {
                            if UdpMsgPacket::is_reliable(pkt.cmd, pkt.send_option) {
                                let ack = build_ack_res(pkt.sequence_id, 1);
                                let _ = udp_sock.send_to(&ack, peer).await;
                            }
                            if let Some(sess) = sessions.get_mut(&peer) {
                                if !sess.scene_synced {
                                    sess.scene_synced = true;
                                    let room_opt = {
                                        let map = udp_matches.lock().await;
                                        map.get(&sess.match_id).cloned()
                                    };
                                    if let Some(room) = room_opt {
                                        send_pri_gri_sync(sess, &room, &udp_sock, peer, true).await;
                                        tracing::info!(
                                            "[GameUDP] Scene ready cmd={} from {} (1st time) -> re-sent BIND_PRI (118) + PRI HP 200/200 (1900 x{}) + GRI Alive (1901) + SYNC_SCENE_INFO (116 x{})",
                                            pkt.cmd,
                                            peer,
                                            room.participants.len(),
                                            room.participants.len()
                                        );
                                    }
                                } else {
                                    tracing::debug!(
                                        "[GameUDP] Zone/clothes cmd={} from {} (already synced, ACKed)",
                                        pkt.cmd,
                                        peer
                                    );
                                }
                            }
                        }
                        CMD_RUDP_SEND_ANOINFO | CMD_RUDP_SEND_ANOINFOEXT => {
                            let ack = build_ack_res(pkt.sequence_id, 1);
                            let _ = udp_sock.send_to(&ack, peer).await;
                            tracing::debug!(
                                "[GameUDP] ANOINFO (cmd={}) from {} seq={} ({}B)",
                                pkt.cmd,
                                peer,
                                pkt.sequence_id,
                                pkt.data.len()
                            );
                        }
                        CMD_UDP_PLAYER_STATE_SYNC => {
                            // Live 47B FBGFGIOHHLA from human player
                            if pkt.data.len() >= 34 {
                                let x_cm = i32::from_le_bytes(pkt.data[4..8].try_into().unwrap());
                                let y_cm = i32::from_le_bytes(pkt.data[8..12].try_into().unwrap());
                                let z_cm = i32::from_le_bytes(pkt.data[12..16].try_into().unwrap());
                                let physx = pkt.data[32];
                                if let Some(sess) = sessions.get(&peer) {
                                    let mut map = udp_matches.lock().await;
                                    if let Some(room) = map.get_mut(&sess.match_id) {
                                        if let Some(human) = room.participants.first_mut() {
                                            let prev_physx = human.physx_state;
                                            human.pos_x = x_cm as f32 / 100.0;
                                            human.pos_y = y_cm as f32 / 100.0;
                                            human.pos_z = z_cm as f32 / 100.0;
                                            human.physx_state = physx;
                                            if prev_physx != physx {
                                                tracing::info!(
                                                    "[GameUDP] Player state {} -> {} at ({:.1}, {:.1}, {:.1})",
                                                    prev_physx,
                                                    physx,
                                                    human.pos_x,
                                                    human.pos_y,
                                                    human.pos_z
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                            tracing::trace!("[GameUDP] C2S PLAYER_STATE_SYNC ({}B)", pkt.data.len());
                        }
                        CMD_RUDP_START_FIRE | CMD_RUDP_STOP_FIRE => {
                            if UdpMsgPacket::is_reliable(pkt.cmd, pkt.send_option) {
                                let ack = build_ack_res(pkt.sequence_id, 1);
                                let _ = udp_sock.send_to(&ack, peer).await;
                            }
                            tracing::debug!("[GameUDP] FIRE cmd={} from {}", pkt.cmd, peer);
                        }
                        CMD_RUDP_TAKE_DAMAGE => {
                            if UdpMsgPacket::is_reliable(pkt.cmd, pkt.send_option) {
                                let ack = build_ack_res(pkt.sequence_id, 1);
                                let _ = udp_sock.send_to(&ack, peer).await;
                            }
                            let plain = if (pkt.flags & UDP_FLAG_ENCRYPTION) != 0 {
                                sessions
                                    .get(&peer)
                                    .and_then(|s| s.tea_key)
                                    .and_then(|k| qq_tea_decrypt(&pkt.data, &k))
                                    .unwrap_or_else(|| pkt.data.clone())
                            } else {
                                pkt.data.clone()
                            };
                            if plain.len() >= 10 {
                                let target_id = u32::from_le_bytes(plain[0..4].try_into().unwrap());
                                let dmg = u16::from_le_bytes(plain[8..10].try_into().unwrap()).max(35);
                                if let Some(sess) = sessions.get_mut(&peer) {
                                    let (killed, alive_left) = {
                                        let mut map = udp_matches.lock().await;
                                        if let Some(r) = map.get_mut(&sess.match_id) {
                                            let k = r.apply_damage(target_id, 1, dmg);
                                            let a = r.participants.iter().filter(|p| p.alive).count() as u8;
                                            (k, a)
                                        } else {
                                            (None, 0)
                                        }
                                    };
                                    if let Some((victim_id, killer_name, death_pos)) = killed {
                                        let dead_payload = serialize_player_dead(
                                            victim_id,
                                            1,
                                            &killer_name,
                                            101001,
                                            death_pos,
                                        );
                                        let dead_pkt = sess.make_reliable_packet(
                                            CMD_RUDP_DEAD,
                                            &dead_payload,
                                        );
                                        let _ = udp_sock.send_to(&dead_pkt, peer).await;
                                        let gri_pkt = sess.make_var_reliable_packet(
                                            CMD_RUDP_VAR_SYNC_GRI_DATA,
                                            &serialize_gri_alive_count(alive_left),
                                        );
                                        let _ = udp_sock.send_to(&gri_pkt, peer).await;
                                        tracing::info!(
                                            "[GameUDP] Bot #{} eliminated by {} -> sent RUDP_DEAD (107) + GRI_ALIVE={}",
                                            victim_id,
                                            killer_name,
                                            alive_left
                                        );
                                    }
                                }
                            }
                        }
                        cmd => {
                            if UdpMsgPacket::is_reliable(cmd, pkt.send_option) {
                                if let Some(sess) = sessions.get_mut(&peer) {
                                    sess.last_seq = pkt.sequence_id;
                                }
                                let ack = build_ack_res(pkt.sequence_id, 1);
                                let _ = udp_sock.send_to(&ack, peer).await;
                            }
                            let decrypted = if (pkt.flags & UDP_FLAG_ENCRYPTION) != 0 {
                                sessions
                                    .get(&peer)
                                    .and_then(|s| s.tea_key)
                                    .and_then(|k| qq_tea_decrypt(&pkt.data, &k))
                            } else {
                                None
                            };
                            if let Some(plain) = decrypted {
                                tracing::info!(
                                    "[GameUDP] {} cmd={} opt={} seq={} ord={} flags=0x{:02x} plain={}B data={}",
                                    peer,
                                    cmd,
                                    pkt.send_option,
                                    pkt.sequence_id,
                                    pkt.order_id,
                                    pkt.flags,
                                    plain.len(),
                                    hex_preview(&plain, 64)
                                );
                            } else {
                                tracing::info!(
                                    "[GameUDP] {} cmd={} opt={} seq={} ord={} flags=0x{:02x} len={} data={}",
                                    peer,
                                    cmd,
                                    pkt.send_option,
                                    pkt.sequence_id,
                                    pkt.order_id,
                                    pkt.flags,
                                    pkt.data.len(),
                                    hex_preview(&pkt.data, 48)
                                );
                            }
                        }
                    }
                }
                Err(e) => {
                    tracing::warn!("[GameUDP] recv error: {}", e);
                }
            }
            }
        }
    });

    let tcp_task = tokio::spawn(async move {
        loop {
            match tcp.accept().await {
                Ok((mut sock, peer)) => {
                    tracing::info!("[GameTCP] client connected: {}", peer);
                    tokio::spawn(async move {
                        let mut buf = [0u8; 4096];
                        loop {
                            match sock.read(&mut buf).await {
                                Ok(0) => {
                                    tracing::info!("[GameTCP] client disconnected: {}", peer);
                                    break;
                                }
                                Ok(n) => {
                                    tracing::info!(
                                        "[GameTCP] recv {} ({} bytes): {}",
                                        peer,
                                        n,
                                        hex_preview(&buf[..n], 48)
                                    );
                                }
                                Err(e) => {
                                    tracing::warn!("[GameTCP] read error {}: {}", peer, e);
                                    break;
                                }
                            }
                        }
                    });
                }
                Err(e) => {
                    tracing::warn!("[GameTCP] accept error: {}", e);
                }
            }
        }
    });

    let _ = tokio::join!(udp_task, tcp_task);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rudp_hello_and_reliable_roundtrip() {
        let key_str = "0123456789abcdef00000000000caaca";
        let hello = build_hello_res(key_str, 1, 1);
        // 12-byte header + 4-byte i32 len + 32-byte key + 2 order + 2 req + 1 fast_proto = 53 bytes
        assert_eq!(hello.len(), 12 + 4 + key_str.len() + 5);
        let parsed = UdpMsgPacket::parse(&hello).expect("parse hello");
        assert_eq!(parsed.msg_key, UDP_MSG_KEY);
        assert_eq!(parsed.send_option, SEND_OPT_HELLO);
        assert_eq!(parsed.cmd, CMD_UDP_HELLO);
        assert_eq!(parsed.sequence_id, 0);
        assert_eq!(parsed.order_id, 0);
        assert_eq!(parsed.flags, 0);
        assert_eq!(parsed.crc7, crc7(&hello[2..]));
        assert_eq!(
            i32::from_le_bytes([
                parsed.data[0],
                parsed.data[1],
                parsed.data[2],
                parsed.data[3]
            ]),
            key_str.len() as i32
        );
        assert_eq!(&parsed.data[4..4 + key_str.len()], key_str.as_bytes());

        let rel = UdpMsgPacket {
            msg_key: UDP_MSG_KEY,
            crc7: 0,
            send_option: SEND_OPT_RELIABLE,
            cmd: 101,
            sequence_id: 7,
            order_id: 3,
            flags: 0,
            data: vec![1, 2, 3, 4],
        };
        let bytes = rel.serialize();
        let dec = UdpMsgPacket::parse(&bytes).expect("parse reliable");
        assert_eq!(dec.cmd, 101);
        assert_eq!(dec.sequence_id, 7);
        assert_eq!(dec.order_id, 3);
        assert_eq!(dec.data, vec![1, 2, 3, 4]);
    }

    #[test]
    fn live_ob37_udp_hello_parses_and_decrypts() {
        // Exact 28-byte UDP_HELLO captured from live OB37 1.94.1 client
        let raw: [u8; 28] = [
            0x6c, 0x33, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x10, 0x00, 0xf0, 0xc4,
            0x7a, 0xe3, 0xa7, 0xac, 0xb8, 0x0a, 0x4e, 0xc1, 0x52, 0xd1, 0x0d, 0x88, 0x89, 0x5a,
        ];
        let pkt = UdpMsgPacket::parse(&raw).expect("parse live hello");
        assert_eq!(pkt.msg_key, 0x6c);
        assert_eq!(pkt.crc7, 0x33);
        assert_eq!(pkt.crc7, crc7(&raw[2..]));
        assert_eq!(pkt.send_option, SEND_OPT_HELLO);
        assert_eq!(pkt.cmd, CMD_UDP_HELLO);
        assert_eq!(pkt.sequence_id, 0);
        assert_eq!(pkt.order_id, 0);
        assert_eq!(pkt.flags, UDP_FLAG_ENCRYPTION);
        assert_eq!(pkt.data.len(), 16);

        let key = hex_to_key16("0123456789abcdef00000000000caaca").unwrap();
        let plain = qq_tea_decrypt(&pkt.data, &key).expect("tea decrypt");
        assert!(plain.is_empty());

        // Roundtrip encrypt/decrypt check
        let msg = b"bermuda-ob37-test-payload";
        let enc = qq_tea_encrypt(msg, &key);
        let dec = qq_tea_decrypt(&enc, &key).expect("tea roundtrip");
        assert_eq!(dec, msg);
    }

    #[tokio::test]
    async fn join_match_and_player_join_serialize_and_encrypt() {
        let reg = crate::bots::new_registry();
        let room = crate::bots::create_bermuda_match(
            &reg,
            100000001,
            "BermudaPlayer".to_string(),
            203000001,
            902000001,
            901000001,
            vec![],
            1,
            1,
            1,
        )
        .await;
        let key = hex_to_key16(&room.secret).expect("valid 32-char hex secret");
        let mut sess = PeerSession {
            match_id: room.match_id,
            session_key: room.secret.clone(),
            tea_key: Some(key),
            last_seq: 0,
            next_server_seq: 1,
            next_server_order: 0,
            next_state_sync_seq: 1,
            joined: false,
            scene_synced: false,
            logged_2001_phase: None,
        };

        let join_bytes = serialize_join_match_res(&room, 1);
        // Check ERR_NONE = 0 and match_id at offset 4..12
        assert_eq!(u32::from_le_bytes(join_bytes[0..4].try_into().unwrap()), 0);
        assert_eq!(
            u64::from_le_bytes(join_bytes[4..12].try_into().unwrap()),
            room.match_id
        );
        let wire = sess.make_reliable_packet(CMD_RUDP_JOIN_MATCH, &join_bytes);
        let parsed = UdpMsgPacket::parse(&wire).expect("parse join wire");
        assert_eq!(parsed.cmd, CMD_RUDP_JOIN_MATCH);
        assert_eq!(parsed.sequence_id, 1);
        assert_eq!(parsed.order_id, 0);
        assert_eq!(parsed.flags, UDP_FLAG_ENCRYPTION);
        let dec = qq_tea_decrypt(&parsed.data, &key).expect("decrypt join");
        assert_eq!(dec, join_bytes);

        let p0 = &room.participants[0];
        let p_bytes = serialize_player_join(
            p0,
            pack_player_id(1, 1),
            1,
            (0, 1200, 0),
            crate::bots::PHYSX_WALKING,
        );
        assert_eq!(
            u64::from_le_bytes(p_bytes[0..8].try_into().unwrap()),
            100000001
        );
        let p_wire = sess.make_reliable_packet(CMD_RUDP_PLAYER_JOIN, &p_bytes);
        let p_parsed = UdpMsgPacket::parse(&p_wire).expect("parse player join wire");
        assert_eq!(p_parsed.cmd, CMD_RUDP_PLAYER_JOIN);
        assert_eq!(p_parsed.sequence_id, 2);
        assert_eq!(p_parsed.order_id, 1);
        let p_dec = qq_tea_decrypt(&p_parsed.data, &key).expect("decrypt player join");
        assert_eq!(p_dec, p_bytes);

        let fin_bytes = serialize_join_match_finished();
        assert_eq!(fin_bytes, vec![0, 0, 0]);
        let fin_wire = sess.make_reliable_packet(CMD_RUDP_JOIN_MATCH_FINISHED, &fin_bytes);
        let fin_parsed = UdpMsgPacket::parse(&fin_wire).expect("parse fin wire");
        assert_eq!(fin_parsed.cmd, CMD_RUDP_JOIN_MATCH_FINISHED);
        assert_eq!(fin_parsed.sequence_id, 3);
        assert_eq!(fin_parsed.order_id, 2);
    }

    #[tokio::test]
    async fn stage2_bot_simulation_batch_sync_and_combat() {
        let reg = crate::bots::new_registry();
        let mut room = crate::bots::create_bermuda_match(
            &reg,
            100000001,
            "BermudaPlayer".to_string(),
            203000001,
            902000001,
            901000001,
            vec![],
            1,
            1,
            1,
        )
        .await;

        // Step WaitingIsland simulation — bots must immediately move (non-zero velocity)
        let b1_x0 = room.participants[1].pos_x;
        let b1_z0 = room.participants[1].pos_z;
        room.step_simulation(0.2);
        let moved = (room.participants[1].pos_x - b1_x0).hypot(room.participants[1].pos_z - b1_z0);
        assert!(moved > 0.5, "bot #2 should move on first 0.2s tick, moved={}", moved);

        // Verify RUDP_PLAYER_JOIN (101) sets GKBDLJFGGMI.CEDJCPLOLNE = 0 (not packed_pid)
        let bot_join = serialize_player_join(
            &room.participants[1],
            pack_player_id(2, 2),
            2,
            (1500, -6750, 0),
            crate::bots::PHYSX_WALKING,
        );
        // Compute exact byte offset of CEDJCPLOLNE right after inline OGJKHJAFNHB:
        // 8+8+4 + (4+nick) + 12+6+2+1+1+1+2+1+4+4+1+2+1+4+1+1+4+2+2+4+4+1+(4+0)+8+4+2+1 = 99 + nick.len()
        let ced_off = 99 + room.participants[1].nickname.len();
        assert_eq!(
            u32::from_le_bytes(bot_join[ced_off..ced_off + 4].try_into().unwrap()),
            0,
            "GKBDLJFGGMI.CEDJCPLOLNE must be 0u32 so KPDKKHAINBH & last_sync_seq start at 0"
        );

        let bots_slice: Vec<(u8, &MatchParticipant)> = room
            .participants
            .iter()
            .enumerate()
            .skip(1)
            .take(16)
            .map(|(i, p)| ((i + 1) as u8, p))
            .collect();
        let batch = serialize_player_state_batch(1000, 1, &bots_slice);
        // 4B tick + 2B count + 16*39B entries + 1B bool + 4B seq = 635B
        assert_eq!(batch.len(), 4 + 2 + 16 * 39 + 1 + 4);
        // Verify first bot entry: u8 slot=2, upright CCDDHEBKMGD (y==0, horiz len~100), non-zero NIMNMPMEICG, IABJNDBNDBK==0
        assert_eq!(batch[6], 2);
        let fwd_x = i16::from_le_bytes([batch[6 + 13], batch[6 + 14]]);
        let fwd_y = i16::from_le_bytes([batch[6 + 15], batch[6 + 16]]);
        let fwd_z = i16::from_le_bytes([batch[6 + 17], batch[6 + 18]]);
        assert_eq!(fwd_y, 0, "CCDDHEBKMGD forward.y must be 0 so LookRotation keeps bot upright");
        let fwd_len_sq = (fwd_x as i32) * (fwd_x as i32) + (fwd_z as i32) * (fwd_z as i32);
        assert!(
            (9500..=10500).contains(&fwd_len_sq),
            "CCDDHEBKMGD forward vector should be unit*100, got ({},{},{})",
            fwd_x,
            fwd_y,
            fwd_z
        );
        let move_x = i16::from_le_bytes([batch[6 + 19], batch[6 + 20]]);
        let move_z = i16::from_le_bytes([batch[6 + 21], batch[6 + 22]]);
        assert!(
            move_x != 0 || move_z != 0,
            "NIMNMPMEICG movement vector must be non-zero for running leg animation"
        );
        assert_eq!(u16::from_le_bytes([batch[6 + 37], batch[6 + 38]]), 0);
        // Verify WaitingIsland floor height matches live measured -70.6
        assert!((room.participants[1].pos_y - (-70.6)).abs() < 0.01);

        // Verify TEA-encrypted unreliable 8-byte header roundtrip for 2000 & 2001
        let key = hex_to_key16(&room.secret).expect("valid hex key");
        let sess = PeerSession {
            match_id: room.match_id,
            session_key: room.secret.clone(),
            tea_key: Some(key),
            last_seq: 0,
            next_server_seq: 1,
            next_server_order: 0,
            next_state_sync_seq: 1,
            joined: true,
            scene_synced: true,
            logged_2001_phase: None,
        };
        let sync_wire = sess.make_unreliable_packet(CMD_UDP_PLAYER_STATE_SYNC, &batch);
        let sync_pkt = UdpMsgPacket::parse(&sync_wire).expect("parse 2001 wire");
        assert_eq!(sync_pkt.send_option, SEND_OPT_NONE);
        assert_eq!(sync_pkt.cmd, CMD_UDP_PLAYER_STATE_SYNC);
        assert_eq!(sync_pkt.flags, UDP_FLAG_ENCRYPTION);
        let sync_plain = qq_tea_decrypt(&sync_pkt.data, &key).expect("decrypt 2001");
        assert_eq!(sync_plain, batch);

        let time_payload = serialize_sync_server_time(12);
        let time_wire = sess.make_unreliable_packet(CMD_UDP_SYNC_SERVER_TIME, &time_payload);
        let time_pkt = UdpMsgPacket::parse(&time_wire).expect("parse 2000 wire");
        assert_eq!(time_pkt.send_option, SEND_OPT_NONE);
        assert_eq!(time_pkt.cmd, CMD_UDP_SYNC_SERVER_TIME);
        assert_eq!(time_pkt.flags, UDP_FLAG_ENCRYPTION);
        let time_plain = qq_tea_decrypt(&time_pkt.data, &key).expect("decrypt 2000");
        assert_eq!(time_plain, time_payload);

        // Combat: eliminate bot #2 (200 HP)
        assert!(room.apply_damage(2, 1, 100).is_none());
        let killed = room.apply_damage(2, 1, 100).expect("bot #2 killed");
        assert_eq!(killed.0, 2);
        assert_eq!(room.participants[0].kills, 1);
        assert!(!room.participants[1].alive);
        let dead_pkt = serialize_player_dead(killed.0, 1, &killed.1, 101001, killed.2);
        assert!(dead_pkt.len() > 60);

        // BattleStart (JAKKPBMHLAI: i32(0) + u64 match_id + u64 match_id = 20B)
        let bs = serialize_battle_start(room.match_id, room.match_id);
        assert_eq!(bs.len(), 20);
        assert_eq!(u64::from_le_bytes(bs[4..12].try_into().unwrap()), room.match_id);
        assert_eq!(u64::from_le_bytes(bs[12..20].try_into().unwrap()), room.match_id);

        // GRI AlivePlayerCount = 50 (payload_bytes=3, UINT8=1, varID=0, alive=50 -> 5B, NO var_count)
        let gri = serialize_gri_alive_count(50);
        assert_eq!(gri, vec![3, 0, 1, 0, 50]);

        // BIND_PRI (118): i16 count + count * (u32 rep_id, u8 tag=1, u32 player_id)
        let pid1 = pack_player_id(1, 1);
        let bind = serialize_bind_pri(&[(pid1, 1, pid1)]);
        assert_eq!(bind.len(), 11);
        assert_eq!(i16::from_le_bytes(bind[0..2].try_into().unwrap()), 1);
        assert_eq!(u32::from_le_bytes(bind[2..6].try_into().unwrap()), pid1);
        assert_eq!(bind[6], 1);
        assert_eq!(u32::from_le_bytes(bind[7..11].try_into().unwrap()), pid1);

        // PRI Player HP = 200/200 (entity_id=0x01000001, payload_bytes=8, UINT16=3 -> 14B)
        let pri = serialize_pri_player_hp(pid1, 200, 200);
        assert_eq!(pri.len(), 14);
        assert_eq!(u32::from_le_bytes(pri[0..4].try_into().unwrap()), 0x0100_0001);
        assert_eq!(u16::from_le_bytes(pri[4..6].try_into().unwrap()), 8);
        assert_eq!(pri[6], 3); // UINT16
        assert_eq!(pri[7], 0); // EPRI_PLAYER_CUR_HP
        assert_eq!(u16::from_le_bytes(pri[8..10].try_into().unwrap()), 200);
        assert_eq!(pri[10], 3); // UINT16
        assert_eq!(pri[11], 1); // EPRI_PLAYER_MAX_HP
        assert_eq!(u16::from_le_bytes(pri[12..14].try_into().unwrap()), 200);

        // Plane timer starts at 0ms when entering InPlane
        room.phase = MatchPhase::InPlane;
        room.reset_battle_timer();
        assert!(room.battle_elapsed_ms() < 500);
        let (px, _py, pz, t) = room.plane_position();
        assert!(t < 0.05);
        assert!((px - room.plane_route.start_x).abs() < 80.0);
        assert!((pz - room.plane_route.start_z).abs() < 80.0);
    }
}
