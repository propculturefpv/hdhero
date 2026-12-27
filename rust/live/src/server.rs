//! The server: one thread that waits for the network and for pictures.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, UdpSocket};
use std::os::fd::{AsRawFd, RawFd};
use std::time::{Duration, Instant};

use hdhero_common::share::{Frame, Reader};
use hdhero_common::{debug, error, info, warning};

use crate::media::{units, Codec, Headers, Unbase64};
use crate::net::{drain, listen, port_pair, Connection, Role};
use crate::rtp::{packets, random, Clock, Packet, Sender};
use crate::rtsp::{self, answer, host, Description, Input, Request, Transport, METHODS, TRACK};

const GROUP_PORT: u16 = 18888;
const MOST_CONNECTIONS: usize = 32;
/// A viewer that is this many bytes behind gets no more until it caught up:
/// about a second of picture. Then it goes on with a key frame.
const FAR_BEHIND: usize = 512 * 1024;
/// How long a viewer that takes nothing at all is kept.
const STUCK: Duration = Duration::from_secs(15);
const SILENT: Duration = Duration::from_secs(rtsp::TIMEOUT_SECS);
/// The encoder takes a moment to start, and the description needs its headers.
const DESCRIBE_WAIT: Duration = Duration::from_secs(5);
/// Between DESCRIBE and SETUP, do not stop and start the encoder.
const LINGER: Duration = Duration::from_secs(10);
/// Without a key frame for so long, go on with any picture. It repairs itself as
/// the stream goes on.
const KEY_WAIT: Duration = Duration::from_secs(2);
const POLL_BUSY: Duration = Duration::from_millis(5);
const POLL_IDLE: Duration = Duration::from_millis(100);

pub struct Settings {
    pub codec: Codec,
    pub name: String,
    pub port: u16,
    pub multicast: bool,
}

/// How the packets get to a viewer.
enum Way {
    /// Between the answers on a connection: its number and the channels.
    Tcp(usize, u8, u8),
    Udp(UdpSocket, UdpSocket),
    /// The packets for the group are this viewer's, too.
    Group,
}

struct Session {
    way: Way,
    sender: Sender,
    playing: bool,
    /// Skips pictures until the next key frame, since this time.
    lost: Option<Instant>,
    last_heard: Instant,
}

/// Everyone gets the same packets.
struct Group {
    address: IpAddr,
    rtp: UdpSocket,
    rtcp: UdpSocket,
    sender: Sender,
}

pub struct Server {
    settings: Settings,
    listeners: Vec<TcpListener>,
    connections: BTreeMap<usize, Connection>,
    next_connection: usize,
    sessions: BTreeMap<String, Session>,
    group: Option<Group>,
    /// DESCRIBE requests that wait for the stream's headers.
    waiting: Vec<(usize, String, Instant)>,

    reader: Option<Reader>,
    /// Told to start or stop the picture, whether someone watches or not.
    told: Option<bool>,
    linger_until: Instant,
    last_picture: Instant,
    headers: Headers,
    /// Units that belong to the next picture.
    pending: Vec<u8>,
    clock: Clock,
    started: Instant,
    /// Tells one run of the server from the next.
    version: u64,
    host_name: String,
}

impl Server {
    pub fn new(settings: Settings) -> std::io::Result<Self> {
        let now = Instant::now();
        let mut listeners = vec![listen(settings.port)?];
        // For viewers behind something that only lets web traffic through.
        match [80, 8000, 8080].into_iter().find_map(|port| Some((port, listen(port).ok()?))) {
            Some((port, listener)) => {
                debug!("RTSP over HTTP on port {port}");
                listeners.push(listener);
            }
            None => warning!("no port for RTSP over HTTP"),
        }
        info!("live stream: rtsp://<address>:{}/{} {:?}", settings.port, settings.name, settings.codec);
        let host_name = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default().trim().to_owned();
        Ok(Self {
            group: settings.multicast.then(|| Group::new(now)).transpose()?,
            settings,
            listeners,
            connections: BTreeMap::new(),
            next_connection: 0,
            sessions: BTreeMap::new(),
            waiting: Vec::new(),
            reader: None,
            told: None,
            linger_until: now,
            last_picture: now,
            headers: Headers::default(),
            pending: Vec::new(),
            clock: Clock::new(),
            started: now,
            version: hdhero_common::time::now() as u64 * 1_000_000 + random() % 1_000_000,
            host_name,
        })
    }

