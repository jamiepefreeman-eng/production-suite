//! Network DMX: every sACN / Art-Net socket in the app lives here.
//!
//! * **Sending** — sACN with ONE CID per install (settings) and one sequence counter per universe
//!   that survives output rebuilds; Art-Net from source port 6454 (some nodes ignore other ports),
//!   with address reuse so a listener on 6454 (and other software) can share it. Each output can
//!   pick the network adapter it sends from.
//! * **Listening** — one receive thread for both protocols. Everything heard goes into a
//!   `SourceTable` (suite-core): our own packets (same CID / same address) are recognised and never
//!   used as input, other senders on our universes are listed as warnings, and the Visualizer input
//!   reads the merged universe from it. Inputs never feed the outputs.
//! * **Art-Net discovery** — ArtPoll, replies collected into `nodes`.

use socket2::{Domain, Protocol as SockProto, Socket, Type};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use suite_core::dmx::artnet::{self, ArtNode};
use suite_core::dmx::sacn::{self, Cid, SacnSource, SequenceCounters};
use suite_core::dmx::sources::{Ingest, SourceTable};
use suite_core::dmx::{DmxOutput, DmxOutputConfig};

/// A network adapter with an IPv4 address.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct NetInterface {
    pub name: String,
    pub ip: String,
    pub netmask: String,
    /// Subnet broadcast (for Art-Net).
    pub broadcast: String,
    pub loopback: bool,
}

pub fn interfaces() -> Vec<NetInterface> {
    let mut v: Vec<NetInterface> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match &i.addr {
            if_addrs::IfAddr::V4(a) => Some(NetInterface {
                name: i.name.clone(),
                ip: a.ip.to_string(),
                netmask: a.netmask.to_string(),
                broadcast: artnet::subnet_broadcast(a.ip, a.netmask).to_string(),
                loopback: a.ip.is_loopback(),
            }),
            _ => None,
        })
        .collect();
    v.sort_by_key(|i| (i.loopback, i.name.clone()));
    v
}

fn iface_ip(s: &Option<String>) -> Option<Ipv4Addr> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty()).and_then(|s| s.parse().ok())
}

fn udp(bind: SocketAddrV4, reuse: bool) -> io::Result<UdpSocket> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(SockProto::UDP))?;
    if reuse {
        s.set_reuse_address(true)?;
        #[cfg(unix)]
        s.set_reuse_port(true)?;
    }
    s.set_broadcast(true)?;
    s.bind(&bind.into())?;
    let u: UdpSocket = s.into();
    u.set_nonblocking(true)?;
    Ok(u)
}

/// What the Visualizer listens to (inputs never feed the outputs).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InputWanted {
    pub sacn_universes: Vec<u16>,
    pub interface: Option<Ipv4Addr>,
}

/// Art-Net socket per adapter + a warning when port 6454 couldn't be used.
type ArtSockets = BTreeMap<Option<Ipv4Addr>, (Arc<UdpSocket>, Option<String>)>;

pub struct NetHub {
    cid: Mutex<Cid>,
    seq: Mutex<SequenceCounters>,
    sync_seq: Mutex<SequenceCounters>,
    art_seq: Mutex<BTreeMap<u16, u8>>,
    /// Sequence numbers we just sent per port address: Art-Net has no CID, so an ArtDmx from this
    /// computer is ours only if it carries one of these (Lightkey on the same Mac is not ours).
    art_sent: Mutex<BTreeMap<u16, std::collections::VecDeque<u8>>>,
    pub table: Mutex<SourceTable>,
    sacn_tx: Mutex<BTreeMap<Option<Ipv4Addr>, Arc<UdpSocket>>>,
    /// Art-Net sockets on port 6454 (None key = all adapters). Also receive.
    art: Mutex<ArtSockets>,
    sacn_rx: Mutex<Option<Arc<UdpSocket>>>,
    joined: Mutex<BTreeSet<(u16, Option<Ipv4Addr>)>>,
    pub nodes: Mutex<Vec<(ArtNode, Instant)>>,
    local_ips: Mutex<(Vec<Ipv4Addr>, Instant)>,
    pub rx_error: Mutex<Option<String>>,
    pub input: Mutex<InputWanted>,
}

