//! Connections: bytes in, bytes out, and nobody waits for a slow viewer.

use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::os::fd::{AsRawFd, RawFd};
use std::time::Instant;

use crate::media::Unbase64;

/// Listen on every address, new and old kind.
pub fn listen(port: u16) -> std::io::Result<TcpListener> {
    let listener = TcpListener::bind((Ipv6Addr::UNSPECIFIED, port))
        .or_else(|_| TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)))?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

/// Two sockets in a row for RTP and RTCP, the first with an even number, that
/// only talk to this viewer.
pub fn port_pair(own: IpAddr, viewer: IpAddr, ports: (u16, u16)) -> Option<(UdpSocket, UdpSocket)> {
    (6970..u16::MAX - 1).step_by(2).take(500).find_map(|port| {
        let open = |port: u16, to: u16| {
            let socket = UdpSocket::bind((own, port)).ok()?;
            socket.connect((viewer, to)).ok()?;
            socket.set_nonblocking(true).ok()?;
            Some(socket)
        };
        Some((open(port, ports.0)?, open(port + 1, ports.1)?))
    })
}

/// Read and forget what came in. True if there was something.
pub fn drain(socket: &UdpSocket) -> bool {
    let mut heard = false;
    while socket.recv(&mut [0; 1500]).is_ok() {
        heard = true;
    }
    heard
}

/// RTSP hidden in HTTP: answers and picture go out on a GET, and the requests
/// come in on a POST, in base64.
pub enum Role {
    Plain,
    /// Has the cookie that the POST will come with.
    TunnelOut(String),
    /// Passes on to this connection.
    TunnelIn(usize, Unbase64),
}

pub struct Connection {
    stream: TcpStream,
    pub own: IpAddr,
    pub viewer: IpAddr,
    pub input: Vec<u8>,
    output: Vec<u8>,
    sent: usize,
    pub role: Role,
    pub closed: bool,
    /// Close when everything has gone out.
    pub finish: bool,
    pub last_input: Instant,
    /// When bytes last went out, or when there were none to send.
    pub last_progress: Instant,
}

impl Connection {
    pub fn new(stream: TcpStream, now: Instant) -> std::io::Result<Self> {
        stream.set_nonblocking(true)?;
        stream.set_nodelay(true)?;
        Ok(Self {
            own: stream.local_addr().map(|a: SocketAddr| a.ip().to_canonical())?,
            viewer: stream.peer_addr().map(|a: SocketAddr| a.ip().to_canonical())?,
            stream,
            input: Vec::new(),
            output: Vec::new(),
            sent: 0,
            role: Role::Plain,
            closed: false,
            finish: false,
            last_input: now,
            last_progress: now,
        })
    }

    pub fn fd(&self) -> RawFd {
        self.stream.as_raw_fd()
    }

    /// Take in what is there, at most a buffer, so that one viewer cannot keep
    /// us from the others.
    pub fn receive(&mut self, now: Instant) {
        let mut buffer = [0; 16 * 1024];
        match self.stream.read(&mut buffer) {
            Ok(0) => self.closed = true,
            Ok(n) => {
                self.input.extend_from_slice(&buffer[..n]);
                self.last_input = now;
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
            Err(_) => self.closed = true,
        }
    }

    pub fn queued(&self) -> usize {
        self.output.len() - self.sent
    }

    pub fn queue(&mut self) -> &mut Vec<u8> {
        &mut self.output
    }

    pub fn send(&mut self, now: Instant) {
        while !self.closed && self.queued() > 0 {
            match self.stream.write(&self.output[self.sent..]) {
                Ok(0) => self.closed = true,
                Ok(n) => {
                    self.sent += n;
                    self.last_progress = now;
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => self.closed = true,
            }
        }
        self.output.drain(..std::mem::take(&mut self.sent));
        if self.output.is_empty() {
            self.last_progress = now;
            self.closed |= self.finish;
        }
    }
}
