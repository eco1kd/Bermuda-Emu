use bytes::BytesMut;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub async fn run(addr: &str) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr).await?;
    tracing::info!("TCP lobby listening on {}", addr);

    loop {
        let (mut socket, peer) = listener.accept().await?;
        tracing::info!("TCP client connected: {}", peer);

        tokio::spawn(async move {
            let mut buf = BytesMut::with_capacity(8192);
            loop {
                let n = match socket.read_buf(&mut buf).await {
                    Ok(0) => {
                        tracing::info!("TCP client disconnected: {}", peer);
                        break;
                    }
                    Ok(n) => n,
                    Err(e) => {
                        tracing::warn!("TCP read error {}: {}", peer, e);
                        break;
                    }
                };

                let chunk = buf.split().freeze();
                let preview_len = chunk.len().min(64);
                let hex: String = chunk[..preview_len]
                    .iter()
                    .map(|b| format!("{:02x}", b))
                    .collect::<Vec<_>>()
                    .join(" ");

                if chunk.len() >= 2 {
                    let pkt_id = u16::from_be_bytes([chunk[0], chunk[1]]);
                    tracing::info!(
                        "TCP recv {} pkt=0x{:04x} ({} bytes): {}{}",
                        peer,
                        pkt_id,
                        n,
                        hex,
                        if chunk.len() > preview_len { " ..." } else { "" }
                    );

                    // OB37 TCP auth packet: 01 00 <4-byte BE length> <payload>
                    if pkt_id == 0x0100 && chunk.len() >= 6 {
                        let payload_len = u32::from_be_bytes([
                            chunk[2], chunk[3], chunk[4], chunk[5],
                        ]);
                        tracing::info!(
                            "TCP OB37 auth (0x0100) from {} payload_len={}",
                            peer,
                            payload_len
                        );
                        let ack: [u8; 6] = [0x01, 0x01, 0x00, 0x00, 0x00, 0x00];
                        if let Err(e) = socket.write_all(&ack).await {
                            tracing::warn!("TCP ack write error {}: {}", peer, e);
                            break;
                        }
                        tracing::info!("TCP sent auth ack (0x0101) to {}", peer);
                    } else if pkt_id == 0x0115 && chunk.len() >= 10 {
                        let uid = u64::from_be_bytes([
                            chunk[2], chunk[3], chunk[4], chunk[5],
                            chunk[6], chunk[7], chunk[8], chunk[9],
                        ]);
                        tracing::info!("TCP auth handshake (0x0115) from {} uid={}", peer, uid);

                        // Send minimal Free Fire TCP auth ack frame (0x0116 + 0-length payload)
                        let ack: [u8; 6] = [0x01, 0x16, 0x00, 0x00, 0x00, 0x00];
                        if let Err(e) = socket.write_all(&ack).await {
                            tracing::warn!("TCP ack write error {}: {}", peer, e);
                            break;
                        }
                        tracing::info!("TCP sent auth ack (0x0116) to {}", peer);
                    }
                } else {
                    tracing::info!("TCP recv {} ({} bytes): {}", peer, n, hex);
                }
            }
        });
    }
}