fn sacn_target(unicast_ip: &Option<String>, universe: u16) -> io::Result<SocketAddr> {
    Ok(match unicast_ip.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(ip) => SocketAddr::new(IpAddr::V4(ip.parse().map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "bad unicast IP"))?), sacn::PORT),
        None => SocketAddr::V4(SocketAddrV4::new(sacn::multicast_addr(universe), sacn::PORT)),
    })
}

impl NetHub {
    pub fn new(cid: Cid) -> Self {
        Self {
            cid: Mutex::new(cid),
            seq: Mutex::new(SequenceCounters::default()),
            sync_seq: Mutex::new(SequenceCounters::default()),
            art_seq: Mutex::new(BTreeMap::new()),
            art_sent: Mutex::new(BTreeMap::new()),
            table: Mutex::new(SourceTable::new(cid)),
            sacn_tx: Mutex::new(BTreeMap::new()),
            art: Mutex::new(BTreeMap::new()),
            sacn_rx: Mutex::new(None),
            joined: Mutex::new(BTreeSet::new()),
            nodes: Mutex::new(Vec::new()),
            local_ips: Mutex::new((Vec::new(), Instant::now() - Duration::from_secs(60))),
            rx_error: Mutex::new(None),
            input: Mutex::new(InputWanted::default()),
        }
    }

    pub fn cid(&self) -> Cid {
        *self.cid.lock().unwrap()
    }

    fn local_ips(&self) -> Vec<Ipv4Addr> {
        let mut l = self.local_ips.lock().unwrap();
        if l.1.elapsed() > Duration::from_secs(10) {
            l.0 = interfaces().iter().filter_map(|i| i.ip.parse().ok()).collect();
            l.1 = Instant::now();
        }
        l.0.clone()
    }

