// Generado por `cargo test -p display00 contract` (src-tauri/src/contract.rs): no lo
// edites a mano. Muestras de lo que devuelven los comandos del backend; `tsc` comprueba
// que encajan en los tipos de types.ts.
import type { ApplyStarted, ConfigPreview, Conflict, KnownMonitor, LidStatus, Monitor, Settings, SystemInfo, TakeoverReport, UpdateStatus } from "./types";

export const monitors = [
  {
    "availableModes": [
      "1920x1200@60.00Hz",
      "1920x1200@48.00Hz"
    ],
    "description": "BOE 0x0BCA",
    "disabled": false,
    "dpmsStatus": true,
    "focused": true,
    "height": 1200,
    "id": 0,
    "make": "BOE",
    "mirror": null,
    "model": "0x0BCA",
    "name": "eDP-1",
    "refreshRate": 60.001,
    "scale": 1.25,
    "serial": "",
    "transform": 0,
    "vrr": false,
    "width": 1920,
    "x": 0,
    "y": 0
  },
  {
    "availableModes": [
      "1920x1200@60.00Hz",
      "1920x1200@48.00Hz"
    ],
    "description": "BOE 0x0BCA",
    "disabled": false,
    "dpmsStatus": true,
    "focused": false,
    "height": 1200,
    "id": 1,
    "make": "BOE",
    "mirror": "eDP-1",
    "model": "0x0BCA",
    "name": "DP-1",
    "refreshRate": 60.001,
    "scale": 1.25,
    "serial": "",
    "transform": 1,
    "vrr": true,
    "width": 1920,
    "x": 0,
    "y": 0
  }
] satisfies Monitor[];

export const lidStatus = [
  {
    "active": false,
    "conflict": false,
    "enabled": true,
    "internal": "eDP-1",
    "lid": "open"
  },
  {
    "active": true,
    "conflict": false,
    "enabled": true,
    "internal": "eDP-1",
    "lid": "closed"
  },
  {
    "active": false,
    "conflict": true,
    "enabled": false,
    "internal": null,
    "lid": null
  }
] satisfies LidStatus[];

export const configPreview = {
  "conf": "monitor=eDP-1,preferred,auto,1\n",
  "lua": "hl.monitor({ output = \"eDP-1\" })\n"
} satisfies ConfigPreview;

export const settings = {
  "autoConfigure": true,
  "autoUpdate": true,
  "lidMode": false,
  "lockCommand": "loginctl lock-session",
  "lockOnLidClose": true
} satisfies Settings;

export const updateStatus = [
  {
    "automatic": false,
    "available": true,
    "current": "0.6.1",
    "error": "sin conexión",
    "instructions": "sudo pacman -Syu display00",
    "kind": "deb",
    "lastCheck": 1796911838,
    "latest": "0.7.0"
  },
  {
    "automatic": true,
    "available": false,
    "current": "0.6.1",
    "error": null,
    "instructions": null,
    "kind": "rpm",
    "lastCheck": null,
    "latest": null
  },
  {
    "automatic": false,
    "available": true,
    "current": "0.6.1",
    "error": "sin conexión",
    "instructions": "sudo pacman -Syu display00",
    "kind": "appImage",
    "lastCheck": 1796911838,
    "latest": "0.7.0"
  },
  {
    "automatic": true,
    "available": false,
    "current": "0.6.1",
    "error": null,
    "instructions": null,
    "kind": "local",
    "lastCheck": null,
    "latest": null
  },
  {
    "automatic": false,
    "available": true,
    "current": "0.6.1",
    "error": "sin conexión",
    "instructions": "sudo pacman -Syu display00",
    "kind": "pacman",
    "lastCheck": 1796911838,
    "latest": "0.7.0"
  },
  {
    "automatic": true,
    "available": false,
    "current": "0.6.1",
    "error": null,
    "instructions": null,
    "kind": "nix",
    "lastCheck": null,
    "latest": null
  },
  {
    "automatic": false,
    "available": true,
    "current": "0.6.1",
    "error": "sin conexión",
    "instructions": "sudo pacman -Syu display00",
    "kind": "nixSelf",
    "lastCheck": 1796911838,
    "latest": "0.7.0"
  },
  {
    "automatic": true,
    "available": false,
    "current": "0.6.1",
    "error": null,
    "instructions": null,
    "kind": "dev",
    "lastCheck": null,
    "latest": null
  }
] satisfies UpdateStatus[];

