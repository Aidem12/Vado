import { render } from "preact";
import { useEffect, useRef, useState } from "preact/hooks";
import { api, type Edge, type Files, type Linking, type Peer, type Side, type State, type Use } from "./api";
import { errorText, t } from "./i18n";
import { Icon, kindIcon, type IconName } from "./icons";

const Go = ({ icon, text, main, act, off }: { icon?: IconName; text: string; main?: boolean; act: () => void; off?: boolean }) =>
  <button className={`go ${main ? "" : "no"}`} disabled={off} onClick={act}>{icon && <Icon name={icon} />}{text}</button>;

function Status({ state, peer }: { state: State; peer: Peer }) {
  const session = state.session?.peer === peer.id ? state.session : null;
  const drives = state.role === "drives";
  const text = !session ? (drives ? (state.trouble && state.trouble !== "unreachable" ? errorText(state.trouble) : t.searching) : t.waitingFor)
    : state.paused ? t.paused : session.here ? (drives ? t.hereNow : t.drivenNow) : drives ? t.ready : t.drivenReady;
  return <section className={`card status ${session ? "on" : ""} ${session?.here ? "here" : ""}`} aria-live="polite">
    <div className="row"><span className="ic"><Icon name={kindIcon(peer.kind)} /></span><span className="grow"><b className="cut">{peer.name}</b><span className="sub">{text}</span></span></div>
    {session && <div className="row pills"><span className="pill"><Icon name={session.way} size={14} />{t.over[session.way]}</span>{session.took !== null && <span className="pill">{t.took(session.took)}</span>}</div>}
    {!session && drives && state.trouble === "unreachable" && <p className="note">{errorText("unreachable")}</p>}
  </section>;
}

const amount = (bytes: number) => bytes < 1e6 ? `${Math.ceil(bytes / 1e3)} KB` : bytes < 1e9 ? `${Math.round(bytes / 1e6)} MB` : `${(bytes / 1e9).toFixed(1)} GB`;

const Moving = ({ files }: { files: Files }) => files.stage === "moving"
  ? files.count > 0 && <section className="card"><div className="row"><span className="grow cut">{t.files.moving(files.count, files.coming)}</span><span className="sub">{amount(files.done)} / {amount(files.size)}</span></div>
    <progress max={files.size || 1} value={files.done} aria-label={t.files.moving(files.count, files.coming)} /></section>
  : <p className={`note ${files.stage === "ready" || files.stage === "sent" ? "" : "bad"}`} role="status">{t.files[files.stage]}</p>;

const SIDES: Side[] = ["top", "left", "right", "bottom"];

const Place = ({ state, peer }: { state: State; peer: Peer }) => <section className="card">
  <b>{t.where}</b><span className="sub">{t.whereHint}</span>
  <div className="desk" role="radiogroup" aria-label={t.where}>
    {SIDES.map(side => <button key={side} role="radio" aria-checked={state.side === side} aria-label={t.sides[side]} title={t.sides[side]} className={`screen ${side}`} onClick={() => void api.place(side)}>
      {state.side === side && <><Icon name={kindIcon(peer.kind)} /><span className="cut">{peer.name}</span></>}</button>)}
    <div className="screen mine"><Icon name="computer" size={26} /><span>{t.thisPc}</span></div>
  </div>
</section>;

const EDGES: Edge[] = ["touch", "push", "firm"];

const Through = ({ edge }: { edge: Edge }) => <section className="card">
  <b>{t.edge}</b>
  <div className="uses edges" role="radiogroup" aria-label={t.edge}>{EDGES.map(one => <button key={one} role="radio" aria-checked={edge === one} title={t.edgesHint[one]} onClick={() => void api.edge(one)}>{t.edges[one]}</button>)}</div>
  <span className="sub">{t.edgesHint[edge]}</span>
</section>;

function Speed({ speed }: { speed: number }) {
  const [value, setValue] = useState(speed);
  const timer = useRef(0);
  const change = (next: number) => {
    setValue(next);
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => void api.speed(next), 150);
  };
  return <label className="card"><span className="row"><span className="grow">{t.speed}</span><span className="sub">{value}%</span></span>
    <input type="range" min={50} max={250} step={10} value={value} onInput={event => change(Number(event.currentTarget.value))} /></label>;
}

