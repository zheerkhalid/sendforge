<div align="center">

<img src="docs/assets/sendforge-icon.png" alt="SendForge logo" width="128" height="128" />

# SendForge

### Scan a code. Send the photo. Done.

Files, photos and text between **your phone and your Windows PC**, over your own Wi-Fi, written in **Rust**.
Point the phone's camera at the code on the screen and a page opens: **no app on the phone, no account, no cloud, no cable**. Works with iPhone and Android.

<p>
  <img alt="Platform" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6?style=for-the-badge&logo=windows11&logoColor=white" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-stable-B7410E?style=for-the-badge&logo=rust&logoColor=white" />
  <img alt="License" src="https://img.shields.io/badge/License-MIT-1B8FD8?style=for-the-badge" />
  <img alt="EXE size" src="https://img.shields.io/badge/EXE-7.4%20MB-5A2BD6?style=for-the-badge" />
</p>

<p>
  <img alt="Phone app" src="https://img.shields.io/badge/app%20on%20the%20phone-not%20needed-18D08C?style=flat-square" />
  <img alt="Interrupted transfers" src="https://img.shields.io/badge/interrupted%20transfers-go%20on-1B8FD8?style=flat-square" />
  <img alt="No telemetry" src="https://img.shields.io/badge/telemetry-none-10C98F?style=flat-square" />
  <img alt="Tests" src="https://img.shields.io/badge/tests-66%20passing-10C98F?style=flat-square" />
  <img alt="Made by Zheer Khalid" src="https://img.shields.io/badge/made%20by-Zheer%20Khalid-FF5A4E?style=flat-square" />
</p>

