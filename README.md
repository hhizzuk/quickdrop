# QuickDrop

Airdrop-style file transfer from iPhone → Windows over your local WiFi.
No cloud, no account, no cable.

## Usage

**First time only:**
1. Launch the QuickDrop app on Windows
2. On your iPhone, open Safari and type `http://quickdrop.local:53317`
3. Tap Share -> **Add to Home Screen**

**Every time after that:**
1. Tap the QuickDrop icon on your Home Screen
2. Tap **Choose File**, pick a photo or file -> it lands in your Windows
   `Downloads` folder automatically, with a live status log in the app

No QR scanning and no typing an IP each time - `quickdrop.local` is a fixed
Bonjour/mDNS hostname that resolves on your LAN regardless of which IP your
router hands out that day. If mDNS is blocked on a particular network (some
corporate/public WiFi does this), there's a QR/IP fallback in the app under
"Trouble with quickdrop.local?".

Both devices just need to be on the same WiFi network.

## Setup

### Prerequisites
- Rust + Cargo (https://rustup.rs)
- Node.js (for the Tauri CLI)
- Tauri v2 prerequisites for Windows: https://v2.tauri.app/start/prerequisites/
  (mainly: Microsoft C++ Build Tools + WebView2, which most Windows 10/11
  machines already have)

### Install & run
```bash
npm install -g @tauri-apps/cli
cd quickdrop
cargo tauri dev
```

The first `cargo tauri dev` will take a while — it's compiling all the Rust
dependencies (axum, image, qrcode, etc.). Subsequent runs are fast.

You'll need a placeholder icon at `src-tauri/icons/icon.png` (any 256x256 PNG)
for the tray icon to load — Tauri's `icon` CLI command can generate the full
icon set for you:
```bash
cargo tauri icon path/to/any-square-image.png
```

## How it works
- **Windows side (Rust/Tauri):** spins up a local `axum` HTTP server on
  `0.0.0.0:53317`, and advertises itself on the LAN as `quickdrop.local` via
  Bonjour/mDNS (`mdns-sd` crate), so the hostname stays fixed even if your
  router assigns a different IP each time.
- **iPhone side:** visiting `quickdrop.local` (or scanning the QR/IP
  fallback) loads a tiny embedded HTML page — no app install — served
  directly from the Rust binary. It's a plain file input that POSTs to
  `/upload` via `XMLHttpRequest`, which also gives us a real upload progress
  bar.
- Received files are streamed straight to disk (not buffered in memory) and
  land in your Windows Downloads folder. A Tauri event fires on
  start/success/failure so the desktop UI can show a live log.

## Why HTTP instead of WebRTC?
Both devices are on the same LAN, so a direct peer-to-peer WebRTC data
channel (with STUN/ICE negotiation) is extra complexity for no real benefit
here — a session token + straightforward multipart upload is simpler, more
reliable, and easier to demo live in an interview. It's a legitimate
trade-off, and one worth mentioning if asked ("I considered WebRTC, but on a
single LAN a lightweight HTTP transfer is more robust and has way fewer
failure modes").

## Stretch goals (good "v2" talking points)
- **WebRTC data channels** for true peer-to-peer transfer that also works
  across different networks (not just same-WiFi)
- **Multi-file / drag-and-drop** support on the iPhone page
- **Windows → iPhone** direction too (would need a lightweight iOS PWA
  "receiver" using the Web Share Target API)
- Transfer history persisted across app restarts (SQLite via `rusqlite`)
- Auto-updating the "Add to Home Screen" icon/name via a proper `manifest.json`

## Known rough edges to expect on first build
- Tauri v2's exact API surface (event emitting, tray icon config) has shifted
  across recent versions — if `cargo tauri dev` throws type errors on
  `app.emit(...)` or the tray config, check the installed `tauri` crate
  version against https://v2.tauri.app/ and adjust imports accordingly.
- Windows Firewall may prompt to allow the app network access on first run —
  accept it, or the iPhone won't be able to reach the server.
