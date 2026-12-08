//! ANSI E1.31 (sACN) on UDP port 5568: data packets, synchronisation packets and
//! the receive-side rules (sequence numbers, our own CID).
//! Multicast group for universe U is 239.255.(U >> 8).(U & 0xFF).
//!
//! Sockets live in the desktop app (`src-tauri/src/dmx_net.rs`); this file only builds and reads bytes.
//!
//! One CID per install (stored in settings) and ONE sequence counter per universe
//! ([`SequenceCounters`]), shared by every output and kept across output rebuilds. Two senders with
//! the same CID but their own counters make receivers drop "out of order" packets (flicker).

use super::UNIVERSE_SIZE;
use std::collections::BTreeMap;
use std::net::Ipv4Addr;

pub const PORT: u16 = 5568;
const ACN_ID: [u8; 12] = *b"ASC-E1.17\0\0\0";
const VECTOR_ROOT_E131_DATA: u32 = 0x0000_0004;
const VECTOR_ROOT_E131_EXTENDED: u32 = 0x0000_0008;
const VECTOR_E131_DATA_PACKET: u32 = 0x0000_0002;
const VECTOR_E131_EXTENDED_SYNCHRONIZATION: u32 = 0x0000_0001;
const VECTOR_DMP_SET_PROPERTY: u8 = 0x02;
pub const PACKET_LEN: usize = 638;
pub const SYNC_PACKET_LEN: usize = 49;
/// Framing-layer option bits.
pub const OPT_PREVIEW: u8 = 0x80;
pub const OPT_TERMINATED: u8 = 0x40;
/// E1.31: a source is gone when nothing has arrived for this long.
pub const SOURCE_TIMEOUT_MS: u64 = 2500;
pub const DEFAULT_SOURCE_NAME: &str = "Production Control";

pub type Cid = [u8; 16];

pub fn multicast_addr(universe: u16) -> Ipv4Addr {
    Ipv4Addr::new(239, 255, (universe >> 8) as u8, (universe & 0xFF) as u8)
}

/// Valid sACN data universes.
pub fn universe_ok(u: u16) -> bool {
    (1..=63999).contains(&u)
}

