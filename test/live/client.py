#!/usr/bin/env python3
"""Talk to the live stream server and print what it says and sends.
   client.py STORY h264|h265 CLIP
Numbers that are random or depend on time are replaced by names."""
import re
import socket
import struct
import subprocess
import sys
import time
from pathlib import Path

PORT = 8554
URL = "rtsp://127.0.0.1:%d/hdzero" % PORT
story, codec, clip = sys.argv[1:4]


def clip_nals():
    data, at, out = Path(clip).read_bytes(), 0, []
    while at < len(data):
        size = struct.unpack_from("<I", data, at + 1)[0]
        out += re.split(b"\0\0\0\1", data[at + 5:at + 5 + size])[1:]
        at += 5 + size
    return out


class Client:
    def __init__(self, show=True):
        self.socket = socket.create_connection(("127.0.0.1", PORT), 5)
        self.socket.settimeout(5)
        self.data, self.sequence, self.session, self.show, self.packets = b"", 0, None, show, []

    def fill(self):
        more = self.socket.recv(65536)
        if not more:
            raise EOFError
        self.data += more

    def packet(self):
        while len(self.data) < 4:
            self.fill()
        assert self.data[:1] == b"$", self.data[:80]
        size = struct.unpack(">H", self.data[2:4])[0]
        while len(self.data) < 4 + size:
            self.fill()
        packet = (self.data[1], self.data[4:4 + size])
        self.data = self.data[4 + size:]
        return packet

    def ask(self, method, url=URL, headers=(), version="RTSP/1.0", raw=None):
        self.sequence += 1
        lines = ["%s %s %s" % (method, url, version), "CSeq: %d" % self.sequence]
        if self.session:
            lines.append("Session: " + self.session)
        lines += headers
        return self.send(raw or ("\r\n".join(lines) + "\r\n\r\n").encode(), method + " " + " ".join(headers))

    def send(self, request, name):
        self.socket.sendall(request)
        try:
            while True:
                while not self.data:
                    self.fill()
                if self.data[:1] == b"$":
                    self.packets.append(self.packet())
                    continue
                while b"\r\n\r\n" not in self.data:
                    self.fill()
                break
            head, self.data = self.data.split(b"\r\n\r\n", 1)
            size = re.search(rb"(?i)content-length: *(\d+)", head)
            size = int(size[1]) if size else 0
            while len(self.data) < size:
                self.fill()
            body, self.data = self.data[:size], self.data[size:]
        except (EOFError, ConnectionResetError):
            if self.show:
                print(">", name.strip(), "\n< closed")
            return ""
        except socket.timeout:
            if self.show:
                print(">", name.strip(), "\n< nothing")
            return ""
        text = (head + b"\r\n\r\n" + body).decode()
        session = re.search(r"Session: (\w+)", text)
        if session:
            self.session = session[1]
        if self.show:
            print(">", name.strip())
            print(re.sub(r"(?m)^", "< ", hide(text).replace("\r\n", "\n").rstrip()))
        return text


def hide(text):
    for pattern, new in ((r"(?m)^Date: .*GMT", "Date: DATE"), (r"Session: [0-9A-F]{8}\b", "Session: SESSION"),
                         (r"ssrc=[0-9A-F]{1,8}\b", "ssrc=SSRC"), (r"seq=\d+", "seq=N"), (r"rtptime=\d+", "rtptime=N"),
                         (r"server_port=\d+-\d+", "server_port=PORTS"), (r"o=- \d+ 1", "o=- TIME 1"),
                         (r"Content-Length: \d+", "Content-Length: N"), (r"npt=[1-9.\d]+\d-", "npt=N-"),
                         (r"239\.\d+\.\d+\.\d+|232\.\d+\.\d+\.\d+", "GROUP"), (r"Content-Base: rtsp://[\d.]+", "Content-Base: rtsp://IP"),
                         (r"rtsp://[\d.]+:", "rtsp://IP:"), (r"IN IP4 (127|172|192|10)\.[\d.]+", "IN IP4 IP"),
                         (r"source-filter: incl IN IP4 \* \S+", "source-filter: incl IN IP4 * IP"),
                         (r"(source|destination)=[\d.]+", r"\1=IP")):
        text = re.sub(pattern, new, text)
    return text