    fn sacn_socket(&self, iface: Option<Ipv4Addr>) -> io::Result<Arc<UdpSocket>> {
        let mut m = self.sacn_tx.lock().unwrap();
        if let Some(s) = m.get(&iface) {
            return Ok(s.clone());
        }
        let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(SockProto::UDP))?;
        s.bind(&SocketAddrV4::new(iface.unwrap_or(Ipv4Addr::UNSPECIFIED), 0).into())?;
        s.set_multicast_ttl_v4(8)?;
        if let Some(ip) = iface {
            s.set_multicast_if_v4(&ip)?;
        }
        let u: UdpSocket = s.into();
        let u = Arc::new(u);
        m.insert(iface, u.clone());
        Ok(u)
    }

    /// Art-Net socket for an adapter, bound to port 6454 when possible.
    /// Returns the socket and a warning when 6454 wasn't available.
    fn art_socket(&self, iface: Option<Ipv4Addr>) -> io::Result<(Arc<UdpSocket>, Option<String>)> {
        let mut m = self.art.lock().unwrap();
        if let Some(s) = m.get(&iface) {
            return Ok(s.clone());
        }
        let ip = iface.unwrap_or(Ipv4Addr::UNSPECIFIED);
        let entry = match udp(SocketAddrV4::new(ip, artnet::PORT), true) {
            Ok(u) => (Arc::new(u), None),
            Err(e) => {
                let u = udp(SocketAddrV4::new(ip, 0), false)?;
                let port = u.local_addr().map(|a| a.port()).unwrap_or(0);
                (Arc::new(u), Some(format!("Port 6454 is in use by another program ({e}); sending from port {port} — some nodes ignore that.")))
            }
        };
        m.insert(iface, entry.clone());
        Ok(entry)
    }

    /// Forget sockets (an adapter disappeared, or settings changed).
    pub fn reset_sockets(&self) {
        self.sacn_tx.lock().unwrap().clear();
        let mut art = self.art.lock().unwrap();
        // Keep the all-adapters Art-Net socket: it's the main receiver.
        art.retain(|k, _| k.is_none());
    }

    /// Send one universe for an output. Returns the sync universe used, if any.
    pub fn send(&self, out: &DmxOutput, data: &[u8]) -> io::Result<Option<(u16, Option<Ipv4Addr>, SocketAddr)>> {
        let iface = iface_ip(&out.interface);
        match &out.kind {
            DmxOutputConfig::Sacn { sacn_universe, priority, unicast_ip, source_name, sync_universe, .. } => {
                if !sacn::universe_ok(*sacn_universe) {
                    return Err(io::Error::new(io::ErrorKind::InvalidInput, "sACN universe must be 1–63999"));
                }
                let src = SacnSource {
                    cid: self.cid(),
                    name: if source_name.trim().is_empty() { sacn::DEFAULT_SOURCE_NAME.into() } else { source_name.clone() },
                    priority: *priority,
                    sync_universe: *sync_universe,
                };
                let pkt = src.data_packet(&mut self.seq.lock().unwrap(), *sacn_universe, data);
                let target = sacn_target(unicast_ip, *sacn_universe)?;
                self.sacn_socket(iface)?.send_to(&pkt, target)?;
                Ok((*sync_universe != 0).then_some((*sync_universe, iface, target)))
            }
            DmxOutputConfig::ArtNet { ip, artnet_universe, .. } => {
                let dest: Ipv4Addr = ip.trim().parse().map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "bad Art-Net IP"))?;
                let seq = {
                    let mut m = self.art_seq.lock().unwrap();
                    let s = m.entry(*artnet_universe).or_insert(0);
                    *s = artnet::next_sequence(*s);
                    *s
                };
                {
                    let mut sent = self.art_sent.lock().unwrap();
                    let q = sent.entry(*artnet_universe & 0x7FFF).or_default();
                    q.push_back(seq);
                    while q.len() > 16 {
                        q.pop_front();
                    }
                }
                let pkt = artnet::build_artdmx(*artnet_universe & 0x7FFF, seq, data);
                let (sock, _) = self.art_socket(iface)?;
                sock.send_to(&pkt, SocketAddrV4::new(dest, artnet::PORT))?;
                Ok(None)
            }
            _ => Err(io::Error::new(io::ErrorKind::InvalidInput, "not a network output")),
        }
    }

    /// Tell receivers this app has stopped sending an sACN output (three "stream terminated"
    /// packets), so they switch to another console at once. Art-Net has no such message:
    /// nodes keep the last look until they hear someone else.
    pub fn terminate(&self, out: &DmxOutput, data: &[u8]) -> io::Result<()> {
        let DmxOutputConfig::Sacn { sacn_universe, priority, unicast_ip, source_name, sync_universe, .. } = &out.kind else {
            return Ok(());
        };
        if !sacn::universe_ok(*sacn_universe) {
            return Ok(());
        }
        let src = SacnSource {
            cid: self.cid(),
            name: if source_name.trim().is_empty() { sacn::DEFAULT_SOURCE_NAME.into() } else { source_name.clone() },
            priority: *priority,
            sync_universe: *sync_universe,
        };
        let target = sacn_target(unicast_ip, *sacn_universe)?;
        let sock = self.sacn_socket(iface_ip(&out.interface))?;
        for _ in 0..3 {
            let pkt = src.terminate_packet(&mut self.seq.lock().unwrap(), *sacn_universe, data);
            sock.send_to(&pkt, target)?;
        }
        Ok(())
    }

    /// One E1.31 sync packet (after the data packets of a frame).
    pub fn send_sync(&self, sync_universe: u16, iface: Option<Ipv4Addr>, data_target: SocketAddr) -> io::Result<()> {
        let seq = self.sync_seq.lock().unwrap().next(sync_universe);
        let pkt = sacn::build_sync_packet(&self.cid(), seq, sync_universe);
        let target = if data_target.ip().is_multicast() {
            SocketAddr::V4(SocketAddrV4::new(sacn::multicast_addr(sync_universe), sacn::PORT))
        } else {
            data_target
        };
        self.sacn_socket(iface)?.send_to(&pkt, target).map(|_| ())
    }

    /// Port-6454 warning for an output's adapter, if 6454 couldn't be used.
    pub fn art_port_warning(&self, iface: &Option<String>) -> Option<String> {
        self.art.lock().unwrap().get(&iface_ip(iface)).and_then(|(_, w)| w.clone())
    }

    /// Listen on the multicast groups we need: our sACN outputs' universes (to spot other
    /// senders) plus the Visualizer input's.
    pub fn update_listening(&self, outputs: &[DmxOutput]) {
        let mut want: BTreeSet<(u16, Option<Ipv4Addr>)> = outputs
            .iter()
            .filter(|o| o.enabled)
            .filter_map(|o| match &o.kind {
                DmxOutputConfig::Sacn { sacn_universe, .. } if sacn::universe_ok(*sacn_universe) => Some((*sacn_universe, iface_ip(&o.interface))),
                _ => None,
            })
            .collect();
        let input = self.input.lock().unwrap().clone();
        for u in input.sacn_universes {
            want.insert((u, input.interface));
        }
        // Make sure the all-adapters Art-Net socket exists: it receives ArtDmx + ArtPollReply.
        if let Err(e) = self.art_socket(None) {
            *self.rx_error.lock().unwrap() = Some(format!("Art-Net listener: {e}"));
        }
        let rx = {
            let mut r = self.sacn_rx.lock().unwrap();
            if r.is_none() {
                match udp(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, sacn::PORT), true) {
                    Ok(u) => *r = Some(Arc::new(u)),
                    Err(e) => {
                        *self.rx_error.lock().unwrap() = Some(format!("sACN listener: {e}"));
                        return;
                    }
                }
            }
            r.clone().unwrap()
        };
        let mut joined = self.joined.lock().unwrap();
        for (u, i) in joined.difference(&want).cloned().collect::<Vec<_>>() {
            let _ = rx.leave_multicast_v4(&sacn::multicast_addr(u), &i.unwrap_or(Ipv4Addr::UNSPECIFIED));
            joined.remove(&(u, i));
        }
        for (u, i) in want.difference(&joined.clone()).cloned().collect::<Vec<_>>() {
            match rx.join_multicast_v4(&sacn::multicast_addr(u), &i.unwrap_or(Ipv4Addr::UNSPECIFIED)) {
                Ok(()) => {
                    joined.insert((u, i));
                }
                Err(e) => *self.rx_error.lock().unwrap() = Some(format!("Couldn't listen to sACN universe {u}: {e}")),
            }
        }
    }

    /// Send ArtPoll on every adapter (or one) and the limited broadcast; replies arrive in `nodes`.
    pub fn poll(&self, iface: Option<String>) -> io::Result<()> {
        self.nodes.lock().unwrap().clear();
        let pkt = artnet::build_artpoll();
        let chosen = iface_ip(&iface);
        let ifs: Vec<NetInterface> = interfaces().into_iter().filter(|i| !i.loopback).filter(|i| chosen.is_none_or(|c| i.ip == c.to_string())).collect();
        let mut sent = false;
        for i in &ifs {
            let ip: Ipv4Addr = i.ip.parse().unwrap_or(Ipv4Addr::UNSPECIFIED);
            let b: Ipv4Addr = i.broadcast.parse().unwrap_or(Ipv4Addr::BROADCAST);
            if let Ok((s, _)) = self.art_socket(Some(ip)) {
                sent |= s.send_to(&pkt, SocketAddrV4::new(b, artnet::PORT)).is_ok();
                sent |= s.send_to(&pkt, SocketAddrV4::new(Ipv4Addr::BROADCAST, artnet::PORT)).is_ok();
            }
        }
        let (any, _) = self.art_socket(None)?;
        sent |= any.send_to(&pkt, SocketAddrV4::new(Ipv4Addr::BROADCAST, artnet::PORT)).is_ok();
        if sent {
            Ok(())
        } else {
            Err(io::Error::other("couldn't send ArtPoll on any network adapter"))
        }
    }

    /// Receive thread: drains every socket; ~2 ms idle sleep.
    pub fn spawn_rx(self: &Arc<Self>) {
        let hub = self.clone();
        std::thread::Builder::new()
            .name("dmx-in".into())
            .spawn(move || {
                let mut buf = [0u8; 1500];
                let mut last_expire = Instant::now();
                loop {
                    let mut got = false;
                    let sacn_rx = hub.sacn_rx.lock().unwrap().clone();
                    if let Some(s) = sacn_rx {
                        while let Ok((n, from)) = s.recv_from(&mut buf) {
                            got = true;
                            if let Some(p) = sacn::parse_packet(&buf[..n]) {
                                let _: Ingest = hub.table.lock().unwrap().ingest_sacn(&p, &from.ip().to_string(), Instant::now());
                            }
                        }
                    }
                    let arts: Vec<Arc<UdpSocket>> = hub.art.lock().unwrap().values().map(|(s, _)| s.clone()).collect();
                    for s in arts {
                        while let Ok((n, from)) = s.recv_from(&mut buf) {
                            got = true;
                            hub.on_artnet(&buf[..n], from);
                        }
                    }
                    if last_expire.elapsed() > Duration::from_millis(250) {
                        hub.table.lock().unwrap().expire(Instant::now());
                        last_expire = Instant::now();
                    }
                    if !got {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                }
            })
            .expect("spawn dmx-in thread");
    }

    fn on_artnet(&self, pkt: &[u8], from: SocketAddr) {
        let SocketAddr::V4(from) = from else { return };
        match artnet::opcode(pkt) {
            Some(artnet::OP_DMX) => {
                if let Some(d) = artnet::parse_artdmx(pkt) {
                    let own = self.local_ips().contains(from.ip())
                        && self.art_sent.lock().unwrap().get(&d.port_address).is_some_and(|q| q.contains(&d.sequence));
                    self.table.lock().unwrap().ingest_artnet(d.port_address, &d.data, &from.ip().to_string(), own, Instant::now());
                }
            }
            Some(artnet::OP_POLL_REPLY) => {
                if let Some(n) = artnet::parse_artpollreply(pkt) {
                    let mut nodes = self.nodes.lock().unwrap();
                    nodes.retain(|(x, _)| !(x.ip == n.ip && x.bind_index == n.bind_index));
                    nodes.push((n, Instant::now()));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    //! Real sockets on this machine: our sender + a second "console" + a fake Art-Net node.
    use super::*;
    use suite_core::dmx::sources::Protocol;

    fn wait_for(mut f: impl FnMut() -> bool) -> bool {
        for _ in 0..200 {
            if f() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn own_output_is_ignored_and_other_consoles_are_listed() {
        let hub = Arc::new(NetHub::new([0x11; 16]));
        hub.spawn_rx();
        let out: DmxOutput = DmxOutputConfig::Sacn { universe: 1, sacn_universe: 7, priority: 100, unicast_ip: None, source_name: String::new(), sync_universe: 0 }.into();
        hub.update_listening(std::slice::from_ref(&out));
        // Our output: channel 1 full.
        for _ in 0..5 {
            hub.send(&out, &[255; 512]).unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(wait_for(|| hub.table.lock().unwrap().sources(Protocol::Sacn, 7, Instant::now()).iter().any(|s| s.own)), "heard our own multicast");
        assert_eq!(hub.table.lock().unwrap().merged(Protocol::Sacn, 7), None, "our own packets never become input");
        // "Lightkey" on the same universe, same priority.
        let other = UdpSocket::bind("0.0.0.0:0").unwrap();
        let mut seq = SequenceCounters::default();
        let lk = SacnSource { cid: [0x22; 16], name: "Lightkey".into(), priority: 100, sync_universe: 0 };
        let mut d = vec![0u8; 512];
        d[0] = 40;
        for _ in 0..5 {
            other.send_to(&lk.data_packet(&mut seq, 7, &d), SocketAddrV4::new(sacn::multicast_addr(7), sacn::PORT)).unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(wait_for(|| hub.table.lock().unwrap().merged(Protocol::Sacn, 7).is_some_and(|m| m[0] == 40)));
        let srcs = hub.table.lock().unwrap().sources(Protocol::Sacn, 7, Instant::now());
        let others: Vec<_> = srcs.iter().filter(|s| !s.own).collect();
        assert_eq!(others.len(), 1);
        assert_eq!(others[0].name, "Lightkey");
        assert_eq!(others[0].out_of_order, 0);
        artnet_poll_reply_and_foreign_dmx(&hub);
    }

    #[test]
    fn sequence_numbers_keep_counting_across_outputs() {
        let hub = NetHub::new([0x33; 16]);
        let target = "127.0.0.1".to_string();
        // Unicast to this computer, read with a listener on 5568.
        let l = udp(SocketAddrV4::new(Ipv4Addr::LOCALHOST, sacn::PORT), true).unwrap();
        l.set_nonblocking(false).unwrap();
        l.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
        let mk = |p: u8| -> DmxOutput {
            DmxOutputConfig::Sacn { universe: 1, sacn_universe: 9, priority: p, unicast_ip: Some(target.clone()), source_name: String::new(), sync_universe: 0 }.into()
        };
        let mut seqs = Vec::new();
        let mut buf = [0u8; 700];
        for p in [100, 100, 120] {
            // A "rebuilt" output (different settings) still uses the same counter.
            hub.send(&mk(p), &[0; 512]).unwrap();
            let (n, _) = l.recv_from(&mut buf).unwrap();
            let pk = sacn::parse_packet(&buf[..n]).unwrap();
            assert_eq!(pk.cid, [0x33; 16]);
            seqs.push(pk.sequence);
        }
        assert_eq!(seqs, vec![0, 1, 2]);
        // Stopping: three "stream terminated" packets, still counting on.
        hub.terminate(&mk(100), &[0; 512]).unwrap();
        for want in [3, 4, 5] {
            let (n, _) = l.recv_from(&mut buf).unwrap();
            let pk = sacn::parse_packet(&buf[..n]).unwrap();
            assert!(pk.terminated());
            assert_eq!(pk.sequence, want);
        }
    }

    // Same hub as above: one process can only have one socket receiving unicast on 6454.
    fn artnet_poll_reply_and_foreign_dmx(hub: &Arc<NetHub>) {
        let node = UdpSocket::bind("127.0.0.1:0").unwrap();
        let reply = artnet::build_artpollreply(Ipv4Addr::new(127, 0, 0, 1), "Test node", "Fake 2-port node", 0, 0, &[0, 1]);
        node.send_to(&reply, ("127.0.0.1", artnet::PORT)).unwrap();
        assert!(wait_for(|| !hub.nodes.lock().unwrap().is_empty()), "ArtPollReply collected");
        assert_eq!(hub.nodes.lock().unwrap()[0].0.outputs, vec![0, 1]);
        // ArtDmx from another program on this computer (e.g. Lightkey): not ours — sequence we never sent.
        node.send_to(&artnet::build_artdmx(3, 200, &[9; 512]), ("127.0.0.1", artnet::PORT)).unwrap();
        assert!(wait_for(|| hub.table.lock().unwrap().merged(Protocol::ArtNet, 3).is_some_and(|d| d[0] == 9)));
    }
}