const Switch = ({ text, hint, on, change }: { text: string; hint: string; on: boolean | null; change: (on: boolean) => void }) => <label className="card row switch">
  <span className="grow">{text}<span className="sub">{hint}</span></span>
  <input type="checkbox" checked={on ?? false} disabled={on === null} onChange={event => change(event.currentTarget.checked)} /><i />
</label>;

function Autostart() {
  const [on, setOn] = useState<boolean | null>(null);
  const ask = (value?: boolean) => void api.autostart(value).then(setOn, console.error);
  useEffect(() => ask(), []);
  return <Switch text={t.autostart} hint={t.autostartHint} on={on} change={ask} />;
}

const USES: [Use, IconName][] = [["auto", "swap"], ["wifi", "wifi"], ["bluetooth", "bluetooth"]];

function Connection({ state, peer }: { state: State; peer: Peer }) {
  const [error, setError] = useState<string | null>(null);
  return <>
    <h2>{t.connection}</h2>
    <div className="uses" role="radiogroup" aria-label={t.connection}>{USES.map(([use, icon]) => <button key={use} role="radio" aria-checked={peer.use === use} title={t.usesHint[use]} onClick={() => void api.choose(peer.id, use)}><Icon name={icon} />{t.uses[use]}</button>)}</div>
    <p className="sub">{t.usesHint[peer.use]}</p>
    {!state.bluetooth.on ? peer.use !== "wifi" && <p className="note">{t.noBluetooth}</p>
      : !peer.bonded && peer.bluetooth && peer.use !== "wifi" && <section className="card"><p className="sub">{t.notBonded}</p>{error && <p className="note bad" role="alert">{error}</p>}
        <Go icon="bluetooth" text={t.prepare} act={() => void api.prepare(peer.id).then(() => setError(null), code => setError(errorText(code)))} /></section>}
  </>;
}

function Allow() {
  const [state, setState] = useState<"" | "asking" | "failed">("");
  return <section className="card"><b>{t.noHands}</b><p className="sub">{t.noHandsHint}</p>{state === "failed" && <p className="note bad" role="alert">{t.notAllowed}</p>}
    <Go main text={t.allow} off={state === "asking"} act={() => { setState("asking"); void api.allow().then(() => setState(""), () => setState("failed")); }} /></section>;
}

const Unlink = ({ peer, close }: { peer: Peer; close: () => void }) => <div className="veil" onClick={close}><div className="dialog" role="alertdialog" aria-label={t.unlinkTitle(peer.name)} onClick={event => event.stopPropagation()}>
  <h1>{t.unlinkTitle(peer.name)}</h1><p className="sub">{t.unlinkBody}</p>
  <div className="pair"><button className="go no" autoFocus onClick={close}>{t.cancel}</button><button className="go bad" onClick={() => void api.forget(peer.id).then(close)}>{t.unlink}</button></div>
</div></div>;

