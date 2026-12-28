// The window that installs Vado on Linux, or takes it out.
import { useEffect, useState } from "preact/hooks";
import { api, type Job } from "./api";
import { Go } from "./go";
import { t } from "./i18n";
import { Icon } from "./icons";
import { Switch } from "./switch";

const words = t.installer;
// src-tauri/icons/vado.svg
const Logo = () => <svg viewBox="0 0 1024 1024" width={88} height={88} fill="none" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <rect width="1024" height="1024" rx="230" fill="#1c1c1e" />
  <g stroke="#5dcaa5" stroke-width="64"><path d="M470 270H270a60 60 0 0 0-60 60v364a60 60 0 0 0 60 60h200" /><path d="M640 270h114a60 60 0 0 1 60 60v364a60 60 0 0 1-60 60h-20" opacity=".45" /></g>
  <path d="M440 376l268 158-122 26-64 108z" fill="#fff" stroke="#fff" stroke-width="36" />
</svg>;
const BUTTON: Record<Job["offer"], string> = { new: words.install, update: words.update, changes: words.update, same: words.again, older: words.back };

export function Installer() {
  const [job, setJob] = useState<Job | null>(null);
  const [stage, setStage] = useState<"ask" | "working" | "done">("ask");
  const [done, setDone] = useState(0);
  const [trash, setTrash] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => void api.job().then(setJob, console.error), []);
  useEffect(() => {
    if (stage !== "working" || job?.uninstalls) return;
    const timer = setInterval(() => void api.jobDone().then(setDone), 100);
    return () => clearInterval(timer);
  }, [stage]);

  if (!job) return null;
  const work = (what: Promise<void>, after: () => void) => {
    setError(null);
    setStage("working");
    what.then(after, code => { setStage("ask"); setError(words.errors[String(code)] ?? words.failed(String(code))); void api.job().then(setJob); });
  };
  const head = (title: string, sub?: string) => <div className="head"><Logo /><h1>{title}</h1>{sub && <p className="sub">{sub}</p>}</div>;
  const wrong = error && <p className="note bad" role="alert">{error}</p>;

  if (stage === "done") return <main className="installer"><p className="empty"><span className="good"><Icon name="check" size={32} /></span><br />{words.uninstalled}</p><Go main text={words.close} act={() => void api.close()} /></main>;
  if (stage === "working") return <main className="installer" aria-live="polite">{head(job.uninstalls ? words.uninstalling : words.installing)}{!job.uninstalls && <progress max={1} value={done} />}</main>;
  if (job.uninstalls) return <main className="installer">{head(words.uninstallTitle)}<p className="center">{words.uninstallBody}</p>{wrong}
    <div className="pair"><Go text={t.cancel} act={() => void api.close()} /><button className="go bad" onClick={() => work(api.uninstall(), () => setStage("done"))}>{words.uninstall}</button></div></main>;
  return <main className="installer">
    {head("Vado", job.offer === "update" || job.offer === "older" ? words.change(job.installed || "?", job.version) : words.version(job.version))}
    <p className="center">{words.hint[job.offer]}</p>
    {job.open && <p className="sub center">{words.pointer}</p>}
    {wrong}
    <Switch text={words.trash} hint={words.trashHint} on={trash} change={setTrash} />
    <Go main text={BUTTON[job.offer]} act={() => work(api.install(trash), () => undefined)} />
    <button className="text wide" onClick={() => void api.portable().catch(code => setError(words.failed(String(code))))}>{words.portable}</button>
  </main>;
}