    /// Start or stop the picture by command. A new viewer starts it again.
    pub fn tell(&mut self, on: bool) {
        self.told = Some(on);
    }

    /// Wait a moment for something to happen, and deal with it.
    pub fn step(&mut self) {
        self.poll();
        let now = Instant::now();
        self.accept(now);
        let ids: Vec<usize> = self.connections.keys().copied().collect();
        for id in ids {
            if let Some(connection) = self.connections.get_mut(&id) {
                connection.receive(now);
            }
            self.serve(id, now);
        }
        self.watch_picture(now);
        self.answer_waiting(now);
        self.send_pictures(now);
        self.send_reports(now);
        for connection in self.connections.values_mut() {
            connection.send(now);
        }
        self.clean_up(now);
    }

    fn poll(&self) {
        let mut wanted: Vec<libc::pollfd> = Vec::new();
        let mut add = |fd: RawFd, out: bool| {
            let events = if out { libc::POLLIN | libc::POLLOUT } else { libc::POLLIN };
            wanted.push(libc::pollfd { fd, events, revents: 0 });
        };
        self.listeners.iter().for_each(|l| add(l.as_raw_fd(), false));
        self.connections.values().for_each(|c| add(c.fd(), c.queued() > 0));
        let timeout = if self.reader.is_some() { POLL_BUSY } else { POLL_IDLE };
        // SAFETY: the pointer and length are those of the vector.
        unsafe { libc::poll(wanted.as_mut_ptr(), wanted.len() as _, timeout.as_millis() as _) };
    }

    fn accept(&mut self, now: Instant) {
        for listener in &self.listeners {
            while let Ok((stream, _)) = listener.accept() {
                if self.connections.len() >= MOST_CONNECTIONS {
                    warning!("too many connections");
                    continue;
                }
                match Connection::new(stream, now) {
                    Ok(connection) => {
                        debug!("connection {} from {}", self.next_connection, connection.viewer);
                        self.connections.insert(self.next_connection, connection);
                        self.next_connection += 1;
                    }
                    Err(e) => error!("connection: {e}"),
                }
            }
        }
    }

    /// Deal with everything this connection sent.
    fn serve(&mut self, id: usize, now: Instant) {
        loop {
            let Some(connection) = self.connections.get_mut(&id) else { return };
            if let Role::TunnelIn(to, decoder) = &mut connection.role {
                let (to, mut plain) = (*to, Vec::new());
                decoder.feed(&std::mem::take(&mut connection.input), &mut plain);
                if plain.is_empty() {
                    return;
                }
                match self.connections.get_mut(&to) {
                    Some(target) => {
                        target.input.extend_from_slice(&plain);
                        target.last_input = now;
                    }
                    None => {
                        self.connections.remove(&id);
                        return;
                    }
                }
                return self.serve(to, now);
            }
            // Answers go out in order, so nothing overtakes a waiting DESCRIBE.
            if connection.finish || self.waiting.iter().any(|(waiting, ..)| *waiting == id) {
                return;
            }
            match rtsp::next(&mut connection.input) {
                Input::Wait => return,
                Input::Hopeless => {
                    connection.closed = true;
                    return;
                }
                Input::Data => self.heard_from(id, now),
                Input::Rubbish => self.say(id, &answer("400 Bad Request", None, &allow())),
                Input::Request(request) if request.version.starts_with("HTTP/") => self.http(id, &request),
                Input::Request(request) => {
                    if let Some(text) = self.rtsp(id, &request, now) {
                        self.say(id, &text);
                    }
                }
            }
        }
    }