function Link({ linking, address }: { linking: Linking; address: string | null }) {
  const [typing, setTyping] = useState(false);
  const [typed, setTyped] = useState("");
  const [bad, setBad] = useState(false);
  const connect = (event: Event) => { event.preventDefault(); void api.pairWith(typed.trim()).then(() => setBad(false), () => setBad(true)); };
  const inside = () => {
    switch (linking.stage) {
      case "show": return <><p className="empty">{t.showHint}</p>{address && <p className="sub center">{t.myAddress(address)}</p>}</>;
      case "search": return <>
        <p className="sub">{t.linkHint}</p>
        {linking.found.map(one => <button key={one.id} className="card row device" onClick={() => void api.pick(one.id)}>
          <span className="ic"><Icon name={kindIcon(one.kind)} /></span><span className="grow"><b className="cut">{one.name}</b><span className="sub">{[one.address && t.over.wifi, one.bluetooth && t.over.bluetooth].filter(Boolean).join(" · ")}</span></span>
        </button>)}
        {!linking.found.length && <p className="empty">{linking.looking ? t.looking : t.noneFound}</p>}
        <Go icon="refresh" text={linking.looking ? t.looking : t.again} off={linking.looking} act={() => void api.search()} />
        {typing ? <form className="card" onSubmit={connect}>
          <input type="text" value={typed} placeholder={t.address} aria-label={t.address} autoFocus onInput={event => setTyped(event.currentTarget.value)} />
          {bad && <p className="note bad" role="alert">{t.badAddress}</p>}<button className="go">{t.connect}</button>
        </form> : <button className="text wide" onClick={() => setTyping(true)}>{t.typeIt}</button>}
      </>;
      case "wait": return <><p className="empty">{linking.closed ? t.openIt : t.wait}</p><Go text={t.cancel} act={() => void api.stopLinking()} /></>;
      case "code": case "bluetooth": return <>
        <p className="center">{linking.stage === "code" ? t.linkWith(linking.name) : t.prepare}</p>
        <div className="code">{linking.code.slice(0, 3)} {linking.code.slice(3)}</div>
        <p className="sub center">{t.sameNumber}</p>
        <Go main icon="check" text={t.yes} act={() => void api.answer(true)} /><Go text={t.no} act={() => void api.answer(false)} />
      </>;
      case "done": return <><p className="empty"><span className="good"><Icon name="check" size={32} /></span><br />{t.linked(linking.name)}</p><Go main text={t.ok} act={() => void api.stopLinking()} /></>;
      case "failed": return <><p className="empty">{t.notLinked}<br /><span className="sub">{errorText(linking.error)}</span></p><Go main icon="refresh" text={t.again} act={() => void api.startLinking()} /></>;
    }
  };
  return <><div className="row title"><button className="round" aria-label={t.back} onClick={() => void api.stopLinking()}><Icon name="back" /></button><h1>{t.linkTitle}</h1></div>{inside()}</>;
}

function App() {
  const [state, setState] = useState<State | null>(null);
  const [unlink, setUnlink] = useState<Peer | null>(null);
  useEffect(() => {
    let timer = 0;
    const look = async () => {
      if (!document.hidden) try { setState(await api.state()); } catch (error) { console.error(error); }
      timer = window.setTimeout(look, 400);
    };
    void look();
    return () => clearTimeout(timer);
  }, []);

  if (!state) return null;
  if (state.linking) return <main><Link linking={state.linking} address={state.address} /></main>;
  const drives = state.role === "drives";
  // The one that drives uses the last one that was linked.
  const peers = drives ? state.peers.slice(-1) : state.peers;
  const peer = peers[0];
  return <main>
    {state.wifi_error && <p className="note bad" role="alert">{t.noServer}</p>}
    {!state.able && <Allow />}
    {!peer && <p className="empty">{drives ? t.noneDrives : t.noneObeys}</p>}
    {peers.map(one => <Status key={one.id} state={state} peer={one} />)}
    {state.files && <Moving files={state.files} />}
    {drives && peer && <>
      <Place state={state} peer={peer} />
      <Through edge={state.edge} />
      <Speed speed={state.speed} />
      <Switch text={t.clipboard} hint={t.clipboardHint} on={state.clipboard} change={on => void api.share(on)} />
      <Switch text={t.pause} hint={t.pauseHint} on={state.paused} change={on => void api.pause(on)} />
      <Connection key={peer.id} state={state} peer={peer} />
      <p className="note">{t.shortcut}</p>
    </>}
    {peer && <p className="note">{t.layout}</p>}
    <Autostart />
    <Go icon="add" text={peer ? t.linkOther : t.link} main={!peer} act={() => void api.startLinking()} />
    {peers.map(one => <button key={one.id} className="text wide" onClick={() => setUnlink(one)}>{t.unlink} {one.name}</button>)}
    {unlink && <Unlink peer={unlink} close={() => setUnlink(null)} />}
  </main>;
}

addEventListener("contextmenu", event => { if (!(event.target instanceof HTMLInputElement)) event.preventDefault(); });
render(<App />, document.getElementById("app")!);
