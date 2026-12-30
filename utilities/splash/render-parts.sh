#!/bin/sh
# Make the parts of logo.svg that move while the goggles start, for an SD card. They go to parts/.
# rust/app/src/startup_screen/parts.rs knows where each belongs. Needs rsvg-convert.
set -e
cd "$(dirname "$0")"
out=parts
mkdir -p "$out/FHD"
style=$(mktemp)
trap 'rm -f "$style"' EXIT
# NAME LEFT TOP WIDTH HEIGHT, in the 1200 by 600 of logo.svg.
part() {
    {
        for other in ribbon goggles name line; do
            [ "$other" = "$1" ] || echo "#part-$other { display: none }"
        done
    } > "$style"
    # A page of the size of the part, with the logo moved under it.
    for size in "11 12 $out/FHD" "11 18 $out"; do
        set -- "$1" "$2" "$3" "$4" "$5" $size
        rsvg-convert --stylesheet "$style" --page-width $(($4 * $6 / $7)) --page-height $(($5 * $6 / $7)) \
            --left=-$(($2 * $6 / $7)) --top=-$(($3 * $6 / $7)) -w $((1200 * $6 / $7)) logo.svg > "$8/startup-$1.png"
    done
}
# Multiples of 36, so that all of them are whole pixels in both sizes.
part ribbon 108 72 252 180
part goggles 324 36 576 288
part name 36 360 1116 216
