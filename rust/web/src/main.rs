//! The web page alone, to try it on a desktop. On the goggles it is a part of
//! `rtspLive`, as each program brings all that it needs, and the flash is full.

use std::process::ExitCode;

fn main() -> ExitCode {
    web::main(std::env::args().skip(1))
}
