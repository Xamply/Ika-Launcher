# Ika Launcher

> **Disclaimer:** NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.
>
> **Aviso:** NO ES UN PRODUCTO OFICIAL DE MINECRAFT. NO ESTÁ APROBADO NI ASOCIADO CON MOJANG O MICROSOFT.

A minimal, fast, open-source desktop launcher for **Minecraft: Java Edition** built with Tauri v2 (Rust) and Vite.

## Features / Características

- **Mandatory Pre-Launcher Microsoft Login Gate:** Users must authenticate with Microsoft and pass ownership verification before accessing the launcher or starting the game.
- **Official OAuth 2.0 Flows:**
  - **Authorization Code + PKCE (S256)** via RFC 8252 system-browser loopback (`http://localhost:<port>/callback`) — never collects passwords in an embedded webview.
  - **Device Code Flow** as an alternative sign-in method (`microsoft.com/link`).
- **Strict Ownership Verification (Owner Gate):** Verifies `entitlements/mcstore` (`product_minecraft` / `game_minecraft`) and retrieves `/minecraft/profile` before granting access. Zero offline/piracy bypasses.
- **Windows DPAPI Token Encryption:** Tokens are stored exclusively on the user's machine in `%APPDATA%\IkaLauncher\auth_session.dpapi`, encrypted with Windows `CryptProtectData`.
- **Full Error Handling:** Dedicated, actionable UI cards for missing Microsoft account, missing Minecraft: Java Edition license, missing Java profile, unapproved Azure Client ID (`HTTP 403`), and all Xbox Live `XErr` codes (`2148916233`, `2148916235`, `2148916236`, `2148916237`, `2148916238`).
- **No Spoofed Client IDs:** Uses your own Microsoft Entra (Azure) Application Client ID via `IKA_MSA_CLIENT_ID` or in-app configuration.
- **Instance Creation & Direct Java Launching:** Live versions from Mojang (`version_manifest_v2.json`) + Fabric, Quilt, Forge, and NeoForge, reusing cached PrismLauncher/IkaLauncher libraries and assets and streaming logs.
- **Lightweight Mod Management:** Toggle mods on/off (`.jar` ↔ `.jar.disabled`) and remove mod files quickly.

## Building / Compilar

```powershell
# Optional: embed your approved Microsoft Entra Client ID at build time
$env:IKA_MSA_CLIENT_ID="00000000-0000-0000-0000-000000000000"

npm install
npm run tauri build
```

For development checks without creating an installer:

```powershell
npm run build
cargo check --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
```

## Legal & Mojang Client ID Approval

- [Privacy Policy](PRIVACY.md)
- [Terms of Service](TERMS.md)
- [License (MIT)](LICENSE)
- [Mojang Client ID Review Checklist (ES)](MOJANG_CLIENT_ID_CHECKLIST.md)
