<div align="center">

<h1>BERMUDA-EMU</h1>

<p>
  <strong>Local Private Server Emulator for Garena Free Fire 1.94.1 (OB37)</strong><br />
  Written in Rust &middot; Full Lobby, Wardrobe, Caching CDN Proxy &amp; 50-Player Bermuda Battle Royale
</p>

<p>
  <img src="https://img.shields.io/badge/Rust-2021-000000?style=for-the-badge&logo=rust&logoColor=white" alt="Rust 2021" />
  <img src="https://img.shields.io/badge/Client-1.94.1%20(OB37)-1f6feb?style=for-the-badge" alt="Client 1.94.1 OB37" />
  <img src="https://img.shields.io/badge/Protocol-HTTP%20%7C%20TCP%20%7C%20RUDP%20%2B%20TEA-238636?style=for-the-badge" alt="Protocols" />
  <img src="https://img.shields.io/badge/Database-SQLite%20(Bundled)-003B57?style=for-the-badge&logo=sqlite&logoColor=white" alt="SQLite" />
  <img src="https://img.shields.io/badge/Tests-8%2F8%20Passing-2ea043?style=for-the-badge" alt="Tests" />
</p>

</div>

---

## Core Subsystems

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>HTTP Auth, Wardrobe &amp; CDN Proxy</h3>
      <p><code>0.0.0.0:8080</code> &middot; <code>axum 0.7</code> + <code>prost 0.13</code> + <code>reqwest</code></p>
      <ul>
        <li>Full login chain: <code>ver.php</code>, Guest OAuth, AES-128-CBC <code>MajorLogin</code>, <code>GetLoginData</code>, <code>LoginGetDesc</code></li>
        <li>Filtered OB01&ndash;OB32 wearable catalog loaded via <code>LazyLock</code> with full SQLite profile &amp; per-avatar outfit persistence</li>
        <li>Transparent caching CDN proxy (<code>server/cdn_cache/</code>) for <code>optionalclothres</code> skins</li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <h3>TCP Lobby &amp; Matchmaking</h3>
      <p><code>0.0.0.0:9000</code> &middot; <code>tokio</code> + 5-byte framed <code>MessageNotify</code></p>
      <ul>
        <li>Handles OB37 lobby session init, keep-alive, and encrypted <code>MATCHMAKING</code> commands (<code>Proto_GAMEOPENINGINFO</code>, <code>Proto_START</code>, <code>Proto_CANCEL</code>)</li>
        <li>Instant Bermuda Classic Solo match creation (1 human + 49 bots)</li>
        <li>Dispatches <code>MM_SUSS_NTF</code> with valid 32-char hex session secret to trigger battle scene loading</li>
      </ul>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>RUDP / TEA Battle Server</h3>
      <p><code>0.0.0.0:9100</code> &middot; Custom 12-byte RUDP + CRC7 + 16-round LE QQ TEA-CBC</p>
      <ul>
        <li>Complete handshake (<code>UDP_HELLO</code> &rarr; <code>S2C_Hello_Res</code>), <code>UDP_ACK</code>, and <code>UDP_PING</code> keep-alive</li>
        <li>Exact binary serializers verified against OB37 <code>FastBinaryReader</code>: <code>JOIN_MATCH (100)</code>, <code>PLAYER_JOIN (101)</code>, <code>JOIN_MATCH_FINISHED (130)</code>, <code>BATTLE_START (110)</code></li>
        <li>Variable replication support (<code>SEND_OPT_VAR_RELIABLE</code>) for <code>PRI (1900)</code> HP 200/200 and <code>GRI (1901)</code> Alive counter</li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <h3>49-Bot Bermuda BR Engine</h3>
      <p><code>20 Hz</code> simulation loop &middot; <code>bots.rs</code> + <code>game_server.rs</code></p>
      <ul>
        <li>Generates 49 unique bots with valid OB37 clothes, levels, ranks, and drop zones across Bermuda</li>
        <li>Packed Solo <code>IHAAMHPPLMG</code> team IDs (<code>team &lt;&lt; 24 | slot</code>) for 50 independent Solo teams</li>
        <li>Phase state machine (<code>WaitingIsland</code> &rarr; <code>InPlane</code> &rarr; <code>Battle</code>), 20 Hz batched <code>PLAYER_STATE_SYNC (2001)</code>, OB37 binary navigation grid (<code>bermuda_nav.bin</code>) for collision/heightmap, safe zone (<code>117</code>), ground pickups (<code>114</code>), and damage/kill handling (<code>106/107</code>)</li>
      </ul>
    </td>
  </tr>
