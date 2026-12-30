#!/bin/sh
# The two icons that blink, from the frames that icons.py made. Needs ImageMagick.
#     gifs.sh <output dir>
set -e
for folder in "$1/GOGGLE" "$1/GOGGLE/FHD"; do
    for name in lowBattery VrxTemp7; do
        # One palette for both frames: LVGL only reads files that have one.
        convert -delay 45 -loop 0 "$folder/$name-1.bmp" "$folder/$name-2.bmp" +dither +remap "$folder/$name.gif"
        rm "$folder/$name-1.bmp" "$folder/$name-2.bmp"
    done
done
