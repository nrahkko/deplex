#!/bin/sh
# Testilähetys suoran TV:n läpiviennille (Ylen nettilähetyksen rakenne, testipalvelimen
# /_yle/-polut): video ja kaksi erillistä ääniraitaa fMP4-paloina, 30 × 2 s silmukka.
#
# Ylen oikea lähetys on H.264/AAC MPEG-TS:nä. Playwrightin Chromium ei pura H.264:ää
# eikä AAC:ta, joten testissä on VP9/Opus fMP4:nä — ytimen läpivienti ei katso sisältöä.
# Käyttö: sh tools/testi/tee_suora_media.sh   (tekee vain, jos hakemistoa ei ole)
set -e
cd "$(dirname "$0")/media"
[ -f suora/video/seg_029.m4s ] && exit 0
rm -rf suora
mkdir -p suora/video suora/aani_fin suora/aani_swe

hls() {
  # $1 = kohdehakemisto, loput = ffmpegin syöte ja koodekit
  dir=$1; shift
  ffmpeg -hide_banner -loglevel error -y "$@" -t 60 \
    -f hls -hls_time 2 -hls_playlist_type vod -hls_segment_type fmp4 \
    -hls_fmp4_init_filename init.mp4 -hls_segment_filename "$dir/seg_%03d.m4s" "$dir/lista.m3u8"
  rm -f "$dir/lista.m3u8"
}

hls suora/video -f lavfi -i "testsrc2=size=320x180:rate=25" \
  -c:v libvpx-vp9 -b:v 90k -deadline realtime -cpu-used 8 -row-mt 1 -g 50 -keyint_min 50 -pix_fmt yuv420p -an
hls suora/aani_fin -f lavfi -i "sine=frequency=440:sample_rate=48000" -ac 2 -c:a libopus -b:a 32k -vn
hls suora/aani_swe -f lavfi -i "sine=frequency=660:sample_rate=48000" -ac 2 -c:a libopus -b:a 32k -vn
ls suora/video | wc -l