</table>

---

## Architecture

```mermaid
flowchart LR
    Client["Free Fire 1.94.1 (OB37)<br/>Waydroid (ARM64 / Unity 2018.4.11f1)"]
    Proxy["mitmweb + redirect.py<br/>HTTPS Intercept (:8888)"]
    HTTP["HTTP Auth & CDN Proxy<br/>axum (:8080)"]
    Lobby["TCP Lobby & Matchmaking<br/>tokio (:9000)"]
    Game["Battle Server (RUDP + TEA)<br/>UDP/TCP (:9100)"]
    DB[("SQLite<br/>bermuda.db")]
    CDN[("Local CDN Cache<br/>server/cdn_cache/")]
    Nav["OB37 Binary Nav Grid<br/>bermuda_nav.bin"]
    Reg["MatchRegistry<br/>50-Player Rooms & 20Hz Sim"]

    Client -->|"HTTPS API & Optional CDN"| Proxy
    Proxy -->|"127.0.0.1:8080"| HTTP
    HTTP --> DB
    HTTP --> CDN

    Client -->|"TCP 5-byte Frame"| Lobby
    Lobby --> Reg
    Lobby -->|"MM_SUSS_NTF (IP:9100 + Hex Secret)"| Client

    Client <-->|"RUDP 12B + CRC7 + QQ TEA-CBC"| Game
    Game <--> Reg
    Reg --> Nav
```

---

## Implementation Status