def unpack(packets):
    """RTP packets to NAL units. Checks numbering and the marker bit."""
    global largest
    out, part, last, times, marks, largest = [], None, None, [], 0, max(map(len, packets))
    for data in packets:
        first, second, number, stamp, source = struct.unpack_from(">BBHII", data)
        assert first == 0x80 and second & 127 == 96, data[:12].hex()
        assert last is None or number == (last + 1) & 0xFFFF, "packets lost: %s to %s" % (last, number)
        last = number
        if not times or times[-1] != stamp:
            times.append(stamp)
        marks += second >> 7
        data = data[12:]
        if codec == "h264":
            kind, head = data[0] & 31, 1
            piece = kind == 28
            if piece:
                start, end, nal = data[1] & 128, data[1] & 64, bytes([data[0] & 0xE0 | data[1] & 31])
                rest = data[2:]
        else:
            kind = data[0] >> 1 & 63
            piece = kind == 49
            if piece:
                start, end, nal = data[2] & 128, data[2] & 64, bytes([data[0] & 0x81 | (data[2] & 63) << 1, data[1]])
                rest = data[3:]
        if not piece:
            assert part is None
            out.append(data)
        elif start:
            part = nal + rest
        else:
            part += rest
            if end:
                out.append(part)
                part = None
    return out, times, marks


def promised(play, packet):
    numbers = re.search(r"seq=(\d+);rtptime=(\d+)", play)
    return bool(numbers) and struct.unpack_from(">HI", packet, 2) == (int(numbers[1]), int(numbers[2]))


def judge(nals, times, marks):
    """Compare with what went in."""
    print("largest packet fits Wi-Fi without being split:", largest <= 1472)
    want = clip_nals()
    start = next((i for i in range(len(want)) if (want * 2)[i:i + 5] == nals[:5]), None) # Headers repeat.
    if start is None:
        print("the first units are not in the clip:", [n[:6].hex() for n in nals[:5]], "want", [n[:6].hex() for n in want[:5]])
        return
    good = 0
    while good < len(nals) and nals[good] == want[(start + good) % len(want)]:
        good += 1
    if story != "multicast": # There the stream was there first.
        kind = nals[0][0] & 31 if codec == "h264" else nals[0][0] >> 1 & 63
        print("starts with stream headers and a key frame:", kind in (7, 32))
    print("every unit right:", good == len(nals))
    if good != len(nals):
        print("  unit %d of %d differs: %s" % (good, len(nals), nals[good][:8].hex()))
    steps = [(b - a) & 0xFFFFFFFF for a, b in zip(times, times[1:])]
    print("time steps of about 1/30 s: %s, one marker a picture: %s" % (
        steps and all(2800 <= s <= 3200 for s in steps), abs(marks - len(times)) <= 1))
    if "-v" in sys.argv:
        print(steps[:40], marks, len(times), file=sys.stderr)


def reports(packets):
    for data in packets:
        kinds = []
        while data:
            size = struct.unpack_from(">H", data, 2)[0] * 4 + 4
            kinds.append(data[1])
            if data[1] == 202:
                kinds[-1] = "202:item %d" % data[8]
            data = data[size:]
        yield kinds


def answers():
    c = Client()
    c.ask("OPTIONS")
    c.ask("DESCRIBE", headers=["Accept: application/sdp"])
    c.ask("DESCRIBE", URL.replace("hdzero", "nothing"))
    c.ask("DESCRIBE", URL + "/")
    c.ask("GET_PARAMETER")
    c.ask("PLAY")
    c.ask("RECORD")
    c.ask("FOO")
    c.ask("SETUP", URL + "/track9", ["Transport: RTP/AVP;unicast;client_port=40000-40001"])
    c.ask("SETUP", URL + "/track1", ["Transport: RTP/AVP;unicast;client_port=40000-40001"])
    c.ask("OPTIONS")
    c.ask("PAUSE")
    c.ask("GET_PARAMETER")
    c.ask("SET_PARAMETER")
    c.ask("TEARDOWN")
    c.ask("PLAY")
    c.session = "12345678"
    c.ask("PLAY")
    c.send(b"rubbish\r\n\r\n", "rubbish")
    c = Client()
    c.send(b"DESCRIBE rtsp://127.0.0.1/hdzero RTSP/1.0\r\n\r\n", "no CSeq")
    c = Client()
    c.socket.sendall(b"OPTIONS * RTSP/1.0\r\nCS")
    time.sleep(0.2)
    c.send(b"eq: 5\r\n\r\n", "in two parts")
    c = Client()
    c.socket.sendall(b"OPTIONS * RTSP/1.0\r\nCSeq: 1\r\n\r\nOPTIONS * RTSP/1.0\r\nCSeq: 2\r\n\r\n")
    c.send(b"", "two at once, 1")
    c.send(b"", "two at once, 2")
    c = Client()
    c.send(b"OPTIONS * RTSP/1.0\r\nX: " + b"a" * 30000 + b"\r\n\r\n", "far too long")


