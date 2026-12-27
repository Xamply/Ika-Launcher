<div align="center">
  <img src="public/app-icon-64.png" width="76" height="76" alt="Ika Launcher" />
  <h1>Ika Launcher</h1>
  <p>
    <strong>Un launcher sencillo, ligero y moderno para Minecraft: Java Edition.</strong><br />
    A simple, lightweight, open-source desktop launcher for Minecraft: Java Edition built with <strong>Tauri v2 (Rust)</strong> and <strong>Vite</strong>.
  </p>

  <p>
    <a href="https://github.com/Xamply/Ika-Launcher/releases/latest">
      <img src="https://img.shields.io/github/v/release/Xamply/Ika-Launcher?style=flat-square&color=10b981&label=release" alt="Latest Release" />
    </a>
    <a href="LICENSE">
      <img src="https://img.shields.io/badge/license-MIT-38bdf8?style=flat-square" alt="MIT License" />
    </a>
    <img src="https://img.shields.io/badge/platform-Windows%2010%2F11-6366f1?style=flat-square" alt="Windows" />
    <img src="https://img.shields.io/badge/built%20with-Tauri%20v2%20%2B%20Rust-f59e0b?style=flat-square" alt="Tauri v2 + Rust" />
  </p>
</div>

> **Aviso:** NO ES UN PRODUCTO OFICIAL DE MINECRAFT. NO ESTÁ APROBADO NI ASOCIADO CON MOJANG O MICROSOFT.
>
> **Disclaimer:** NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.

---

## Capturas / Screenshots

### Pantalla principal (Jugar)
Una vista central limpia y cómoda: elige tu instancia abajo y pulsa el botón **JUGAR**.

![Pantalla principal de Ika Launcher](docs/screenshots/home.png)

### Inicio de sesión oficial con Microsoft
Pantalla obligatoria previa al launcher con OAuth 2.0 PKCE (navegador del sistema), código de dispositivo y enlaces legales visibles.

![Inicio de sesión de Ika Launcher](docs/screenshots/login.png)

### Gestor de Mods integrado
Activa, desactiva o elimina mods (`.jar` ↔ `.jar.disabled`) de cualquier instancia con un solo clic.

![Gestor de Mods de Ika Launcher](docs/screenshots/mods.png)

---

## Características principales / Features

- **Interfaz simple y moderna:** navegación superior clara (*Jugar*, *Mods*, *Consola*), escenario central de lanzamiento y dock de instancias expandible con búsqueda rápida (`Ctrl+K`) y filtros por origen y loader.
- **Creación de instancias:** descarga la lista en vivo de Mojang (`version_manifest_v2.json`) y soporta **Vanilla**, **Fabric**, **Quilt**, **Forge** y **NeoForge** con selector de RAM y Java.
- **Compatible con PrismLauncher:** detecta automáticamente instancias existentes de `IkaLauncher` y `PrismLauncher`, reutilizando librerías y assets en caché.
- **Gestor de Mods ligero:** activa/desactiva archivos `.jar` al instante, filtra por nombre y abre la carpeta de mods.
- **Consola en vivo y reportes:** seguimiento de logs del proceso Java, historial de crashes y detección automática de instalaciones de Java.
- **Seguridad y cumplimiento con Microsoft / Mojang:**
  - **OAuth 2.0 Authorization Code + PKCE (S256)** mediante loopback RFC 8252 (`http://localhost:<port>`) en el navegador del sistema — nunca captura contraseñas en un webview.
  - **Device Code Flow** como método alternativo (`microsoft.com/link`).
  - **Scopes mínimos:** únicamente `XboxLive.signin` y `offline_access`.
  - **Verificación estricta de licencia:** comprueba `entitlements/mcstore` (`product_minecraft` / `game_minecraft`) y `/minecraft/profile` antes de acceder al launcher o iniciar el juego. Sin modos offline ni bypasses.
  - **Cifrado local con Windows DPAPI:** los tokens se guardan únicamente en `%APPDATA%\IkaLauncher\auth_session.dpapi` cifrados con `CryptProtectData`. Sin servidores propios, sin telemetría y sin anuncios.
  - **Manejo claro de errores:** tarjetas específicas con enlaces oficiales para cuentas sin Microsoft, sin licencia, sin perfil de Java, errores de Xbox Live `XErr` (`2148916233`, `2148916235`, `2148916236`, `2148916237`, `2148916238`) y aprobación pendiente de Client ID (`HTTP 403`).

---

## Descarga / Download

Descarga el instalador para **Windows (x64)** desde la sección de Releases:

👉 **[Descargar última versión (Releases)](https://github.com/Xamply/Ika-Launcher/releases/latest)**

> *Los binarios de cada versión se compilan de forma reproducible mediante GitHub Actions.*

---

## Compilar desde el código fuente / Build from Source

Requisitos: **Node.js 22+**, **Rust stable** y **WebView2** (incluido en Windows 10/11).

```powershell
# Instalar dependencias
npm install

# Ejecutar en modo desarrollo
npm run tauri dev

# Compilar instalador de Windows (NSIS)
npm run tauri build
```

Comprobaciones rápidas y pruebas unitarias (sin generar `.exe`):

```powershell
npm run build
cargo check --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
```

---

## Legal y Soporte / Legal & Support

- [Política de Privacidad (PRIVACY.md)](PRIVACY.md)
- [Términos de Servicio (TERMS.md)](TERMS.md)
- [Licencia MIT (LICENSE)](LICENSE)
- [Checklist de revisión de Client ID ante Mojang](MOJANG_CLIENT_ID_CHECKLIST.md)
- [Soporte / Reportar un problema (Issues)](https://github.com/Xamply/Ika-Launcher/issues)