    fn say(&mut self, id: usize, text: &str) {
        if let Some(connection) = self.connections.get_mut(&id) {
            connection.queue().extend_from_slice(text.as_bytes());
        }
    }

    /// The sessions that send on this connection are alive.
    fn heard_from(&mut self, id: usize, now: Instant) {
        for session in self.sessions.values_mut() {
            if matches!(session.way, Way::Tcp(connection, ..) if connection == id) {
                session.last_heard = now;
            }
        }
    }

    fn http(&mut self, id: usize, request: &Request) {
        let cookie = request.header("x-sessioncookie").map(str::to_owned);
        let date = rtsp::date(hdhero_common::time::now());
        match (request.method.as_str(), cookie) {
            ("GET", Some(cookie)) => {
                self.say(
                    id,
                    &format!(
                        "HTTP/1.0 200 OK\r\nDate: {date}\r\nCache-Control: no-cache\r\nPragma: no-cache\r\n\
                         Content-Type: application/x-rtsp-tunnelled\r\n\r\n"
                    ),
                );
                if let Some(connection) = self.connections.get_mut(&id) {
                    connection.role = Role::TunnelOut(cookie);
                }
            }
            ("POST", Some(cookie)) => {
                let out =
                    self.connections.iter().find(|(_, c)| matches!(&c.role, Role::TunnelOut(own) if *own == cookie));
                let out = out.map(|(out, _)| *out);
                if let Some(connection) = self.connections.get_mut(&id) {
                    match out {
                        Some(out) => connection.role = Role::TunnelIn(out, Unbase64::default()),
                        None => connection.closed = true,
                    }
                }
            }
            _ => {
                self.say(id, &format!("HTTP/1.0 405 Method Not Allowed\r\nDate: {date}\r\n\r\n"));
                if let Some(connection) = self.connections.get_mut(&id) {
                    connection.finish = true;
                }
            }
        }
    }

    /// `None`: the answer comes later.
    fn rtsp(&mut self, id: usize, request: &Request, now: Instant) -> Option<String> {
        let Some(cseq) = request.header("CSeq") else {
            return Some(answer("400 Bad Request", None, &allow()));
        };
        let reply = |status: &str, extra: &str| Some(answer(status, Some(cseq), extra));
        if !METHODS.split(", ").any(|method| method == request.method) {
            return reply("405 Method Not Allowed", &allow());
        }
        self.heard_from(id, now);
        let name = request.session().map(str::to_owned);
        if let Some(session) = name.as_ref().and_then(|name| self.sessions.get_mut(name)) {
            session.last_heard = now;
        } else if name.is_some() && request.method != "DESCRIBE" {
            return reply("454 Session Not Found", "");
        }
        match request.method.as_str() {
            "OPTIONS" => reply("200 OK", &format!("Public: {METHODS}\r\n")),
            "DESCRIBE" if request.path() == self.settings.name => {
                self.told = None;
                self.linger_until = now + DESCRIBE_WAIT;
                self.waiting.push((id, cseq.to_owned(), now + DESCRIBE_WAIT));
                None
            }
            "DESCRIBE" => reply("404 Stream Not Found", ""),
            "SETUP" => {
                let track = request.path().strip_prefix(&self.settings.name);
                if !track.is_some_and(|rest| rest.is_empty() || rest.strip_prefix('/') == Some(TRACK)) {
                    return reply("404 Stream Not Found", "");
                }
                match self.set_up(id, request.transport(), now) {
                    Ok((way, line)) => {
                        let name = name.unwrap_or_else(|| format!("{:08X}", random() as u32 | 1));
                        let sender = Sender::new(now);
                        let session = Session { way, sender, playing: false, lost: Some(now), last_heard: now };
                        self.sessions.insert(name.clone(), session);
                        self.told = None;
                        let timeout = rtsp::TIMEOUT_SECS;
                        reply("200 OK", &format!("Transport: {line}\r\nSession: {name};timeout={timeout}\r\n"))
                    }
                    Err(status) => reply(status, ""),
                }
            }
            method => {
                let Some((name, session)) = name.and_then(|name| Some((name.clone(), self.sessions.get_mut(&name)?)))
                else {
                    return reply("454 Session Not Found", "");
                };
                match method {
                    "PLAY" => {
                        if !session.playing {
                            // Start with a key frame and with numbers of its own.
                            (session.playing, session.lost) = (true, Some(now));
                            session.sender = Sender::new(now);
                        }
                        let (sender, begin) = match (&session.way, &self.group) {
                            (Way::Group, Some(group)) => (&group.sender, (now - self.started).as_secs_f32()),
                            _ => (&session.sender, 0.0),
                        };
                        // Numbers are only known for sure before the first packet.
                        let numbers = match sender.started() {
                            false => format!(";seq={};rtptime={}", sender.sequence, sender.first_time),
                            true => format!(";seq={}", sender.sequence),
                        };
                        let own = self.connections.get(&id).map(|c| host(c.own)).unwrap_or_default();
                        let url = format!("rtsp://{own}:{}/{}/{TRACK}", self.settings.port, self.settings.name);
                        info!("session {name} plays");
                        reply(
                            "200 OK",
                            &format!("Range: npt={begin:.3}-\r\nSession: {name}\r\nRTP-Info: url={url}{numbers}\r\n"),
                        )
                    }
                    "PAUSE" => {
                        session.playing = false;
                        reply("200 OK", &format!("Session: {name}\r\n"))
                    }
                    "TEARDOWN" => {
                        info!("session {name} ends");
                        self.sessions.remove(&name);
                        reply("200 OK", "")
                    }
                    _ => reply("200 OK", &format!("Session: {name}\r\n")), // Viewers use these to stay alive.
                }
            }
        }
    }

