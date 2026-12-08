//! Who else is sending DMX on the network, per universe — and the merge for inputs.
//!
//! Everything received (sACN and Art-Net) goes through a [`SourceTable`]:
//! * packets carrying **our own CID** (sACN) or coming from **our own address** (Art-Net) are
//!   counted as ours and never used as input — so an input can't feed the output back to itself;
//! * sACN packets are checked against the E1.31 sequence rule per source;
//! * a source that goes quiet for 2.5 s (or sends "stream terminated") is dropped;
//! * [`SourceTable::merged`] gives an input's universe: the highest priority wins, and sources at the
//!   same priority are merged highest-takes-precedence (HTP) per channel, as E1.31 recommends.
//!
//! The same table powers the "other sources on this universe" warning in the Outputs editor.

use super::sacn::{self, Cid, SacnPacket};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Art-Net has no priority; treat it like sACN's default.
pub const ARTNET_PRIORITY: u8 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum Protocol {
    Sacn,
    ArtNet,
}

/// What [`SourceTable`] did with a packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ingest {
    Accepted,
    /// Our own output came back to us: counted, not used.
    Own,
    /// Late or duplicate sequence number: dropped.
    OutOfOrder,
    /// Preview data (not for live output) or a stream-terminated notice.
    Ignored,
}

/// A source heard on one universe, for the UI.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SourceInfo {
    pub protocol: Protocol,
    /// sACN universe, or Art-Net port address.
    pub universe: u16,
    /// sACN CID (hex), or the Art-Net sender's IP.
    pub id: String,
    pub name: String,
    pub ip: String,
    pub priority: u8,
    pub packets_per_sec: f32,
    pub out_of_order: u32,
    /// This app.
    pub own: bool,
}

#[derive(Debug, Clone)]
struct Source {
    name: String,
    ip: String,
    priority: u8,
    last_seen: Instant,
    last_seq: Option<u8>,
    data: Vec<u8>,
    own: bool,
    /// Packet times in the last second (for packets/s).
    recent: Vec<Instant>,
    out_of_order: u32,
}

type Key = (Protocol, u16, String);

#[derive(Debug, Default)]
pub struct SourceTable {
    own_cid: Option<Cid>,
    sources: BTreeMap<Key, Source>,
}

impl SourceTable {
    pub fn new(own_cid: Cid) -> Self {
        Self { own_cid: Some(own_cid), sources: BTreeMap::new() }
    }

    pub fn set_own_cid(&mut self, cid: Cid) {
        self.own_cid = Some(cid);
    }

    fn touch(&mut self, key: Key, now: Instant, make: impl FnOnce() -> Source) -> &mut Source {
        let s = self.sources.entry(key).or_insert_with(make);
        s.last_seen = now;
        s.recent.retain(|t| now.duration_since(*t) < Duration::from_secs(1));
        s.recent.push(now);
        s
    }

    pub fn ingest_sacn(&mut self, p: &SacnPacket, from_ip: &str, now: Instant) -> Ingest {
        let own = self.own_cid == Some(p.cid);
        let key = (Protocol::Sacn, p.universe, sacn::cid_hex(&p.cid));
        if p.terminated() {
            self.sources.remove(&key);
            return Ingest::Ignored;
        }
        let s = self.touch(key, now, || Source {
            name: p.source_name.clone(),
            ip: from_ip.to_string(),
            priority: p.priority,
            last_seen: now,
            last_seq: None,
            data: vec![0; 512],
            own,
            recent: vec![],
            out_of_order: 0,
        });
        s.name = p.source_name.clone();
        s.priority = p.priority;
        s.ip = from_ip.to_string();
        if own {
            s.last_seq = Some(p.sequence);
            return Ingest::Own;
        }
        if let Some(last) = s.last_seq {
            if !sacn::sequence_ok(last, p.sequence) {
                s.out_of_order += 1;
                return Ingest::OutOfOrder;
            }
        }
        s.last_seq = Some(p.sequence);
        if p.preview() {
            return Ingest::Ignored;
        }
        s.data = p.data.clone();
        Ingest::Accepted
    }

