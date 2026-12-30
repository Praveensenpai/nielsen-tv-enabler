<div align="center">

# nielsen-tv-enabler

**Keeps Nielsen's accessibility service active on Android TV and dismisses "Who is watching?" prompts automatically.**

[![Download Latest](https://img.shields.io/badge/Download-Latest_Release-89b4fa?style=for-the-badge&logo=github&logoColor=1e1e2e)](https://github.com/Praveensenpai/nielsen-tv-enabler/releases/latest)
[![Quick Start](https://img.shields.io/badge/Quick_Start-Install-a6e3a1?style=for-the-badge&logo=linux&logoColor=1e1e2e)](#quick-start)
[![Usage](https://img.shields.io/badge/Usage-Commands-cba6f7?style=for-the-badge&logo=gnubash&logoColor=1e1e2e)](#usage)
[![Report Issue](https://img.shields.io/badge/Support-Issues-f38ba8?style=for-the-badge&logo=github&logoColor=1e1e2e)](https://github.com/Praveensenpai/nielsen-tv-enabler/issues)

![Release](https://img.shields.io/github/v/release/Praveensenpai/nielsen-tv-enabler?style=flat-square&color=cba6f7)
![Platform](https://img.shields.io/badge/Platform-Linux-FCC624?style=flat-square&logo=linux&logoColor=black)
![License](https://img.shields.io/badge/License-MIT-89b4fa?style=flat-square)

</div>

---

## <img src="https://api.iconify.design/lucide/monitor.svg?color=%23cba6f7" width="18" height="18" align="absmiddle" /> Showcase

<div align="center">
  <img src="assets/showcase.png" alt="nielsen-tv-enabler showcase" width="820" />
</div>

---

## <img src="https://api.iconify.design/lucide/sparkles.svg?color=%23cba6f7" width="18" height="18" align="absmiddle" /> Features

| | Feature | What it does |
| :---: | :--- | :--- |
| <img src="https://api.iconify.design/lucide/shield-check.svg?color=%23a6e3a1" width="16" height="16" /> | **Always Enabled** | Re-enables the Nielsen service after TV updates or reboots without touching other services. |
| <img src="https://api.iconify.design/lucide/check-square.svg?color=%2389b4fa" width="16" height="16" /> | **Auto-Dismiss Prompts** | Answers "Who is watching?" dialogs automatically so playback resumes. |
| <img src="https://api.iconify.design/lucide/wifi.svg?color=%23f9e2af" width="16" height="16" /> | **Finds Your TV** | Discovers your TV on local Wi-Fi and caches the address for fast reconnects. |
| <img src="https://api.iconify.design/lucide/refresh-cw.svg?color=%23cba6f7" width="16" height="16" /> | **VPN Friendly** | Schedules short Nielsen sync windows and keeps Tailscale connected otherwise. |

---

## <img src="https://api.iconify.design/lucide/download.svg?color=%2389b4fa" width="18" height="18" align="absmiddle" /> Quick Start

Requires ADB (`android-tools` on Arch or `adb` on Debian/Ubuntu).

```bash
curl -fsSL https://raw.githubusercontent.com/Praveensenpai/nielsen-tv-enabler/main/install.sh | bash
```

Update anytime:

```bash
nielsen-tv-enabler update
```

<details>
<summary>Build from source</summary>

```bash
git clone https://github.com/Praveensenpai/nielsen-tv-enabler.git
cd nielsen-tv-enabler && cargo install --path .
nielsen-tv-enabler --install-service
```

</details>

---

## <img src="https://api.iconify.design/lucide/terminal.svg?color=%23a6e3a1" width="18" height="18" align="absmiddle" /> Usage

```bash
nielsen-tv-enabler --install-service # Enable background service
nielsen-tv-enabler --status-service  # Check service status
nielsen-tv-enabler --once            # Run one check right now
nielsen-tv-enabler --scan            # Find Android TVs on your Wi-Fi
```

Settings live in `~/.config/nielsen-tv-enabler/config.toml` and are created on first run.

---

## License

MIT License · [Praveensenpai](https://github.com/Praveensenpai)