export const knownMonitors = [
  {
    "conf": {
      "height": 2160,
      "refresh": 59.997,
      "scale": 1.5,
      "transform": 0,
      "vrr": false,
      "width": 3840
    },
    "connected": true,
    "id": "Dell Inc. DELL U2720Q ABC123",
    "position": {
      "x": 1920,
      "y": -120
    },
    "profiles": 2
  },
  {
    "conf": {
      "height": 2160,
      "refresh": 59.997,
      "scale": 1.5,
      "transform": 0,
      "vrr": false,
      "width": 3840
    },
    "connected": false,
    "id": "Dell Inc. DELL U2720Q ABC123",
    "position": null,
    "profiles": 2
  }
] satisfies KnownMonitor[];

export const systemInfo = [
  {
    "daemonError": "no se encontró display00d",
    "daemonRunning": false,
    "firstRun": false,
    "flavor": "lua",
    "hyprlandAutostart": true,
    "hyprlandRunning": true,
    "hyprlandVersion": "0.55.0",
    "include": {
      "file": "/home/u/.config/hypr/monitors.lua",
      "flavor": "lua",
      "included": true,
      "line": "require(\"monitors\")",
      "main": "/home/u/.config/hypr/hyprland.lua",
      "writable": false
    },
    "lidAvailable": true,
    "lockCommand": "loginctl lock-session",
    "serviceMode": "managed",
    "settingsError": "JSON no válido"
  },
  {
    "daemonError": null,
    "daemonRunning": true,
    "firstRun": true,
    "flavor": "classic",
    "hyprlandAutostart": false,
    "hyprlandRunning": false,
    "hyprlandVersion": "0.55.0",
    "include": {
      "file": "/home/u/.config/hypr/monitors.lua",
      "flavor": "classic",
      "included": false,
      "line": "require(\"monitors\")",
      "main": "/home/u/.config/hypr/hyprland.lua",
      "writable": true
    },
    "lidAvailable": false,
    "lockCommand": "loginctl lock-session",
    "serviceMode": "systemd",
    "settingsError": null
  },
  {
    "daemonError": "no se encontró display00d",
    "daemonRunning": false,
    "firstRun": false,
    "flavor": "lua",
    "hyprlandAutostart": true,
    "hyprlandRunning": true,
    "hyprlandVersion": "0.55.0",
    "include": {
      "file": "/home/u/.config/hypr/monitors.lua",
      "flavor": "lua",
      "included": true,
      "line": "require(\"monitors\")",
      "main": "/home/u/.config/hypr/hyprland.lua",
      "writable": false
    },
    "lidAvailable": true,
    "lockCommand": "loginctl lock-session",
    "serviceMode": "autostart",
    "settingsError": "JSON no válido"
  }
] satisfies SystemInfo[];

export const conflicts = [
  {
    "endLine": 5,
    "file": "/home/u/.config/hypr/hyprland.conf",
    "kind": "monitorRule",
    "startLine": 3,
    "text": "monitor=DP-1,preferred,auto,1"
  },
  {
    "endLine": 5,
    "file": "/home/u/.config/hypr/hyprland.conf",
    "kind": "monitorV2Block",
    "startLine": 3,
    "text": "monitor=DP-1,preferred,auto,1"
  },
  {
    "endLine": 5,
    "file": "/home/u/.config/hypr/hyprland.conf",
    "kind": "luaMonitor",
    "startLine": 3,
    "text": "monitor=DP-1,preferred,auto,1"
  },
  {
    "endLine": 5,
    "file": "/home/u/.config/hypr/hyprland.conf",
    "kind": "sourceMonitors",
    "startLine": 3,
    "text": "monitor=DP-1,preferred,auto,1"
  }
] satisfies Conflict[];

export const takeoverReport = [
  {
    "autoConfigure": true,
    "backups": [
      "/home/u/.config/hypr/hyprland.conf.bak"
    ],
    "disabled": 2,
    "files": [
      "/home/u/.config/hypr/hyprland.conf"
    ],
    "includeAdded": true,
    "monitorsFile": "/home/u/.config/hypr/monitors.conf",
    "warning": null
  },
  {
    "autoConfigure": false,
    "backups": [
      "/home/u/.config/hypr/hyprland.conf.bak"
    ],
    "disabled": 2,
    "files": [
      "/home/u/.config/hypr/hyprland.conf"
    ],
    "includeAdded": false,
    "monitorsFile": "/home/u/.config/hypr/monitors.conf",
    "warning": "No se pudo activar la autoconfiguración."
  }
] satisfies TakeoverReport[];

export const applyStarted = {
  "revertIn": 15
} satisfies ApplyStarted;
