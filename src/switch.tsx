export const Switch = ({ text, hint, on, change }: { text: string; hint: string; on: boolean | null; change: (on: boolean) => void }) => <label className="card row switch">
  <span className="grow">{text}<span className="sub">{hint}</span></span>
  <input type="checkbox" checked={on ?? false} disabled={on === null} onChange={event => change(event.currentTarget.checked)} /><i />
</label>;
