#pragma once

#ifdef __cplusplus
extern "C" {
#endif

#include "esp_loader.h"
#include <stdint.h>

void enable_esp32();
void disable_esp32();

// Functions that need to be implemented by the serial handler connected to the ESP32
void esp32_handler_set_uart(uint32_t fd_uart);
bool esp32_handler_process_byte(uint8_t byte);
void esp32_handler_timeout(); // handle a character read timeout

#ifdef __cplusplus
}
#endif