    fn set_up(&self, id: usize, wish: Option<Transport>, now: Instant) -> Result<(Way, String), &'static str> {
        const NO: &str = "461 Unsupported Transport";
        let connection = self.connections.get(&id).ok_or(NO)?;
        let (own, viewer) = (connection.own, connection.viewer);
        let ends = format!("destination={viewer};source={own}");
        match (wish.ok_or(NO)?, &self.group) {
            (Transport::Tcp(rtp, rtcp), _) => {
                let line = format!("RTP/AVP/TCP;unicast;{ends};interleaved={rtp}-{rtcp}");
                Ok((Way::Tcp(id, rtp, rtcp), line))
            }
            (Transport::Udp(_), Some(group)) => {
                debug!("group {} up for {:?}", group.address, now - self.started);
                let line = format!(
                    "RTP/AVP;multicast;destination={};source={own};port={GROUP_PORT}-{};ttl=255",
                    group.address,
                    GROUP_PORT + 1
                );
                Ok((Way::Group, line))
            }
            (Transport::Udp(ports), None) => {
                let ports = ports.ok_or(NO)?;
                let (rtp, rtcp) = port_pair(own, viewer, ports).ok_or("500 Internal Server Error")?;
                let port = rtp.local_addr().map(|a: SocketAddr| a.port()).map_err(|_| "500 Internal Server Error")?;
                let line = format!(
                    "RTP/AVP;unicast;{ends};client_port={}-{};server_port={port}-{}",
                    ports.0,
                    ports.1,
                    port + 1
                );
                Ok((Way::Udp(rtp, rtcp), line))
            }
        }
    }

    /// Ask the recorder for the picture while someone wants it.
    fn watch_picture(&mut self, now: Instant) {
        let watched = !self.sessions.is_empty() || !self.waiting.is_empty() || now < self.linger_until;
        let wanted = self.told.unwrap_or(watched || self.group.is_some());
        if !wanted {
            if self.reader.take().is_some() {
                info!("picture no longer needed");
            }
            return;
        }
        if let Some(reader) = &self.reader {
            if now - self.last_picture < Duration::from_secs(1) {
                return;
            }
            // Perhaps the recorder ended, or a new one started.
            if !reader.is_stale() {
                reader.ask();
                return;
            }
        }
        if self.reader.is_none() && now < self.last_picture {
            return; // Failed a moment ago.
        }
        self.reader = None; // Lets go of the old memory first.
        self.headers = Headers::default();
        self.pending.clear();
        self.last_picture = now;
        match Reader::connect() {
            Ok(reader) => {
                info!("picture wanted");
                self.reader = Some(reader);
            }
            Err(e) => {
                error!("shared memory: {e}");
                self.last_picture = now + Duration::from_secs(1);
            }
        }
    }

    fn answer_waiting(&mut self, now: Instant) {
        let known = self.headers.complete(self.settings.codec);
        let (ready, waiting) =
            std::mem::take(&mut self.waiting).into_iter().partition(|(_, _, until)| known || now >= *until);
        self.waiting = waiting;
        let ready: Vec<(usize, String, Instant)> = ready;
        for (id, cseq, _) in ready {
            let Some(own) = self.connections.get(&id).map(|c| c.own) else { continue };
            if !known {
                warning!("no picture yet to describe");
            }
            let name = &self.settings.name;
            let text = Description {
                name,
                codec: self.settings.codec,
                headers: &self.headers,
                own,
                group: self.group.as_ref().map(|group| (group.address, GROUP_PORT)),
                started: self.version,
            }
            .text();
            let base = format!("rtsp://{}:{}/{name}/", host(own), self.settings.port);
            let extra = format!(
                "Content-Base: {base}\r\nContent-Type: application/sdp\r\nContent-Length: {}\r\n\r\n{text}",
                text.len()
            );
            self.say(id, &answer("200 OK", Some(&cseq), &extra));
            self.linger_until = now + LINGER;
            self.serve(id, now); // It may have sent more meanwhile.
        }
    }

    fn send_pictures(&mut self, now: Instant) {
        while let Some(picture) = self.reader.as_mut().and_then(Reader::read) {
            self.last_picture = now;
            let codec = self.settings.codec;
            units(picture.data).for_each(|unit| self.headers.learn(codec, unit));
            self.pending.extend_from_slice(picture.data);
            let key = match picture.frame {
                Some(Frame::Key) => true,
                Some(Frame::Delta) => false,
                Some(Frame::Headers) | None => continue, // Goes with the picture after it.
            };
            let time = self.clock.picture(picture.millis, now);
            let parts = packets(codec, units(&self.pending));
            self.pending.clear();
            for session in self.sessions.values_mut().filter(|session| session.playing) {
                session.send(&parts, time, key, now, &mut self.connections);
            }
            if let Some(group) = &mut self.group {
                group.send(&parts, time);
            }
        }
    }

    fn send_reports(&mut self, now: Instant) {
        for session in self.sessions.values_mut() {
            if let Way::Udp(rtp, rtcp) = &session.way {
                if drain(rtcp) | drain(rtp) {
                    session.last_heard = now;
                }
            }
            if !session.playing || matches!(session.way, Way::Group) {
                continue;
            }
            let Some(report) = session.sender.report(&self.clock, now, &self.host_name) else { continue };
            match &session.way {
                Way::Tcp(id, _, channel) => {
                    if let Some(connection) = self.connections.get_mut(id) {
                        frame(connection.queue(), *channel, |out| out.extend_from_slice(&report));
                    }
                }
                Way::Udp(_, rtcp) => drop(rtcp.send(&report)),
                Way::Group => {}
            }
        }
        if let Some(group) = &mut self.group {
            if let Some(report) = group.sender.report(&self.clock, now, &self.host_name) {
                let _ = group.rtcp.send(&report);
            }
            drain(&group.rtcp);
        }
    }

    /// Forget everyone who is gone.
    fn clean_up(&mut self, now: Instant) {
        let sessions = &self.sessions;
        let mut gone = Vec::new();
        for (id, connection) in &self.connections {
            let stuck = now - connection.last_progress > STUCK;
            let used = sessions.values().any(|session| matches!(session.way, Way::Tcp(own, ..) if own == *id));
            // A tunnel's way in is quiet, and so is a viewer with UDP.
            let quiet = matches!(connection.role, Role::Plain) && !used && sessions.is_empty();
            if connection.closed || stuck || (quiet && now - connection.last_input > SILENT) {
                gone.push(*id);
            }
        }
        // The two halves of a tunnel go together.
        for (id, connection) in &self.connections {
            if matches!(connection.role, Role::TunnelIn(to, _) if gone.contains(&to) || !self.connections.contains_key(&to))
            {
                gone.push(*id);
            }
        }
        for id in gone {
            if self.connections.remove(&id).is_some() {
                debug!("connection {id} closed");
            }
        }
        let connections = &self.connections;
        self.waiting.retain(|(id, ..)| connections.contains_key(id));
        self.sessions.retain(|name, session| {
            let connected = !matches!(session.way, Way::Tcp(id, ..) if !connections.contains_key(&id));
            let keep = connected && now - session.last_heard < SILENT;
            if !keep {
                info!("session {name} is gone");
            }
            keep
        });
    }
}

