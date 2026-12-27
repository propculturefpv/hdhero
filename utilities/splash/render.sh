#!/bin/sh
# Make the startup pictures from logo.svg. Needs rsvg-convert (librsvg), and
# ImageMagick for the small one.
cd "$(dirname "$0")" || exit 1
out=../../mkapp/app/resource/OSD/GOGGLE
render() {
    # Not quite black behind it: black is where the video shines through.
    rsvg-convert -w "$1" --background-color '#010101' logo.svg
}
render 1100 > $out/FHD/startup.png &&
# Fewer colors: a third of the size. In the large one the bands would show.
render 734 | convert png:- +dither -colors 200 -define png:compression-level=9 PNG8:$out/startup.png