[**How it works**](#-how-it-works) ·
[**Features**](#-features) ·
[**Download**](#-download) ·
[**Privacy and safety**](#-privacy-and-safety) ·
[**Good to know**](#-good-to-know) ·
[**Changelog**](CHANGELOG.md) ·
[**Developer**](#-developer)

<img src="docs/screenshots/main.png" alt="SendForge shows a QR code, the files offered to the phone and the files that arrived from it" width="900" />

</div>

---

> **New, and only briefly tried with a real iPhone, not yet with Android.** Most testing was done with a browser in phone size on the same PC, including broken connections. Please [tell us](https://github.com/zheerkhalid/sendforge/issues) how your phone behaves. See [Not tested yet](#-not-tested-yet).

## 📲 How it works

1. **Open SendForge** on the PC. The first time it asks to let phones through Windows' firewall: one click.
2. **Scan the code** with the camera of your phone. A page opens in its browser.
3. **Send.** Tap *Send photos & files* on the phone, or drop files on the window of the PC. They are there at once.

<div align="center">
<img src="docs/screenshots/phone-main.png" alt="The page on the phone" width="250" />
&nbsp;&nbsp;
<img src="docs/screenshots/phone-sending.png" alt="Sending from the phone" width="250" />
&nbsp;&nbsp;
<img src="docs/screenshots/phone-saving.png" alt="Saving on the phone, with the progress of each file" width="250" />
</div>

## ✨ Features

<table>
<tr>
<td width="50%" valign="top">

### 📥 From the phone
- Photos, videos and any other files, **many at once and of any size** your drive has room for
- Take a picture with the camera and send it straight away; whole folders from Android
- **Progress for each file and for all**, with speed and time left
- **Wi-Fi gone or screen locked?** The transfer goes on where it stopped
- Text and links, with one click to copy or open
- Files keep their date, and **nothing is ever overwritten**: a second `photo.jpg` becomes `photo (2).jpg`

</td>
<td width="50%" valign="top">

### 📤 To the phone
- **Drop files or folders** on the window, press Ctrl+V, or use *Send to* in File Explorer
- They appear on the phone at once, with small pictures
- Look at photos, videos and PDFs without saving them first
- One file, a folder as ZIP, or everything in one tap, with **progress on the phone for each file and for all**
- A download that was cut off can go on where it stopped, also in the middle of a ZIP
- Copied pictures and texts can be pasted as they are

</td>
</tr>
<tr>
<td valign="top">

### 🛟 When the phone cannot connect
- *Phone can't connect?* **checks** the network and the firewall and says in plain words what is wrong
- One button adds the missing firewall rule
- **Join my Wi-Fi** shows a second code that brings a phone into your Wi-Fi without typing the password
- No Wi-Fi at all? Use the mobile hotspot of Windows; SendForge finds it
- **Faster transfers**: one button starts that hotspot on the fast 5 GHz band, where the PC can, and shows a code to join it. Files then skip the router

</td>
<td valign="top">

### 🎛️ Comfortable
- **One window**, no pages to search through
- Several phones at the same time; each one can be disconnected
- Phones are remembered, so the page can stay on the home screen
- Progress, speed and time left; the PC stays awake meanwhile
- Light, dark and High Contrast; proper **Kurdish and Arabic** names and texts

</td>
</tr>
</table>

## 🔒 Privacy and safety

- **Everything stays in your own network.** SendForge has no server on the internet, no account and no telemetry. Devices from outside the local network are refused.
- **Nobody gets in without the code.** The QR code holds a random 120-bit key. The three digits are for typing by hand: they change after five wrong tries, and after 15 they are switched off until you press *New code*, so nobody can try them all. *New code* also makes the old one useless, and you can choose to be asked before each new phone.
- **A phone sees only what you offer**, never your drives. What it sends lands only in the folder you chose.
- Programs and documents that arrive are marked as downloaded, so Windows and Office are careful with them, and SendForge asks before it opens a program.
- The firewall rule is for SendForge only and for your local network only. You can remove it in Settings.
- **Not encrypted on the way:** browsers offer encryption only to pages with a certificate from the internet, which a PC at home does not have. At home your Wi-Fi password protects the transfer. In a café or hotel use the mobile hotspot of your PC instead of their Wi-Fi.

## 📦 Download

**[Get the latest release](https://github.com/zheerkhalid/sendforge/releases/latest)**

| File | What it is |
|---|---|
| `SendForge-Setup.exe` | Installer, for your account only, no administrator needed |
| `SendForge-1.2.0-portable-x64.zip` | Portable: unpack and start; settings stay next to it |
| `SendForge.exe` | Just the program |

It is also in [ForgeDock](https://github.com/zheerkhalid/forgedock), which keeps it up to date. The files are not signed yet, so Windows may say "unknown publisher".

## 💡 Good to know

- **When the phone locks:** during longer transfers the page keeps the screen on, so that the phone does not lock by itself (it plays a silent film for that, which may pause your music; you can switch it off under *⋯*). If you lock it yourself, the page tries to go on, but the phone may stop it. Then the transfer waits, up to six hours, and goes on when you unlock the phone.
- Files you save are fetched by the phone's own browser. If it stopped one, tap the arrow in its list of downloads to go on.
- Phone and PC must be in the **same network**. Guest Wi-Fi and some hotels, schools and offices keep devices apart.
- Some Android browsers ask whether to keep a file from a page without a certificate. That is this page: choose *Keep*.
- iPhones save files to *Files*. For *Photos*, tap the small picture, hold it and choose *Save to Photos*. When an iPhone picks photos, it may turn HEIC into JPEG by itself.
- Closing SendForge ends the connection. Files that were not finished are removed.

## ⌨️ Command line

```
SendForge.exe photo.jpg "C:\My folder"    offers them to the phone (also when SendForge is open already)
SendForge.exe --selftest                  sends files both ways inside this PC and checks them
SendForge.exe --demo                      invented phones and files, no network
```

## 🧪 Not tested yet

- Real Android phones, and long transfers with a real iPhone (connecting and the list of files work)
- Keeping the screen on, and going on while locked, with real phones
- *Faster transfers* switching a real hotspot on and off, and the speeds with real phones: they were measured on a simulated link
- The firewall button and the installer on many different PCs
- The *Join my Wi-Fi* code with a real Wi-Fi

What was tested: 69 automatic tests, with a server attacked in many ways, and the page in a browser with phone-sized screens, where a 30 MB film survived a broken connection byte for byte.

## 🛠️ Build it yourself

```powershell
git clone https://github.com/zheerkhalid/sendforge
cd sendforge
cargo test
powershell -ExecutionPolicy Bypass -File scripts\package.ps1
```

## 👤 Developer

**Zheer Khalid** · [zheer.dev](https://zheer.dev) · [GitHub](https://github.com/zheerkhalid)

MIT License. See [LICENSE](LICENSE).