| Subsystem | Scope | Status |
| :--- | :--- | :---: |
| **Auth & Login** | `ver.php`, Guest OAuth, `MajorLogin` (AES-128-CBC), `GetLoginData`, `LoginGetDesc` | ![Done](https://img.shields.io/badge/READY-238636?style=flat-square) |
| **Wardrobe & Persistence** | Filtered OB01&ndash;OB32 catalog, per-avatar outfits, banners, avatars, emotes in SQLite | ![Done](https://img.shields.io/badge/READY-238636?style=flat-square) |
| **Optional Skin CDN** | Transparent `reqwest` proxy with atomic disk caching in `server/cdn_cache/` | ![Done](https://img.shields.io/badge/READY-238636?style=flat-square) |
| **TCP Matchmaking** | Instant Solo Bermuda room creation & `MM_SUSS_NTF` handoff to `:9100` | ![Done](https://img.shields.io/badge/READY-238636?style=flat-square) |
| **RUDP + TEA Transport** | 12-byte header, CRC7, 16-round LE QQ TEA-CBC, `OrderID`/`SequenceID` tracking | ![Done](https://img.shields.io/badge/READY-238636?style=flat-square) |
| **Bermuda Island, Plane & Movement** | 50-player spawn, `BIND_PRI (118)`, `PRI` HP 200/200, `GRI` Alive=50, `BATTLE_START`, parachute drop & free movement across Bermuda | ![Done](https://img.shields.io/badge/READY-238636?style=flat-square) |
| **Bot Sync, Loot & BR Combat** | 20 Hz TEA bot sync (2001), OB37 navmesh collision/heightmap, smooth plane flight (bot AI polish, loot 111 & combat WIP) | ![In Progress](https://img.shields.io/badge/IN%20PROGRESS-d29922?style=flat-square) |

---

## Project Structure

```text
bermuda-emu/
├── redirect.py                  # mitmproxy addon routing Garena/Free Fire HTTPS traffic to :8080
├── scripts/
│   ├── sync_optional_cdn.py     # Optional CDN metadata & bundle helper
│   └── extract_bermuda_nav.py    # Extracts collisions and heights from OBB into BNAV
└── server/
    ├── Cargo.toml               # Rust 2021 dependencies (tokio, axum, prost, rusqlite, reqwest)
    ├── data/
    │   └── bermuda_nav.bin       # Binary OB37 navigation mesh and terrain grid
    └── src/
        ├── main.rs              # Entrypoint: SQLite, MatchRegistry, HTTP :8080, TCP :9000, UDP :9100
        ├── http_auth.rs         # Auth, profile, wardrobe, equipment endpoints & caching CDN proxy
        ├── db.rs                # SQLite schema & persistence for players, outfits, unlocked avatars
        ├── items.rs             # LazyLock wearable item catalog filter (OB01–OB32)
        ├── tcp_lobby.rs         # TCP lobby framing & OB37 matchmaking state machine
        ├── bots.rs              # 49-bot generator, plane route, phase machine & 20Hz simulation
        └── game_server.rs       # RUDP + QQ TEA-CBC battle server, PRI/GRI sync & combat handlers
```

---

## Quick Start (Arch Linux + Waydroid)

### 1. Build & Verify Tests

```bash
cd server
cargo test
```

### 2. Start the Emulator Server

```bash
cd server
cargo run
```

The server listens on:

| Service | Bind Address | Protocol |
| :--- | :--- | :--- |
| HTTP Auth, Wardrobe & CDN | `0.0.0.0:8080` | HTTP/1.1 (`axum`) |
| Lobby & Matchmaking | `0.0.0.0:9000` | TCP (5-byte framed Protobuf) |
| Battle Server | `0.0.0.0:9100` | RUDP + QQ TEA-CBC / TCP |

### 3. Start HTTPS Traffic Redirect Proxy

```bash
mitmweb \
  --listen-port 8888 \
  --set web_port=8082 \
  --set block_global=false \
  --set connection_strategy=lazy \
  -s ~/projects/bermuda-emu/redirect.py
```

Point Waydroid's HTTP proxy to `<host-ip>:8888` with the mitmproxy CA certificate installed. To enable in-game HUD touch controls (joystick, jump, crouch, punch, `EJECT`) with a mouse in Waydroid, enable fake touch for the package and restart the Waydroid session:

```bash
waydroid prop set persist.waydroid.fake_touch "com.dts.freefireth"
```

Then launch **Free Fire 1.94.1 (OB37)**.

---

## Roadmap

- [x] Full OB37 login chain (`ver.php` &rarr; `MajorLogin` &rarr; `GetLoginData` &rarr; `LoginGetDesc`)
- [x] SQLite profile &amp; per-avatar wardrobe persistence + local caching CDN proxy
- [x] TCP matchmaking handoff &amp; RUDP/TEA battle handshake
- [x] 50-player Waiting Island spawn, packed Solo `team_id`, `BIND_PRI (118)` + `PRI` (`UINT16` HP 200/200) &amp; `GRI` (`Alive = 50`) replication
- [x] Battle scene transition (`BATTLE_START`), parachute drop &amp; unlocked local player movement/controls across Bermuda (Hangar &rarr; Clock Tower)
- [x] 20 Hz bot movement sync (`2001`), OB37 navmesh and smooth plane flight timing
- [ ] Fix remaining bot movement/sync edge cases & implement `RUDP_PICKUP_INVENTORY (111)` + weapon combat
- [ ] Implement `RUDP_PICKUP_INVENTORY (111)`, full weapon combat &amp; bot-vs-bot fights
- [ ] Implement `RUDP_MATCH_END (103)` (Booyah screen &amp; return to lobby with match stats)

---

<div align="center">
  <sub>Built for local research, protocol preservation, and offline gameplay experimentation.</sub>
</div>
