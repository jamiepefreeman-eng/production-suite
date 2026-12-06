//! Art-Net 4 on UDP port 6454: ArtDmx (0x5000), ArtPoll (0x2000) and ArtPollReply (0x2100).
//!
//! Universe numbering: the wire carries a 15-bit **port address** = Net (7 bits) · Sub-Net (4) ·
//! Universe (4). Port address 0 is the first universe. Many consoles and nodes label that
//! "Universe 1" (Lightkey and most node web pages count from 1, some count from 0), so the UI shows
//! both the Net/Sub-Net/Universe breakdown and the raw port address.
//!
//! Sockets live in the desktop app (`src-tauri/src/dmx_net.rs`).

use super::UNIVERSE_SIZE;
use std::net::Ipv4Addr;

pub const PORT: u16 = 6454;
const ID: &[u8; 8] = b"Art-Net\0";
pub const OP_POLL: u16 = 0x2000;
pub const OP_POLL_REPLY: u16 = 0x2100;
pub const OP_DMX: u16 = 0x5000;
const PROTOCOL_VERSION: u16 = 14;

/// Net / Sub-Net / Universe of a 15-bit port address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PortAddress {
    pub net: u8,
    pub sub_net: u8,
    pub universe: u8,
}

impl PortAddress {
    pub fn from_u16(p: u16) -> Self {
        Self { net: ((p >> 8) & 0x7F) as u8, sub_net: ((p >> 4) & 0x0F) as u8, universe: (p & 0x0F) as u8 }
    }
    pub fn to_u16(self) -> u16 {
        ((self.net as u16 & 0x7F) << 8) | ((self.sub_net as u16 & 0x0F) << 4) | (self.universe as u16 & 0x0F)
    }
}

fn op(pkt: &[u8]) -> Option<u16> {
    if pkt.len() < 10 || &pkt[0..8] != ID {
        return None;
    }
    Some(u16::from_le_bytes([pkt[8], pkt[9]]))
}

pub fn opcode(pkt: &[u8]) -> Option<u16> {
    op(pkt)
}

/// Build an ArtDmx packet. `port_address` is the 15-bit Net/Sub-Net/Universe.
pub fn build_artdmx(port_address: u16, sequence: u8, data: &[u8]) -> Vec<u8> {
    let mut len = data.len().clamp(2, UNIVERSE_SIZE);
    if len % 2 == 1 {
        len += 1; // length must be even
    }
    let mut p = Vec::with_capacity(18 + len);
    p.extend_from_slice(ID);
    p.extend_from_slice(&OP_DMX.to_le_bytes());
    p.extend_from_slice(&PROTOCOL_VERSION.to_be_bytes());
    p.push(sequence);
    p.push(0); // physical
    p.push((port_address & 0xFF) as u8); // SubUni
    p.push(((port_address >> 8) & 0x7F) as u8); // Net
    p.extend_from_slice(&(len as u16).to_be_bytes());
    for i in 0..len {
        p.push(*data.get(i).unwrap_or(&0));
    }
    p
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArtDmx {
    pub port_address: u16,
    /// 0 = sequencing off; otherwise 1..=255.
    pub sequence: u8,
    pub data: Vec<u8>,
}

/// Parse an ArtDmx packet.
pub fn parse_artdmx(pkt: &[u8]) -> Option<ArtDmx> {
    if pkt.len() < 18 || op(pkt)? != OP_DMX {
        return None;
    }
    let port_address = (pkt[14] as u16) | ((pkt[15] as u16 & 0x7F) << 8);
    let len = u16::from_be_bytes([pkt[16], pkt[17]]) as usize;
    let end = (18 + len).min(pkt.len());
    let mut data = pkt[18..end].to_vec();
    data.resize(UNIVERSE_SIZE, 0);
    Some(ArtDmx { port_address, sequence: pkt[12], data })
}

/// Next ArtDmx sequence number (1..=255; 0 means "off" so it's skipped).
pub fn next_sequence(s: u8) -> u8 {
    if s == 255 {
        1
    } else {
        s + 1
    }
}

/// ArtPoll: every node on the network answers with ArtPollReply (to port 6454 of the sender).
pub fn build_artpoll() -> Vec<u8> {
    let mut p = Vec::with_capacity(14);
    p.extend_from_slice(ID);
    p.extend_from_slice(&OP_POLL.to_le_bytes());
    p.extend_from_slice(&PROTOCOL_VERSION.to_be_bytes());
    p.push(0); // Flags: reply only when polled
    p.push(0); // DiagPriority
    p
}

/// A node that answered ArtPoll.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ArtNode {
    pub ip: String,
    pub short_name: String,
    pub long_name: String,
    pub report: String,
    /// Output ports' 15-bit port addresses (what this node turns into DMX).
    pub outputs: Vec<u16>,
    /// Input ports' port addresses (DMX it sends onto the network).
    pub inputs: Vec<u16>,
    /// Several replies from one IP (bind index 2+) = more ports on the same box.
    pub bind_index: u8,
}

fn cstr(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).trim().to_string()
}

