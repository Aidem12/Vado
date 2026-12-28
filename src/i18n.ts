// User-facing text, in the language of the system. Without a translation, English is used.
import type { Edge, Side, Use } from "./api";

const en = {
  connected: "Connected", hereNow: "You are using it now", ready: "Push the cursor against the edge to go to it", paused: "Paused", searching: "Looking for it…", over: { wifi: "WiFi or cable", bluetooth: "Bluetooth" },
  took: (ms: number) => ms < 1 ? "under 1 ms" : `${ms} ms`, waitingFor: "Waiting for your PC", drivenNow: "Your PC is using this computer", drivenReady: "Your PC can use this computer",
  noneDrives: "Link your Deck or your Linux computer to begin. Open Vado on it too.", noneObeys: "Link this computer with your PC to begin. Open Vado on it too.", link: "Link a computer", linkOther: "Link another computer",
  where: "Where is it?", whereHint: "Click the side of your PC where the other screen is.", thisPc: "Your PC", sides: { left: "To the left", right: "To the right", top: "Above", bottom: "Below" } as Record<Side, string>,
  edge: "Going past the edge", edges: { touch: "On touch", push: "Pushing", firm: "Pushing more" } as Record<Edge, string>,
  edgesHint: { touch: "It goes over as soon as it reaches the edge.", push: "Keep pushing against the edge for a moment, so that you can use what is there, like a hidden taskbar.", firm: "Keep pushing against the edge for half a second." } as Record<Edge, string>,
  speed: "Cursor speed there", clipboard: "Share the clipboard", clipboardHint: "Text, images and files that you copy go with the cursor to the other computer. Files, only over the network.",
  files: { moving: (count: number, coming: boolean) => `${coming ? "Receiving" : "Sending"} ${count === 1 ? "1 file" : `${count} files`}`, ready: "The files are ready to paste", sent: "The files can be pasted on the other computer", failed: "The files could not go over. Copy them again.", files_too_large: "Too much to go over: up to 2 GB and 10,000 files", files_unreadable: "Some of the files could not be read" },
  pause: "Pause", pauseHint: "The cursor stays on this PC, for example while you play.", autostart: "Start with the computer", autostartHint: "Vado waits in the tray.",
  shortcut: "Ctrl + Alt + J also takes you there, and brings you back from anywhere.", layout: "Letters follow the keyboard layout chosen on the other computer: use the same one on both.",
  connection: "Connection", uses: { auto: "Automatic", wifi: "WiFi or cable", bluetooth: "Bluetooth" } as Record<Use, string>, usesHint: { auto: "The network, or else Bluetooth", wifi: "Never Bluetooth", bluetooth: "Without a network, a bit slower" } as Record<Use, string>,
  notBonded: "To use Bluetooth when the network fails, prepare it once. Open Link a computer in Vado on the other computer, and press here.", prepare: "Prepare Bluetooth", noBluetooth: "Bluetooth is off or not available: only the network will be used.",
  noHands: "Vado cannot move the mouse of this computer yet", noHandsHint: "Linux has to allow the virtual keyboard and mouse. It is done once and asks for your administrator password.", allow: "Allow", notAllowed: "It was not allowed. Your user needs an administrator password.",
  unlink: "Unlink", unlinkTitle: (name: string) => `Unlink ${name}?`, unlinkBody: "They will not work together until you link them again.", cancel: "Cancel", ok: "Done", back: "Back",
  linkTitle: "Link a computer", linkHint: "Open Vado on the other computer and choose Link a computer there too. It shows up here.", showHint: "Leave this screen open. In Vado on your PC, choose Link a computer and pick this one.",
  again: "Search again", looking: "Searching…", noneFound: "Nothing found yet.", typeIt: "Not in the list? Type its address", address: "Address, like 192.168.1.20", badAddress: "Type an address like 192.168.1.20", connect: "Connect", myAddress: (ip: string) => `This computer: ${ip}`,
  sameNumber: "Is it the same number on the other computer?", linkWith: (name: string) => `Link with ${name}`, yes: "Yes, it is the same", no: "No", wait: "Waiting for the other computer…", openIt: "Now open Link a computer in Vado on the other one. It goes on by itself.",
  linked: (name: string) => `${name} is ready`, notLinked: "It was not linked", noServer: "Vado cannot wait for your PC: is it open twice?",
  errors: {
    unreachable: "It does not answer. Is it on, awake and with Vado open?", version: "Update Vado on both computers.", busy: "Another PC is using it.", no_hands: "Linux has not allowed the virtual keyboard and mouse. Open Vado there and press Allow.",
    not_bonded: "Bluetooth is not ready between the two. Open Link a computer on the other one and try again.", pair_refused: "The numbers were not confirmed on both computers.", pair_closed: "Open Link a computer on the other one too.",
    not_paired: "Link the computer again.", no_address: "The other computer did not say its Bluetooth address. Link it again.", not_found: "It is no longer there.",
  } as Record<string, string>,
  unknown: "Something went wrong.",
  installer: {
    install: "Install", update: "Update", again: "Install again", back: "Install this version", version: (version: string) => `Version ${version}`, change: (from: string, to: string) => `From ${from} to ${to}`,
    hint: {
      new: "Vado will be in your applications menu. No password is needed.", update: "The new version takes the place of the one you have. The computers you linked and your settings stay.",
      changes: "It is the same version with something new in it. The computers you linked and your settings stay.", same: "You already have exactly this one.", older: "The one you have is newer. If you go on, you go back to this one.",
    },
    pointer: "If you are here with your PC's mouse, it goes back to the PC for a few seconds.", trash: "Move this file to the trash", trashHint: "Once installed, it is not needed.",
    installing: "Installing…", portable: "Open without installing", uninstall: "Uninstall", uninstallTitle: "Uninstall Vado?", uninstallBody: "The app is removed. The computers you linked and your settings are kept, in case you install it again.",
    uninstalling: "Uninstalling…", uninstalled: "Vado was uninstalled", close: "Close",
    errors: { still_open: "Vado is still open and did not close. Quit it from the tray and try again.", no_room: "There is not enough room on the disk.", not_opened: "It was installed, but it did not open. Open it from the applications menu.", not_in_trash: "It was installed and it is open, but this file could not be moved to the trash." } as Record<string, string>,
    failed: (error: string) => `It could not be finished: ${error}`,
  },
};
type Strings = typeof en;

