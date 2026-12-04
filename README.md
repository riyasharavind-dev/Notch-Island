# Desktop Notch

A minimal Windows desktop application built with Tauri and TypeScript that renders a small, floating black circular notch at the top-center of the primary display.

## Project Structure

```text
desktop-notch/
├── backend/          # Reserved for future backend services and integrations
├── src-tauri/        # Minimal Tauri v2 host configuration and entry point
├── ui/               # Frontend UI (HTML, CSS, TypeScript)
├── package.json      # Project scripts and dependencies
├── tsconfig.json     # TypeScript configuration
├── vite.config.ts    # Vite configuration pointing to ui/
└── README.md
```

## Setup & Run (When Ready)

1. Install frontend dependencies:
   ```powershell
   npm install
   ```
2. Run in development mode:
   ```powershell
   npm run tauri dev
   ```
3. Build a release executable:
   ```powershell
   npm run tauri build
   ```