def tcp(show=True, seconds=3):
    c = Client(show)
    c.ask("DESCRIBE")
    c.ask("SETUP", URL + "/track1", ["Transport: RTP/AVP/TCP;unicast;interleaved=0-1"])
    play = c.ask("PLAY", headers=["Range: npt=0.000-"])
    while not any(channel == 0 for channel, _ in c.packets):
        c.packets.append(c.packet())
    print("numbers as promised:", promised(play, next(d for channel, d in c.packets if channel == 0)))
    end = time.time() + seconds
    while time.time() < end:
        c.packets.append(c.packet())
    c.ask("GET_PARAMETER")
    c.ask("TEARDOWN")
    judge(*unpack([d for channel, d in c.packets if channel == 0]))
    kinds = list(reports(d for channel, d in c.packets if channel == 1))
    print("first report:", kinds[0] if kinds else None)
    return c


def udp():
    rtp, rtcp = (socket.socket(socket.AF_INET, socket.SOCK_DGRAM) for _ in range(2))
    rtp.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4 << 20)
    rtp.bind(("127.0.0.1", 40000))
    rtcp.bind(("127.0.0.1", 40001))
    c = Client()
    c.ask("DESCRIBE")
    setup = c.ask("SETUP", URL + "/track1", ["Transport: RTP/AVP;unicast;client_port=40000-40001"])
    server = int(re.search(r"server_port=(\d+)", setup)[1])
    print("even port:", server % 2 == 0)
    play = c.ask("PLAY")
    rtp.settimeout(3)
    packets = [rtp.recv(65536)]
    print("numbers as promised:", promised(play, packets[0]))
    end = time.time() + 3
    while time.time() < end:
        data, sender = rtp.recvfrom(65536)
        packets.append(data)
    assert sender[1] == server
    rtp.settimeout(0.3)
    c.ask("TEARDOWN")
    judge(*unpack(packets))
    rtcp.settimeout(1)
    data, sender = rtcp.recvfrom(65536)
    print("first report:", next(reports([data])), "from the port above:", sender[1] == server + 1)
    try:
        while True:
            rtp.recvfrom(65536)
            packets.append(b"")
            assert time.time() < end + 2, "still sending after TEARDOWN"
    except socket.timeout:
        print("quiet after TEARDOWN")


def multicast():
    """The server sends to a group from the start. This runs with multicast=1."""
    c = Client()
    text = c.ask("DESCRIBE")
    setup = c.ask("SETUP", URL + "/track1", ["Transport: RTP/AVP;multicast"])
    group, port = re.search(r"destination=([\d.]+)", setup)[1], int(re.search(r"[^_]port=(\d+)", setup)[1])
    print("a source-specific group:", group.startswith("232."), "the same as in the description:", "IP4 " + group in text)
    own = subprocess.run(["hostname", "-i"], capture_output=True, text=True).stdout.split()[0]
    own = re.search(r"source=([\d.]+)", setup)[1] if not own else own
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4 << 20)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind((group, port))
    s.setsockopt(socket.IPPROTO_IP, 39, socket.inet_aton(group) + socket.inet_aton(own) + socket.inet_aton(own))
    s.settimeout(3)
    c.ask("PLAY")
    packets, end = [], time.time() + 3
    while time.time() < end:
        packets.append(s.recv(65536))
    c.ask("TEARDOWN")
    s.recv(65536)
    print("still sending after TEARDOWN")
    nals, times, marks = late_packets(packets)
    judge(nals, times, marks)