/// Parse an ArtPollReply (Art-Net 4 layout).
pub fn parse_artpollreply(pkt: &[u8]) -> Option<ArtNode> {
    if pkt.len() < 197 || op(pkt)? != OP_POLL_REPLY {
        return None;
    }
    let ip = Ipv4Addr::new(pkt[10], pkt[11], pkt[12], pkt[13]).to_string();
    let net = pkt[18] & 0x7F;
    let sub = pkt[19] & 0x0F;
    let ports = (pkt[173] as usize).min(4);
    let mut outputs = Vec::new();
    let mut inputs = Vec::new();
    for i in 0..ports {
        let kind = pkt[174 + i];
        let addr = |sw: u8| PortAddress { net, sub_net: sub, universe: sw & 0x0F }.to_u16();
        if kind & 0x80 != 0 {
            outputs.push(addr(pkt[190 + i]));
        }
        if kind & 0x40 != 0 {
            inputs.push(addr(pkt[186 + i]));
        }
    }
    Some(ArtNode {
        ip,
        short_name: cstr(&pkt[26..44]),
        long_name: cstr(&pkt[44..108]),
        report: cstr(&pkt[108..172]),
        outputs,
        inputs,
        bind_index: pkt.get(211).copied().unwrap_or(0),
    })
}

/// Build an ArtPollReply — for tests and the fake node in `tools/`.
pub fn build_artpollreply(ip: Ipv4Addr, short_name: &str, long_name: &str, net: u8, sub_net: u8, out_universes: &[u8]) -> Vec<u8> {
    let mut p = vec![0u8; 239];
    p[0..8].copy_from_slice(ID);
    p[8..10].copy_from_slice(&OP_POLL_REPLY.to_le_bytes());
    p[10..14].copy_from_slice(&ip.octets());
    p[14..16].copy_from_slice(&PORT.to_le_bytes());
    p[18] = net;
    p[19] = sub_net;
    for (i, b) in short_name.bytes().take(17).enumerate() {
        p[26 + i] = b;
    }
    for (i, b) in long_name.bytes().take(63).enumerate() {
        p[44 + i] = b;
    }
    let n = out_universes.len().min(4);
    p[173] = n as u8;
    for (i, u) in out_universes.iter().take(4).enumerate() {
        p[174 + i] = 0x80; // output port, DMX512
        p[190 + i] = *u;
    }
    p[211] = 1;
    p
}

/// Subnet broadcast address for an interface (192.168.1.20 / 255.255.255.0 → 192.168.1.255).
pub fn subnet_broadcast(ip: Ipv4Addr, netmask: Ipv4Addr) -> Ipv4Addr {
    Ipv4Addr::from(u32::from(ip) | !u32::from(netmask))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dmx_roundtrip() {
        let mut data = vec![0u8; 512];
        data[0] = 255;
        data[511] = 7;
        let pkt = build_artdmx(0x0102, 5, &data);
        assert_eq!(&pkt[0..8], b"Art-Net\0");
        assert_eq!(pkt[8..10], [0x00, 0x50]);
        assert_eq!(pkt[10..12], [0x00, 14]);
        assert_eq!(pkt[14], 0x02);
        assert_eq!(pkt[15], 0x01);
        assert_eq!(pkt.len(), 18 + 512);
        let d = parse_artdmx(&pkt).unwrap();
        assert_eq!((d.port_address, d.sequence), (0x0102, 5));
        assert_eq!(d.data, data);
        assert!(parse_artdmx(&build_artpoll()).is_none());
    }

    #[test]
    fn port_address_parts() {
        let p = PortAddress::from_u16(0x0123);
        assert_eq!(p, PortAddress { net: 1, sub_net: 2, universe: 3 });
        assert_eq!(p.to_u16(), 0x0123);
        assert_eq!(PortAddress::from_u16(0).to_u16(), 0);
        assert_eq!(PortAddress::from_u16(0x7FFF), PortAddress { net: 127, sub_net: 15, universe: 15 });
    }

    #[test]
    fn sequence_skips_zero() {
        assert_eq!(next_sequence(1), 2);
        assert_eq!(next_sequence(255), 1);
        assert_eq!(next_sequence(0), 1);
    }

    #[test]
    fn poll_and_reply() {
        let poll = build_artpoll();
        assert_eq!(poll.len(), 14);
        assert_eq!(opcode(&poll), Some(OP_POLL));
        let r = build_artpollreply(Ipv4Addr::new(192, 168, 1, 50), "DMX node", "Church DMX node 2-port", 0, 1, &[0, 1]);
        let n = parse_artpollreply(&r).unwrap();
        assert_eq!(n.ip, "192.168.1.50");
        assert_eq!(n.short_name, "DMX node");
        assert_eq!(n.long_name, "Church DMX node 2-port");
        assert_eq!(n.outputs, vec![0x10, 0x11]); // Sub-Net 1 → port addresses 16, 17
        assert!(n.inputs.is_empty());
        assert!(parse_artpollreply(&poll).is_none());
        assert!(parse_artpollreply(&r[..100]).is_none());
    }

    #[test]
    fn broadcast_for_interface() {
        let b = subnet_broadcast(Ipv4Addr::new(192, 168, 1, 20), Ipv4Addr::new(255, 255, 255, 0));
        assert_eq!(b, Ipv4Addr::new(192, 168, 1, 255));
        let b = subnet_broadcast(Ipv4Addr::new(2, 0, 0, 9), Ipv4Addr::new(255, 0, 0, 0));
        assert_eq!(b, Ipv4Addr::new(2, 255, 255, 255));
    }
}
