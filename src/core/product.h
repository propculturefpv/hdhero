#pragma once

// The one place for the product's name, version and web page. The menus use it,
// and mkapp/mkapp_ota.sh and nix/app.nix read PRODUCT_VERSION for the package.
// File names inside the firmware package must not change with it: stock goggles
// look for those.
#define PRODUCT_NAME    "HD Hero"
#define PRODUCT_VERSION "0.1.0-rc1"
// Shown on the Firmware page and in the startup notice. Empty means not shown.
#define PRODUCT_URL     ""
#define PRODUCT_BASED_ON "Based on Ripples 1.2.3 and the official HDZero firmware."
#define PRODUCT_DISCLAIMER "Unofficial firmware. Not made, endorsed or supported by HDZero or Divimath."