def two():
    """A second viewer joins, then the first leaves."""
    a, b = Client(False), Client(False)
    for c in (a, b):
        c.ask("SETUP", URL + "/track1", ["Transport: RTP/AVP/TCP;unicast;interleaved=0-1"])
        c.ask("PLAY")
        end = time.time() + 1
        while time.time() < end:
            a.packets.append(a.packet())
    a.socket.close()
    end = time.time() + 2
    while time.time() < end:
        b.packets.append(b.packet())
    for c in (a, b):
        nals, _, _ = unpack([d for channel, d in c.packets if channel == 0]) if c is a else late(c)
        want = clip_nals()
        text = b"".join(want)
        print("whole units: %s" % all(n in want for n in nals), "more than 25: %s" % (len(nals) > 25))


def restart():
    """The recorder ends and a new one starts. feed.c does that after 60 pictures."""
    c = Client(False)
    c.ask("SETUP", URL + "/track1", ["Transport: RTP/AVP/TCP;unicast;interleaved=0-1"])
    c.ask("PLAY")
    end = time.time() + 6.5
    c.socket.settimeout(0.5)
    while time.time() < end:
        try:
            c.packets.append(c.packet())
        except socket.timeout:
            pass
    nals, times, _ = unpack([d for channel, d in c.packets if channel == 0])
    want = clip_nals()
    print("whole units: %s, more than 90 pictures: %s" % (all(n in want for n in nals), len(times) > 90))
    steps = [(b - a) & 0xFFFFFFFF for a, b in zip(times, times[1:])]
    print("time goes on by itself:", all(90 <= s <= 3 * 90000 for s in steps))


def slow():
    """A viewer that takes nothing for a while, and then goes on."""
    c = Client(False)
    c.socket.close()
    c.socket = socket.socket()
    c.socket.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4096)
    c.socket.settimeout(5)
    c.socket.connect(("127.0.0.1", PORT))
    c.ask("SETUP", URL + "/track1", ["Transport: RTP/AVP/TCP;unicast;interleaved=0-1"])
    c.ask("PLAY")
    time.sleep(11)
    end = time.time() + 3
    while time.time() < end:
        c.packets.append(c.packet())
    nals, times, _ = unpack([d for channel, d in c.packets if channel == 0])
    want = clip_nals()
    print("whole units, in order: %s" % all(n in want for n in nals))
    gaps = [i for i, (a, b) in enumerate(zip(times, times[1:])) if (b - a) & 0xFFFFFFFF > 45000]
    print("pictures were left out:", len(gaps) > 0)


def killed():
    """The server gets a signal while someone watches."""
    c = Client(False)
    c.ask("SETUP", URL + "/track1", ["Transport: RTP/AVP/TCP;unicast;interleaved=0-1"])
    c.ask("PLAY")
    try:
        while True:
            c.packets.append(c.packet())
    except (EOFError, ConnectionResetError):
        print("the connection ends, after a picture:", len(c.packets) > 1)


def late(c):
    return late_packets([d for channel, d in c.packets if channel == 0])


def late_packets(packets):
    while packets: # It may join in the middle of a unit.
        try:
            return unpack(packets)
        except (AssertionError, TypeError):
            packets = packets[1:]
    raise AssertionError("nothing usable")


def at(transport):
    return URL.replace("8554", "80") if transport == "http" else URL


def ffmpeg():
    for transport in ("tcp", "udp", "http"):
        out = "/tmp/out.%s" % codec
        run = subprocess.run(["ffmpeg", "-nostdin", "-v", "warning", "-y", "-rtsp_transport", transport, "-i", at(transport), "-t", "2", "-f", "null", "-"],
                             capture_output=True, text=True, timeout=25)
        print("ffmpeg %s: exit %d" % (transport, run.returncode))
        info = subprocess.run(["ffprobe", "-v", "error", "-rtsp_transport", transport, "-show_entries",
                               "stream=codec_name,width,height,profile", "-of", "csv=p=0", at(transport)], capture_output=True, text=True, timeout=25)
        print("ffprobe %s: %s" % (transport, info.stdout.strip()))
        if "-v" in sys.argv:
            print(run.stderr, info.stderr, file=sys.stderr)


for _ in range(100):
    try:
        socket.create_connection(("127.0.0.1", PORT), 1).close()
        break
    except OSError:
        time.sleep(0.1)
{"answers": answers, "tcp": tcp, "udp": udp, "two": two, "ffmpeg": ffmpeg, "multicast": multicast, "restart": restart, "killed": killed, "slow": slow,
 "again": lambda: (tcp(False, 1.5), time.sleep(0.5), tcp(False, 1.5))}[story]()