const es: Strings = {
  connected: "Conectado", hereNow: "Lo estás usando ahora", ready: "Empuja el cursor contra el borde para ir allí", paused: "En pausa", searching: "Buscándolo…", over: { wifi: "WiFi o cable", bluetooth: "Bluetooth" },
  took: ms => ms < 1 ? "menos de 1 ms" : `${ms} ms`, waitingFor: "Esperando a tu PC", drivenNow: "Tu PC está usando este equipo", drivenReady: "Tu PC puede usar este equipo",
  noneDrives: "Vincula tu Deck o tu equipo con Linux para empezar. Abre Vado allí también.", noneObeys: "Vincula este equipo con tu PC para empezar. Abre Vado allí también.", link: "Vincular un equipo", linkOther: "Vincular otro equipo",
  where: "¿Dónde está?", whereHint: "Haz clic en el lado de tu PC donde está la otra pantalla.", thisPc: "Tu PC", sides: { left: "A la izquierda", right: "A la derecha", top: "Arriba", bottom: "Abajo" },
  edge: "Paso por el borde", edges: { touch: "Al tocarlo", push: "Empujando", firm: "Empujando más" },
  edgesHint: { touch: "Pasa en cuanto llega al borde.", push: "Sigue empujando contra el borde un momento. Así puedes usar lo que hay ahí, como una barra de tareas oculta.", firm: "Sigue empujando contra el borde medio segundo." },
  speed: "Velocidad del cursor allí", clipboard: "Compartir el portapapeles", clipboardHint: "El texto, las imágenes y los archivos que copias van con el cursor al otro equipo. Los archivos, solo por la red.",
  files: { moving: (count, coming) => `${coming ? "Recibiendo" : "Enviando"} ${count === 1 ? "1 archivo" : `${count} archivos`}`, ready: "Los archivos están listos para pegar", sent: "Los archivos ya se pueden pegar en el otro equipo", failed: "No se pudieron pasar los archivos. Cópialos de nuevo.", files_too_large: "Es demasiado para pasarlo: hasta 2 GB y 10 000 archivos", files_unreadable: "Algunos archivos no se pudieron leer" },
  pause: "Pausar", pauseHint: "El cursor se queda en esta PC, por ejemplo mientras juegas.", autostart: "Iniciar con el equipo", autostartHint: "Vado espera en la bandeja.",
  shortcut: "Ctrl + Alt + J también te lleva allí, y te trae de vuelta desde cualquier punto.", layout: "Las letras siguen la distribución de teclado elegida en el otro equipo: usa la misma en los dos.",
  connection: "Conexión", uses: { auto: "Automática", wifi: "WiFi o cable", bluetooth: "Bluetooth" }, usesHint: { auto: "La red y, si falla, Bluetooth", wifi: "Nunca Bluetooth", bluetooth: "Sin red, algo más lento" },
  notBonded: "Para usar Bluetooth cuando falle la red, prepáralo una vez. Abre Vincular un equipo en Vado, en el otro equipo, y pulsa aquí.", prepare: "Preparar Bluetooth", noBluetooth: "El Bluetooth está apagado o no está disponible: solo se usará la red.",
  noHands: "Vado aún no puede mover el ratón de este equipo", noHandsHint: "Linux tiene que permitir el teclado y el ratón virtuales. Se hace una vez y pide tu contraseña de administrador.", allow: "Permitir", notAllowed: "No se permitió. Tu usuario necesita una contraseña de administrador.",
  unlink: "Desvincular", unlinkTitle: name => `¿Desvincular ${name}?`, unlinkBody: "No funcionarán juntos hasta que los vincules de nuevo.", cancel: "Cancelar", ok: "Listo", back: "Volver",
  linkTitle: "Vincular un equipo", linkHint: "Abre Vado en el otro equipo y elige Vincular un equipo también. Aparecerá aquí.", showHint: "Deja esta pantalla abierta. En Vado, en tu PC, elige Vincular un equipo y luego este.",
  again: "Buscar de nuevo", looking: "Buscando…", noneFound: "Aún no aparece ninguno.", typeIt: "No aparece: escribir su dirección", address: "Dirección, como 192.168.1.20", badAddress: "Escribe una dirección como 192.168.1.20", connect: "Conectar", myAddress: ip => `Este equipo: ${ip}`,
  sameNumber: "¿Sale el mismo número en el otro equipo?", linkWith: name => `Vincular con ${name}`, yes: "Sí, es el mismo", no: "No", wait: "Esperando al otro equipo…", openIt: "Ahora abre Vincular un equipo en Vado, en el otro equipo. Sigue solo.",
  linked: name => `${name} quedó listo`, notLinked: "No se vinculó", noServer: "Vado no puede esperar a tu PC: ¿está abierto dos veces?",
  errors: {
    unreachable: "No responde. ¿Está encendido, despierto y con Vado abierto?", version: "Actualiza Vado en los dos equipos.", busy: "Otra PC lo está usando.", no_hands: "Linux no ha permitido el teclado y el ratón virtuales. Abre Vado allí y pulsa Permitir.",
    not_bonded: "El Bluetooth no está preparado entre los dos. Abre Vincular un equipo en el otro e inténtalo de nuevo.", pair_refused: "No se confirmó el número en los dos equipos.", pair_closed: "Abre también Vincular un equipo en el otro.",
    not_paired: "Vincula el equipo de nuevo.", no_address: "El otro equipo no dijo su dirección Bluetooth. Vincúlalo de nuevo.", not_found: "Ya no está.",
  },
  unknown: "Algo salió mal.",
  installer: {
    install: "Instalar", update: "Actualizar", again: "Instalar de nuevo", back: "Instalar esta versión", version: version => `Versión ${version}`, change: (from, to) => `De la ${from} a la ${to}`,
    hint: {
      new: "Vado quedará en tu menú de aplicaciones. No hace falta contraseña.", update: "La versión nueva reemplaza a la que tienes. Los equipos vinculados y tus ajustes se quedan como están.",
      changes: "Es la misma versión, con algo nuevo. Los equipos vinculados y tus ajustes se quedan como están.", same: "Ya tienes instalada exactamente esta.", older: "La que tienes es más nueva. Si sigues, volverás a esta.",
    },
    pointer: "Si estás aquí con el ratón de tu PC, volverá a la PC unos segundos.", trash: "Mover este archivo a la papelera", trashHint: "Después de instalar ya no hace falta.",
    installing: "Instalando…", portable: "Abrir sin instalar", uninstall: "Desinstalar", uninstallTitle: "¿Desinstalar Vado?", uninstallBody: "Se quita la aplicación. Los equipos vinculados y tus ajustes se guardan, por si la instalas otra vez.",
    uninstalling: "Desinstalando…", uninstalled: "Vado se desinstaló", close: "Cerrar",
    errors: { still_open: "Vado sigue abierto y no se cerró. Ciérralo desde la bandeja e inténtalo de nuevo.", no_room: "No hay espacio suficiente en el disco.", not_opened: "Se instaló, pero no se abrió. Ábrelo desde el menú de aplicaciones.", not_in_trash: "Se instaló y ya está abierto, pero este archivo no se pudo mover a la papelera." },
    failed: error => `No se pudo terminar: ${error}`,
  },
};

// The app says it (main.rs), so that the window and the tray always agree.
const spanish = (window as { vadoSpanish?: boolean }).vadoSpanish ?? /^es\b/i.test(navigator.language);
document.documentElement.lang = spanish ? "es" : "en";
export const t: Strings = spanish ? es : en;
export const errorText = (code: unknown) => t.errors[String(code)] ?? t.unknown;