    /// `own`: the packet came from this computer's Art-Net socket (the caller knows our addresses).
    pub fn ingest_artnet(&mut self, port_address: u16, data: &[u8], from_ip: &str, own: bool, now: Instant) -> Ingest {
        let key = (Protocol::ArtNet, port_address, from_ip.to_string());
        let s = self.touch(key, now, || Source {
            name: if own { "Production Control".into() } else { format!("Art-Net {from_ip}") },
            ip: from_ip.to_string(),
            priority: ARTNET_PRIORITY,
            last_seen: now,
            last_seq: None,
            data: vec![0; 512],
            own,
            recent: vec![],
            out_of_order: 0,
        });
        if own {
            return Ingest::Own;
        }
        s.data = data.to_vec();
        s.data.resize(512, 0);
        Ingest::Accepted
    }

    /// Forget sources that went quiet (E1.31 network data loss: 2.5 s).
    pub fn expire(&mut self, now: Instant) {
        let limit = Duration::from_millis(sacn::SOURCE_TIMEOUT_MS);
        self.sources.retain(|_, s| now.duration_since(s.last_seen) < limit);
    }

    pub fn sources(&self, protocol: Protocol, universe: u16, now: Instant) -> Vec<SourceInfo> {
        self.sources
            .iter()
            .filter(|((p, u, _), _)| *p == protocol && *u == universe)
            .map(|((p, u, id), s)| SourceInfo {
                protocol: *p,
                universe: *u,
                id: id.clone(),
                name: s.name.clone(),
                ip: s.ip.clone(),
                priority: s.priority,
                packets_per_sec: s.recent.iter().filter(|t| now.duration_since(**t) < Duration::from_secs(1)).count() as f32,
                out_of_order: s.out_of_order,
                own: s.own,
            })
            .collect()
    }

    /// Every source heard (for the network monitor).
    pub fn all(&self, now: Instant) -> Vec<SourceInfo> {
        let mut keys: Vec<(Protocol, u16)> = self.sources.keys().map(|(p, u, _)| (*p, *u)).collect();
        keys.dedup();
        keys.into_iter().flat_map(|(p, u)| self.sources(p, u, now)).collect()
    }

    /// The universe an input sees: other sources only (never our own), highest priority wins,
    /// equal priorities merge HTP. None = nobody else is sending it.
    pub fn merged(&self, protocol: Protocol, universe: u16) -> Option<Vec<u8>> {
        let live: Vec<&Source> = self
            .sources
            .iter()
            .filter(|((p, u, _), s)| *p == protocol && *u == universe && !s.own)
            .map(|(_, s)| s)
            .collect();
        let top = live.iter().map(|s| s.priority).max()?;
        let mut out = vec![0u8; 512];
        for s in live.iter().filter(|s| s.priority == top) {
            for (o, v) in out.iter_mut().zip(&s.data) {
                *o = (*o).max(*v);
            }
        }
        Some(out)
    }