fn allow() -> String {
    format!("Allow: {METHODS}\r\n")
}

/// Put data between the answers on a connection.
fn frame(out: &mut Vec<u8>, channel: u8, write: impl FnOnce(&mut Vec<u8>)) {
    let start = out.len();
    out.extend_from_slice(&[b'$', channel, 0, 0]);
    write(out);
    let length = (out.len() - start - 4) as u16;
    out[start + 2..start + 4].copy_from_slice(&length.to_be_bytes());
}

impl Session {
    fn send(
        &mut self,
        parts: &[Packet],
        time: u32,
        key: bool,
        now: Instant,
        connections: &mut BTreeMap<usize, Connection>,
    ) {
        let good = key || self.lost.is_none_or(|since| now - since > KEY_WAIT);
        match &self.way {
            Way::Tcp(id, channel, _) => {
                let Some(connection) = connections.get_mut(id) else { return };
                let queued = connection.queued();
                if self.lost.is_none() && queued > FAR_BEHIND {
                    warning!("connection {id} is too slow, waiting for a key frame");
                    self.lost = Some(now);
                    return;
                }
                if !good || (self.lost.is_some() && queued > FAR_BEHIND / 4) {
                    return;
                }
                for part in parts {
                    frame(connection.queue(), *channel, |out| self.sender.packet(part, time, out));
                }
            }
            Way::Udp(..) if !good => return,
            Way::Udp(rtp, _) => send_all(rtp, &mut self.sender, parts, time),
            Way::Group => {}
        }
        self.lost = None;
    }
}

