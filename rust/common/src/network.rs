//! The goggles' own address.

use std::net::{Ipv4Addr, UdpSocket};
use std::os::fd::AsRawFd;

/// The one that this interface has now, such as `wlan0`.
pub fn address_of(interface: &str) -> Option<Ipv4Addr> {
    const SIOCGIFADDR: u32 = if cfg!(target_os = "linux") { 0x8915 } else { 0xc020_6921 };
    const NAME_SIZE: usize = 16;
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    // `struct ifreq`: the name with a zero behind it, and then a `sockaddr_in`.
    let mut request = [0u8; 40];
    request[..NAME_SIZE - 1].get_mut(..interface.len())?.copy_from_slice(interface.as_bytes());
    // SAFETY: at least as long as the struct is anywhere.
    let answer = unsafe { libc::ioctl(socket.as_raw_fd(), SIOCGIFADDR as _, request.as_mut_ptr()) };
    let [.., a, b, c, d] = *request.first_chunk::<24>()?;
    (answer == 0).then_some(Ipv4Addr::new(a, b, c, d))
}

#[test]
fn interfaces() {
    let name = if cfg!(target_os = "linux") { "lo" } else { "lo0" };
    assert_eq!(address_of(name), Some(Ipv4Addr::LOCALHOST));
    assert_eq!(address_of("none0"), None);
    assert_eq!(address_of("a name that is far too long"), None);
}
