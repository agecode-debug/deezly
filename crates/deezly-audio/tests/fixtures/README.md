# Audio test fixtures

Synthetic 440 Hz stereo tones, 0.5 s long, used by the `deezly-audio` format matrix
and seek tests. They contain no third-party audio and no metadata.

Generated once with FFmpeg 9.1 from a synthetic 44.1 kHz stereo PCM source:

```sh
ffmpeg -v error -y -f lavfi -i "sine=frequency=440:sample_rate=44100:duration=0.5" \
  -af "volume=4" -ac 2 -c:a pcm_s16le /tmp/tone44.wav
cp /tmp/tone44.wav tone.wav
ffmpeg -v error -y -i /tmp/tone44.wav -c:a flac -map_metadata -1 tone-flac16.flac
ffmpeg -v error -y -i /tmp/tone44.wav -ar 192000 -c:a flac -sample_fmt s32 \
  -map_metadata -1 tone-flac24-192.flac
ffmpeg -v error -y -i /tmp/tone44.wav -c:a libmp3lame -b:a 128k \
  -map_metadata -1 tone.mp3
ffmpeg -v error -y -i /tmp/tone44.wav -c:a aac -b:a 128k \
  -map_metadata -1 -movflags +faststart tone-aac.m4a
ffmpeg -v error -y -i /tmp/tone44.wav -c:a alac -map_metadata -1 tone-alac.m4a
ffmpeg -v error -y -i /tmp/tone44.wav -c:a libvorbis -q:a 4 \
  -map_metadata -1 tone-vorbis.ogg
rm -f /tmp/tone44.wav
```

| File | Codec | Rate | Channels | Bit depth | Duration | SHA-256 |
|---|---|---|---|---|---|---|
| `tone.wav` | PCM s16le | 44 100 Hz | 2 | 16 | 0.5 s | `f8934cd9425a49cdc05d601e58981d1b1a33594833a64d0bc76a4a0c07ca4c4a` |
| `tone-flac16.flac` | FLAC | 44 100 Hz | 2 | 16 | 0.5 s | `88f8e3f95521c0ba1e46de215564117a139f07215b70f2dbaf37a814522aabb9` |
| `tone-flac24-192.flac` | FLAC | 192 000 Hz | 2 | 24 | 0.5 s | `7d82d4f3b6c06159578d43c9d4e80ae2cfa34b4a21d3874949cff0546ca1971b` |
| `tone.mp3` | MP3 | 44 100 Hz | 2 | — | 0.5 s | `deb4a5691ded455397be063cd8829ca2fa56011e132d9f0a8c196929ad220e15` |
| `tone-aac.m4a` | AAC-LC | 44 100 Hz | 2 | — | 0.5 s | `25d3aff8af39f0fb6274213c41029fd367fdc6d82d47a4292243058b4bd3a1ec` |
| `tone-alac.m4a` | ALAC | 44 100 Hz | 2 | 16 | 0.5 s | `70663e94c3a3d88af76cdd9ee3d6e11cc54fad57fdbfec3256a4fbbd6e0b73d8` |
| `tone-vorbis.ogg` | Vorbis | 44 100 Hz | 2 | — | 0.5 s | `f5af0d8696ee3656f77548e05c0bd7d0c21633068e5656619f5e132b7c95adea` |

The tones are audible after the `volume=4` filter (about -9 dB peak before
encoding) so decode tests can assert non-silent RMS. `tone-flac24-192.flac` is
the only source above 48 kHz and exercises the resampling path when the output
device only supports 48 kHz or 44.1 kHz.
