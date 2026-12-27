#pragma once

#include <stdbool.h>

// The first picture: our logo, the version and how far the video is. In Rust.
// It covers the menu while the goggles start. It never keeps the pilot waiting:
// see startup_screen.rs for when it ends.

// Draw it. Call it before the menu is made, so that it is on the first frame.
void startup_screen_show(void);
// The screens are on, so its time starts.
void startup_screen_lit(void);
// Whether it is there. What needs a key press has to wait until then.
bool startup_screen_active(void);