pub fn cid_hex(cid: &Cid) -> String {
    cid.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn cid_from_hex(s: &str) -> Option<Cid> {
    let s = s.trim().replace('-', "");
    if s.len() != 32 {
        return None;
    }
    let mut c = [0u8; 16];
    for (i, b) in c.iter_mut().enumerate() {
        *b = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(c)
}

fn flags_len(len: usize) -> [u8; 2] {
    (0x7000u16 | (len as u16 & 0x0FFF)).to_be_bytes()
}

/// Who we are on the wire. One per install, shared by every sACN output.
#[derive(Debug, Clone, PartialEq)]
pub struct SacnSource {
    pub cid: Cid,
    pub name: String,
    /// 0..=200 (100 = the usual default).
    pub priority: u8,
    /// 0 = no synchronisation.
    pub sync_universe: u16,
}

impl SacnSource {
    pub fn data_packet(&self, counters: &mut SequenceCounters, universe: u16, data: &[u8]) -> Vec<u8> {
        let seq = counters.next(universe);
        build_packet(&self.cid, &self.name, self.priority, self.sync_universe, seq, 0, universe, data)
    }

    /// "Stream terminated" packet (E1.31 §6.2.6): send three when stopping, so receivers switch
    /// to another source straight away instead of waiting 2.5 s.
    pub fn terminate_packet(&self, counters: &mut SequenceCounters, universe: u16, data: &[u8]) -> Vec<u8> {
        let seq = counters.next(universe);
        build_packet(&self.cid, &self.name, self.priority, self.sync_universe, seq, OPT_TERMINATED, universe, data)
    }
}

/// One sequence counter per universe (E1.31 §6.2.4: per universe per source).
/// Never reset when outputs are rebuilt.
#[derive(Debug, Default, Clone)]
pub struct SequenceCounters(BTreeMap<u16, u8>);

impl SequenceCounters {
    pub fn next(&mut self, universe: u16) -> u8 {
        let c = self.0.entry(universe).or_insert(0);
        let v = *c;
        *c = c.wrapping_add(1);
        v
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_packet(
    cid: &Cid,
    source_name: &str,
    priority: u8,
    sync_universe: u16,
    sequence: u8,
    options: u8,
    universe: u16,
    data: &[u8],
) -> Vec<u8> {
    let mut p = Vec::with_capacity(PACKET_LEN);
    // Root layer
    p.extend_from_slice(&0x0010u16.to_be_bytes()); // preamble size
    p.extend_from_slice(&0x0000u16.to_be_bytes()); // postamble size
    p.extend_from_slice(&ACN_ID);
    p.extend_from_slice(&flags_len(PACKET_LEN - 16));
    p.extend_from_slice(&VECTOR_ROOT_E131_DATA.to_be_bytes());
    p.extend_from_slice(cid);
    // Framing layer (offset 38)
    p.extend_from_slice(&flags_len(PACKET_LEN - 38));
    p.extend_from_slice(&VECTOR_E131_DATA_PACKET.to_be_bytes());
    let mut name = [0u8; 64];
    for (i, b) in source_name.as_bytes().iter().take(63).enumerate() {
        name[i] = *b;
    }
    p.extend_from_slice(&name);
    p.push(priority.min(200));
    p.extend_from_slice(&sync_universe.to_be_bytes());
    p.push(sequence);
    p.push(options);
    p.extend_from_slice(&universe.to_be_bytes());
    // DMP layer (offset 115)
    p.extend_from_slice(&flags_len(PACKET_LEN - 115));
    p.push(VECTOR_DMP_SET_PROPERTY);
    p.push(0xA1); // address & data type
    p.extend_from_slice(&0u16.to_be_bytes()); // first property address
    p.extend_from_slice(&1u16.to_be_bytes()); // address increment
    p.extend_from_slice(&513u16.to_be_bytes()); // property value count
    p.push(0); // DMX start code
    for i in 0..UNIVERSE_SIZE {
        p.push(*data.get(i).unwrap_or(&0));
    }
    debug_assert_eq!(p.len(), PACKET_LEN);
    p
}

/// E1.31 synchronisation packet: receivers holding data for `sync_universe` apply it now.
pub fn build_sync_packet(cid: &Cid, sequence: u8, sync_universe: u16) -> Vec<u8> {
    let mut p = Vec::with_capacity(SYNC_PACKET_LEN);
    p.extend_from_slice(&0x0010u16.to_be_bytes());
    p.extend_from_slice(&0x0000u16.to_be_bytes());
    p.extend_from_slice(&ACN_ID);
    p.extend_from_slice(&flags_len(SYNC_PACKET_LEN - 16));
    p.extend_from_slice(&VECTOR_ROOT_E131_EXTENDED.to_be_bytes());
    p.extend_from_slice(cid);
    p.extend_from_slice(&flags_len(SYNC_PACKET_LEN - 38));
    p.extend_from_slice(&VECTOR_E131_EXTENDED_SYNCHRONIZATION.to_be_bytes());
    p.push(sequence);
    p.extend_from_slice(&sync_universe.to_be_bytes());
    p.extend_from_slice(&[0, 0]); // reserved
    debug_assert_eq!(p.len(), SYNC_PACKET_LEN);
    p
}

/// A received E1.31 data packet.
#[derive(Debug, Clone, PartialEq)]
pub struct SacnPacket {
    pub cid: Cid,
    pub source_name: String,
    pub priority: u8,
    pub sync_universe: u16,
    pub sequence: u8,
    pub options: u8,
    pub universe: u16,
    pub data: Vec<u8>,
}

impl SacnPacket {
    pub fn preview(&self) -> bool {
        self.options & OPT_PREVIEW != 0
    }
    pub fn terminated(&self) -> bool {
        self.options & OPT_TERMINATED != 0
    }
}

/// Parse an E1.31 data packet (None for sync/discovery packets, non-zero start codes, garbage).
pub fn parse_packet(pkt: &[u8]) -> Option<SacnPacket> {
    if pkt.len() < 126 || pkt[4..16] != ACN_ID {
        return None;
    }
    if u32::from_be_bytes([pkt[18], pkt[19], pkt[20], pkt[21]]) != VECTOR_ROOT_E131_DATA {
        return None;
    }
    if u32::from_be_bytes([pkt[40], pkt[41], pkt[42], pkt[43]]) != VECTOR_E131_DATA_PACKET {
        return None;
    }
    if pkt[125] != 0 {
        return None; // not a DMX null start code (e.g. 0xDD per-channel priority)
    }
    let mut cid = [0u8; 16];
    cid.copy_from_slice(&pkt[22..38]);
    let name_end = pkt[44..108].iter().position(|&b| b == 0).unwrap_or(64);
    let count = u16::from_be_bytes([pkt[123], pkt[124]]) as usize;
    let end = (125 + count).min(pkt.len());
    let mut data = pkt[126..end.max(126)].to_vec();
    data.resize(UNIVERSE_SIZE, 0);
    Some(SacnPacket {
        cid,
        source_name: String::from_utf8_lossy(&pkt[44..44 + name_end]).into_owned(),
        priority: pkt[108],
        sync_universe: u16::from_be_bytes([pkt[109], pkt[110]]),
        sequence: pkt[111],
        options: pkt[112],
        universe: u16::from_be_bytes([pkt[113], pkt[114]]),
        data,
    })
}

/// E1.31 §6.7.2: drop a packet when `new - last` (as a signed byte) is in -19..=0.
/// A jump back of 20 or more counts as a restarted source and is accepted.
pub fn sequence_ok(last: u8, new: u8) -> bool {
    let diff = new.wrapping_sub(last) as i8;
    !(diff <= 0 && diff > -20)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_and_roundtrip() {
        let mut data = vec![0u8; 512];
        data[0] = 10;
        data[100] = 99;
        let pkt = build_packet(&[1; 16], "test", 100, 7, 3, 0, 0x0102, &data);
        assert_eq!(pkt.len(), 638);
        assert_eq!(pkt[16..18], [0x72, 0x6e]); // 0x7000 | 622
        assert_eq!(pkt[38..40], [0x72, 0x58]); // 0x7000 | 600
        assert_eq!(pkt[115..117], [0x72, 0x0b]); // 0x7000 | 523
        let p = parse_packet(&pkt).unwrap();
        assert_eq!((p.universe, p.priority, p.sequence, p.sync_universe), (0x0102, 100, 3, 7));
        assert_eq!(p.cid, [1; 16]);
        assert_eq!(p.source_name, "test");
        assert_eq!(p.data, data);
        assert!(!p.preview() && !p.terminated());
        assert_eq!(multicast_addr(1), Ipv4Addr::new(239, 255, 0, 1));
    }

    #[test]
    fn sync_packet_layout() {
        let p = build_sync_packet(&[2; 16], 9, 500);
        assert_eq!(p.len(), 49);
        assert_eq!(p[16..18], [0x70, 0x21]); // 0x7000 | 33
        assert_eq!(p[18..22], [0, 0, 0, 8]);
        assert_eq!(p[38..40], [0x70, 0x0b]); // 0x7000 | 11
        assert_eq!((p[44], u16::from_be_bytes([p[45], p[46]])), (9, 500));
        assert!(parse_packet(&p).is_none(), "sync is not a data packet");
    }

    #[test]
    fn one_counter_per_universe_survives_rebuilds() {
        let mut c = SequenceCounters::default();
        let a = SacnSource { cid: [3; 16], name: "A".into(), priority: 100, sync_universe: 0 };
        // Two outputs sending the same universe share the counter: no duplicate numbers.
        let s1 = parse_packet(&a.data_packet(&mut c, 1, &[])).unwrap().sequence;
        let s2 = parse_packet(&a.data_packet(&mut c, 1, &[])).unwrap().sequence;
        let other = parse_packet(&a.data_packet(&mut c, 2, &[])).unwrap().sequence;
        assert_eq!((s1, s2, other), (0, 1, 0));
        // "Rebuilding" outputs = a new SacnSource with the same counters: keeps counting.
        let b = SacnSource { priority: 50, ..a.clone() };
        assert_eq!(parse_packet(&b.data_packet(&mut c, 1, &[])).unwrap().sequence, 2);
        for _ in 0..300 {
            c.next(1);
        }
        assert_eq!(c.next(1), (303 % 256) as u8); // wraps
        // Terminate packets carry the flag and keep counting.
        let t = parse_packet(&a.terminate_packet(&mut c, 1, &[])).unwrap();
        assert!(t.terminated());
        assert_eq!(t.sequence, (304 % 256) as u8);
    }

    #[test]
    fn sequence_rule() {
        assert!(sequence_ok(10, 11));
        assert!(!sequence_ok(10, 10)); // duplicate
        assert!(!sequence_ok(10, 9)); // late
        assert!(!sequence_ok(10, 250)); // -16: late, across the wrap
        assert!(sequence_ok(255, 0)); // wrap forward
        assert!(sequence_ok(100, 50)); // jumped back ≥ 20: restarted source
        assert!(sequence_ok(10, 246)); // -20 exactly: accepted
    }

    #[test]
    fn cid_hex_roundtrip() {
        let c: Cid = [0xab; 16];
        assert_eq!(cid_from_hex(&cid_hex(&c)), Some(c));
        assert_eq!(cid_from_hex("abababab-abab-abab-abab-abababababab"), Some(c));
        assert_eq!(cid_from_hex("xyz"), None);
    }
}