/// What does not fit in the socket's buffer is lost, as anywhere with UDP.
fn send_all(socket: &UdpSocket, sender: &mut Sender, parts: &[Packet], time: u32) {
    let mut packet = Vec::with_capacity(1500);
    for part in parts {
        packet.clear();
        sender.packet(part, time, &mut packet);
        let _ = socket.send(&packet);
    }
}

impl Group {
    fn new(now: Instant) -> std::io::Result<Self> {
        // 232.x is for groups with one known sender. The first 256 are taken.
        let number = random() as u32 & 0xFF_FFFF;
        let address = Ipv4Addr::from(232 << 24 | number.max(256)).into();
        let open = |port: u16| {
            let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?;
            socket.set_multicast_ttl_v4(255)?;
            socket.set_nonblocking(true)?;
            Ok::<_, std::io::Error>(socket)
        };
        let group = Self { address, rtp: open(GROUP_PORT)?, rtcp: open(GROUP_PORT + 1)?, sender: Sender::new(now) };
        group.connect();
        Ok(group)
    }

    /// Fails while there is no network yet.
    fn connect(&self) -> bool {
        self.rtp.connect((self.address, GROUP_PORT)).is_ok()
            && self.rtcp.connect((self.address, GROUP_PORT + 1)).is_ok()
    }

    fn send(&mut self, parts: &[Packet], time: u32) {
        if self.rtp.peer_addr().is_ok() || self.connect() {
            send_all(&self.rtp, &mut self.sender, parts, time);
        }
    }
}