    /// Universes with data from someone other than us.
    pub fn universes(&self, protocol: Protocol) -> Vec<u16> {
        let mut v: Vec<u16> = self.sources.iter().filter(|((p, _, _), s)| *p == protocol && !s.own).map(|((_, u, _), _)| *u).collect();
        v.dedup();
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dmx::sacn::{build_packet, parse_packet, OPT_PREVIEW, OPT_TERMINATED};

    const OURS: Cid = [7; 16];
    const LIGHTKEY: Cid = [9; 16];

    fn pkt(cid: Cid, prio: u8, seq: u8, ch1: u8) -> SacnPacket {
        let mut d = vec![0u8; 512];
        d[0] = ch1;
        parse_packet(&build_packet(&cid, "x", prio, 0, seq, 0, 1, &d)).unwrap()
    }

    #[test]
    fn own_cid_never_becomes_input() {
        let now = Instant::now();
        let mut t = SourceTable::new(OURS);
        assert_eq!(t.ingest_sacn(&pkt(OURS, 100, 0, 255), "10.0.0.1", now), Ingest::Own);
        assert_eq!(t.merged(Protocol::Sacn, 1), None, "only our own output is on the wire");
        assert_eq!(t.ingest_sacn(&pkt(LIGHTKEY, 100, 0, 40), "10.0.0.2", now), Ingest::Accepted);
        assert_eq!(t.merged(Protocol::Sacn, 1).unwrap()[0], 40, "input = Lightkey only");
        // Both show up in the source list, ours marked.
        let s = t.sources(Protocol::Sacn, 1, now);
        assert_eq!(s.len(), 2);
        assert_eq!(s.iter().filter(|x| x.own).count(), 1);
    }

    #[test]
    fn duplicate_and_late_sequences_are_dropped() {
        let now = Instant::now();
        let mut t = SourceTable::new(OURS);
        assert_eq!(t.ingest_sacn(&pkt(LIGHTKEY, 100, 5, 1), "", now), Ingest::Accepted);
        assert_eq!(t.ingest_sacn(&pkt(LIGHTKEY, 100, 5, 2), "", now), Ingest::OutOfOrder);
        assert_eq!(t.ingest_sacn(&pkt(LIGHTKEY, 100, 4, 3), "", now), Ingest::OutOfOrder);
        assert_eq!(t.ingest_sacn(&pkt(LIGHTKEY, 100, 6, 4), "", now), Ingest::Accepted);
        assert_eq!(t.merged(Protocol::Sacn, 1).unwrap()[0], 4);
        assert_eq!(t.sources(Protocol::Sacn, 1, now)[0].out_of_order, 2);
    }

    #[test]
    fn priority_then_htp() {
        let now = Instant::now();
        let mut t = SourceTable::new(OURS);
        t.ingest_sacn(&pkt([1; 16], 100, 0, 200), "", now);
        t.ingest_sacn(&pkt([2; 16], 100, 0, 50), "", now);
        assert_eq!(t.merged(Protocol::Sacn, 1).unwrap()[0], 200, "same priority: HTP");
        t.ingest_sacn(&pkt([3; 16], 150, 0, 10), "", now);
        assert_eq!(t.merged(Protocol::Sacn, 1).unwrap()[0], 10, "higher priority wins outright");
    }

    #[test]
    fn preview_terminate_and_timeout() {
        let now = Instant::now();
        let mut t = SourceTable::new(OURS);
        let mut p = pkt(LIGHTKEY, 100, 0, 99);
        p.options = OPT_PREVIEW;
        assert_eq!(t.ingest_sacn(&p, "", now), Ingest::Ignored);
        assert_eq!(t.merged(Protocol::Sacn, 1).unwrap()[0], 0, "preview data isn't live");
        p.options = OPT_TERMINATED;
        p.sequence = 1;
        t.ingest_sacn(&p, "", now);
        assert!(t.sources(Protocol::Sacn, 1, now).is_empty());
        t.ingest_sacn(&pkt(LIGHTKEY, 100, 2, 1), "", now);
        t.expire(now + Duration::from_millis(2400));
        assert_eq!(t.sources(Protocol::Sacn, 1, now).len(), 1);
        t.expire(now + Duration::from_millis(2600));
        assert!(t.sources(Protocol::Sacn, 1, now).is_empty());
    }

    #[test]
    fn artnet_own_address_is_ignored() {
        let now = Instant::now();
        let mut t = SourceTable::new(OURS);
        assert_eq!(t.ingest_artnet(0, &[255; 512], "192.168.1.10", true, now), Ingest::Own);
        assert_eq!(t.merged(Protocol::ArtNet, 0), None);
        t.ingest_artnet(0, &[30; 512], "192.168.1.77", false, now);
        assert_eq!(t.merged(Protocol::ArtNet, 0).unwrap()[5], 30);
        assert_eq!(t.universes(Protocol::ArtNet), vec![0]);
    }

    #[test]
    fn packets_per_second() {
        let t0 = Instant::now();
        let mut t = SourceTable::new(OURS);
        for i in 0..40u8 {
            t.ingest_sacn(&pkt(LIGHTKEY, 100, i, 0), "", t0 + Duration::from_millis(i as u64 * 25));
        }
        let s = &t.sources(Protocol::Sacn, 1, t0 + Duration::from_millis(990))[0];
        assert_eq!(s.packets_per_sec, 40.0);
    }
}
