# cassetty

An internet radio player for the terminal that looks like a portable cassette deck: a smoked cassette window between two backlit needle meters, an amber dot-matrix display and a rolling counter, in black or silver with walnut cheeks.

![cassetty playing a station in a wide terminal, with the tuner dial and a speaker on each side](assets/screenshot.png)

It streams. Nothing is saved, recorded or downloaded. You find a station, listen and leave it running in a corner of the screen.

## What it does

- Plays MP3, AAC (including HE-AAC and HE-AACv2), Ogg Vorbis, Opus and FLAC streams, plain HTTP or HLS, with no ffmpeg or other player to install.
- Shows now playing from the stream's ICY metadata, and tells you plainly when a station sends no titles or sends junk instead of a track.
- Searches the [Radio Browser](https://www.radio-browser.info) directory of about 50,000 stations by name, tag or country, and ships with fourteen starter picks.
- Draws real VU meters from the audio it plays, with proper needle ballistics. Their lamps go out when the deck is paused or stopped, or the stream has failed or lost its link.
- Reconnects quietly when a stream drops. With a few seconds in the buffer you usually won't hear it.
- Remembers the last station and the volume, and resumes on the next launch.
- Makes use of a big terminal. From 184 by 35 the deck gets a tuner dial with the stations either side of this one, and a speaker on each side with cones that move with the music. In a terminal of 162 by 30 or larger, find and the station sheet open beside the deck instead of taking its place.

The left reel shows the buffer, so you can watch a dropout coming. The right reel fills with your time on the station, which is also what the counter shows.

## Install

cassetty runs on macOS and Linux. Windows isn't supported.

You need a Rust toolchain (1.88 or newer). On Linux you also need the ALSA development headers, which is `libasound2-dev` on Debian and Ubuntu and `alsa-lib-devel` on Fedora. PipeWire and PulseAudio both work through ALSA.

Install it straight from GitHub:

```sh
cargo install --git https://github.com/krfl/cassetty
```

Or clone the repository and build it locally:

```sh
git clone https://github.com/krfl/cassetty
cd cassetty
cargo install --path .
```

Either way the `cassetty` binary ends up in `~/.cargo/bin`.

## Use

```sh
cassetty
```

The first launch opens the starter picks. After that cassetty resumes the last station. To try a stream url without the deck:

```sh
cassetty play https://kexp.streamguys1.com/kexp160.aac
```

### Keys

| Key | Does |
|---|---|
| `space` | Play or pause. Pause holds the connection for 30 seconds |
| `s` | Stop |
| `n` `p` | Next or previous station in the list on the label |
| `+` `-` | Volume in 2 dB steps |
| `m` | Mute. The needles keep moving, they measure the stream |
| `/` | Find stations |
| `i` | Station information |
| `F` | Black or silver finish |
| `r` | Retry now when the link is lost |
| `?` | All the keys |
| `q` | Quit |

In find, `tab` changes between the starter picks and searching by name, tag or country, `o` changes the sort and `enter` plays the selected station. On the station sheet, `h` opens the homepage and `y` copies the stream url.

## Config

`~/.config/cassetty/config.toml` (or under `$XDG_CONFIG_HOME`):

```toml
finish = "auto"    # "auto", "black" or "silver"
ascii = false      # true draws the deck with ASCII characters only
```

With `auto` the finish follows your terminal: silver on a light background and black on a dark one. Truecolor is used when `COLORTERM` says `truecolor` or `24bit`, and 256 colours otherwise.

The deck is drawn with block, braille and box characters. If your font lacks them, or your terminal draws them double wide as some do in East Asian locales, set `ascii = true` or start cassetty with `CASSETTY_ASCII=1`. You get a coarser picture, dotted needles and plain digits, but everything lines up.

The last station and volume are kept in `~/.local/state/cassetty/state.json`.

## Notes

Station data comes from Radio Browser, which is public domain. cassetty sends a User-Agent, caches searches for the session and reports a click when you tune in, as the API asks. Streams, names and homepages belong to the stations.

SomaFM's terms don't allow third-party apps, so their streams are left out of search results.

The starter picks are public streams, either listed by the stations themselves or found in Radio Browser. If you run one of them and would rather it wasn't a default, open an issue and I'll take it out.

AAC decoding uses [rusty_aac](https://crates.io/crates/rusty_aac), a pure Rust decoder. Its authors say they wrote it independently from the ISO specification. Like any AAC implementation it comes with a copyright licence but no patent licence.

## Licence

MIT or Apache-2.0, at your option.
