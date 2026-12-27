# Checklist para aprobar tu Azure Client ID ante Mojang

Para que el login de Microsoft funcione sin el error **`HTTP 403: Invalid app registration`**, Mojang debe aprobar tu **Application (Client) ID** de Microsoft Entra (Azure) en:

**https://aka.ms/mce-reviewappid**

---

## Paso 1: Registrar la app en Microsoft Entra (Azure Portal)

1. Entra a https://entra.microsoft.com (o https://portal.azure.com → **Microsoft Entra ID**).
2. Ve a **App registrations** → **New registration**.
3. Configura:
   - **Name:** `Ika Launcher` (no pongas "Minecraft" como nombre principal).
   - **Supported account types:** **Personal Microsoft accounts only** *(obligatorio)*.
   - **Redirect URI (plataforma: Mobile and desktop applications):**
     - `http://localhost` *(para Authorization Code + PKCE RFC 8252 con puerto dinámico)*
     - `https://login.microsoftonline.com/common/oauth2/nativeclient` *(respaldo)*
4. Pulsa **Register** y copia el **Application (Client) ID** (GUID `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`).
5. Ve a **Authentication** → **Advanced settings**:
   - Activa **Allow public client flows** → **Yes** → **Save** *(requerido para Device Code Flow)*.
6. No necesitas crear ningún *Client Secret*.

---

## Paso 2: Publicar tu repositorio con las políticas

Sube la carpeta `ika-launcher` a un repositorio público de GitHub (o GitLab). Ya incluye todo lo que revisan los moderadores de Mojang/Microsoft:

- [x] `LICENSE` (licencia MIT)
- [x] `README.md` (descripción + flujos OAuth + aviso de no oficialidad)
- [x] `PRIVACY.md` (Política de Privacidad con scopes mínimos y cifrado DPAPI local)
- [x] `TERMS.md` (Términos de servicio referenciando Minecraft EULA y Microsoft Services Agreement)
- [x] **Pantalla de login obligatoria antes de ver el launcher** (`#auth-gate`)
- [x] **Navegador del sistema + Authorization Code con PKCE (S256)** y CSRF `state` (sin formularios embebidos)
- [x] **Device Code Flow** como alternativa oficial
- [x] **Tokens cifrados en reposo con Windows DPAPI** (`auth_session.dpapi`)
- [x] **Verificación estricta de licencia** `entitlements/mcstore` (`product_minecraft` / `game_minecraft`) y perfil `/minecraft/profile`
- [x] **Manejo completo de errores** con enlaces oficiales: sin cuenta Microsoft (`signup.live.com`), sin licencia (`minecraft.net`), sin perfil Xbox (`XErr 2148916233`), región (`2148916235`), edad (`2148916236/2148916237`), cuenta infantil (`2148916238`), y Client ID no aprobado (`HTTP 403`)
- [x] **Acceso a Privacidad y Términos antes de iniciar sesión** (`#modal-legal`) + disclaimer oficial visible
- [x] **Sin modo offline / sin bypass / sin Client IDs prestados**

---

## Paso 3: Texto listo para `https://aka.ms/mce-reviewappid`

- **Request Type:** New AppID
- **Application Name:** `Ika Launcher`
- **Application (Client) ID:** `9ffa1080-01fa-4f4b-8369-a96312560be6`
- **Project URL / Repository:** `https://github.com/Xamply/Ika-Launcher`
- **Privacy Policy URL:** `https://github.com/Xamply/Ika-Launcher/blob/main/PRIVACY.md`
- **Terms of Service URL:** `https://github.com/Xamply/Ika-Launcher/blob/main/TERMS.md`
- **Description & Purpose:**

> Ika Launcher is a lightweight, open-source desktop launcher for Minecraft: Java Edition built with Tauri (Rust) and Vite. Users must authenticate on a dedicated pre-launcher login screen before accessing the app or launching the game. It uses the system default browser with OAuth 2.0 Authorization Code + PKCE (S256, RFC 8252 loopback) and offers Device Code Flow as a fallback, requesting only `XboxLive.signin` and `offline_access`. After Xbox Live and XSTS exchange, it strictly enforces ownership verification via `/entitlements/mcstore` (`product_minecraft` / `game_minecraft`) and fetches `/minecraft/profile`, displaying clear error messages and official Microsoft/Minecraft links if the user lacks a Microsoft account, Xbox profile, age verification, or Minecraft license. No offline or cracked mode is supported. Tokens are encrypted locally with Windows DPAPI and never sent to any third-party server. The app displays the non-official Mojang/Microsoft disclaimer and links to its Privacy Policy and Terms of Service directly on the login screen.

---

## Paso 4: Configurar tu Client ID en el launcher

- **Opción A (en la pantalla de login):** Abre **Azure Client ID (Microsoft Entra)** → pega tu GUID → **Guardar**.
- **Opción B (embebido al compilar):**
  ```powershell
  $env:IKA_MSA_CLIENT_ID="TU-GUID-AQUI"
  npm run tauri build
  ```
