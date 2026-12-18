// Pruebas del aviso de include: pnpm test:ui
import { INCLUDE_DISMISSED_KEY, includeKey, showIncludeNotice } from "./includeNotice.ts";

let fail = 0;
const check = (ok: boolean, msg: string, detail = "") => {
  console.log(ok ? "ok  " : "FAIL", msg, ok ? "" : detail);
  if (!ok) fail++;
};

// Configuración de solo lectura (Nix, Home Manager): el caso en que el aviso volvía siempre.
const inc = { main: "/h/.config/hypr/hyprland.lua", file: "/h/.config/hypr/display00/monitors.lua", included: false, writable: false };

check(INCLUDE_DISMISSED_KEY === "display00.includeDismissed", "clave de almacenamiento");
check(showIncludeNotice(inc, null), "sin descartar: se muestra");
check(!showIncludeNotice({ ...inc, included: true }, null), "ya incluido: no se muestra");
check(!showIncludeNotice(inc, includeKey(inc)), "descartado para estos archivos: no vuelve al arrancar");
check(showIncludeNotice({ ...inc, main: "/h/dotfiles/hyprland.lua" }, includeKey(inc)), "otro archivo principal: vuelve a avisar");
check(showIncludeNotice({ ...inc, file: "/h/otro/monitors.conf" }, includeKey(inc)), "otro archivo de monitores: vuelve a avisar");
check(
  showIncludeNotice({ ...inc, writable: true }, includeKey(inc)),
  "configuración escribible: un descarte guardado no lo oculta (se puede añadir el include)",
);
check(includeKey(inc) !== includeKey({ ...inc, main: inc.main + "x" }), "la clave distingue el archivo principal");

console.log(fail ? `includeNotice.test: ${fail} FAIL` : "includeNotice.test ok");
if (fail) process.exit(1);
