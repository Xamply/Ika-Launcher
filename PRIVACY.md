# Privacy Policy — Ika Launcher

*Last updated: 2026-12-27*

Ika Launcher respects your privacy. This policy explains what data the launcher accesses and how it is handled.

## 1. Data We Access
When you sign in with Microsoft, Ika Launcher opens the official Microsoft login page in your default system browser (using **Authorization Code + PKCE S256** or **Device Code Flow** — Ika Launcher never sees or stores your Microsoft password) and requests only the minimum OAuth 2.0 scopes required:
- `XboxLive.signin` — used to authenticate with Xbox Live and Minecraft Services.
- `offline_access` — used to obtain a refresh token so you do not have to sign in every time you open the launcher.

Ika Launcher reads:
- Your Minecraft profile username and UUID.
- Your Minecraft: Java Edition ownership entitlement status (`product_minecraft` / `game_minecraft`).

## 2. Where Data Is Stored & Encryption
- **100% Local Encrypted Storage:** Authentication tokens (`access_token`, `refresh_token`) and profile metadata are stored exclusively on your local computer inside `%APPDATA%\IkaLauncher\auth_session.dpapi`, encrypted using **Windows DPAPI (`CryptProtectData`)** tied to your Windows user account.
- Your configured Azure Client ID (if entered manually) is stored locally in `%APPDATA%\IkaLauncher\msa_config.json`.
- **No Remote Servers:** Ika Launcher does **not** operate any backend server that collects, receives, logs, or stores your Microsoft credentials, tokens, or personal information.

## 3. Data Sharing & Telemetry
- Ika Launcher contains **no telemetry, no analytics, and no ads**.
- Tokens are sent **only** to official Microsoft, Xbox Live, and Minecraft Services endpoints (`login.microsoftonline.com`, `user.auth.xboxlive.com`, `xsts.auth.xboxlive.com`, `api.minecraftservices.com`).
- We never sell or share user data with third parties.

## 4. Deleting Your Data
Clicking **Cerrar sesión (Logout)** inside the launcher immediately deletes `%APPDATA%\IkaLauncher\auth_session.dpapi` from your computer. You can also revoke application access anytime from your Microsoft account privacy settings.

## 5. Non-Official Disclaimer
Ika Launcher is **not an official Minecraft product**, and is **not approved by or associated with Mojang or Microsoft**.

## 6. Contact & Support
For privacy questions or support, please open an issue in the project repository: https://github.com/Xamply/Ika-Launcher/issues

