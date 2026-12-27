#pragma once

// Saves the flight controller OSD as text next to each recording, as a .srt
// subtitle file with the same name. Most video players pick it up by themselves.
void *thread_telemetry_srt(void *unused);
