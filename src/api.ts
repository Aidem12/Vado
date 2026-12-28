// What the window asks of the service. See src-tauri/src/main.rs.
import { invoke } from "@tauri-apps/api/core";

export type Way = "wifi" | "bluetooth";
export type Use = "auto" | Way;
/** How the edge lets the cursor through. */
export type Edge = "touch" | "push" | "firm";
export type Side = "left" | "right" | "top" | "bottom";

/** `bonded`: the two systems are paired for Bluetooth; `bluetooth`: its address is known. */
export type Peer = { id: string; name: string; kind: string; use: Use; bonded: boolean; bluetooth: boolean };
export type Near = { id: string; name: string; kind: string; address: string | null; bluetooth: string | null };
export type Linking =
  | { stage: "show" } | { stage: "search"; found: Near[]; looking: boolean } | { stage: "wait"; closed: boolean } | { stage: "code"; code: string; name: string; kind: string }
  | { stage: "bluetooth"; code: string } | { stage: "done"; name: string; kind: string } | { stage: "failed"; error: string };
/** `took`: milliseconds that an answer takes; `here`: the cursor is on the computer that obeys. */
export type Session = { peer: string; way: Way; took: number | null; here: boolean };
/** `coming`: from the other computer to this one. Sizes are bytes. */
export type Files = { stage: "moving" | "ready" | "sent" | "failed" | "files_too_large" | "files_unreadable"; coming: boolean; count: number; size: number; done: number };
export type State = {
  role: "drives" | "obeys"; name: string; address: string | null; wifi_error: string | null; bluetooth: { on: boolean }; peers: Peer[]; session: Session | null;
  trouble: string | null; side: Side; edge: Edge; clipboard: boolean; speed: number; paused: boolean; able: boolean; linking: Linking | null; files: Files | null;
};

/** `offer`: what this file is for the Vado installed; `open`: there is one open now. Only on Linux. */
export type Job = { uninstalls: boolean; offer: "new" | "update" | "changes" | "same" | "older"; version: string; installed: string | null; open: boolean };

export const api = {
  state: () => invoke<State>("state"),
  startLinking: () => invoke<void>("start_linking"),
  search: () => invoke<void>("search"),
  pick: (id: string) => invoke<void>("pick", { id }),
  pairWith: (address: string) => invoke<void>("pair_with", { address }),
  answer: (accepted: boolean) => invoke<void>("answer_linking", { accepted }),
  stopLinking: () => invoke<void>("stop_linking"),
  prepare: (peer: string) => invoke<void>("prepare", { peer }),
  choose: (peer: string, way: Use) => invoke<void>("choose", { peer, way }),
  forget: (peer: string) => invoke<void>("forget", { peer }),
  place: (side: Side) => invoke<void>("place", { side }),
  edge: (edge: Edge) => invoke<void>("edge", { edge }),
  share: (on: boolean) => invoke<void>("share", { on }),
  speed: (speed: number) => invoke<void>("speed", { speed }),
  pause: (on: boolean) => invoke<void>("pause", { on }),
  allow: () => invoke<void>("allow"),
  autostart: (on?: boolean) => invoke<boolean>("autostart", { on }),
  // Of the installer: see src-tauri/src/start/installer.rs.
  job: () => invoke<Job>("job_state"),
  jobDone: () => invoke<number>("job_done"),
  install: (trash: boolean) => invoke<void>("install", { trash }),
  portable: () => invoke<void>("portable"),
  uninstall: () => invoke<void>("uninstall"),
  close: () => invoke<void>("close"),
};
